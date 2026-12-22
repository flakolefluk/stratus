#!/usr/bin/env bash
# Rehearse a v0.1 -> v0.2 control-plane upgrade on a live kind cluster.
#
#   scripts/rehearse-upgrade.sh
#
# By default installs the published v0.1.0 OCI chart from GHCR with its
# digest-pinned release images (verifying their keyless signatures), then
# upgrades a temporary 0.4.0 chart copy built from the current repository.
# Set STRATUS_UPGRADE_V01_SOURCE=local to use the repo chart and kind
# `stratus/*:local` images instead (offline/local-image path).
#
# It seeds data (organization, application, token, sealed org secret), backs
# up and restores the database, then upgrades the release:
#
#   1. no pending migrations: the migrate init container runs as a no-op, data
#      and sealing keys survive, and `helm rollback` is safe;
#   2. one pending migration (clusters.edge_namespace is dropped and its
#      migration row removed to simulate the new binary's migration): the init
#      container applies it, and `helm rollback` leaves the schema migrated
#      (forward-only rule).
#
# Published mode retags the pulled v0.1.0 images as the v0.2 image tag so the
# rehearsal exercises the chart, init-container, and rollback mechanics; the
# same image content is reused for both chart revisions.
#
# Everything is removed on exit (release, namespace, databases, image tags).
# Requires docker, kubectl, helm, curl, python3, and the development
# Postgres/Valkey in the default namespace; published mode also needs cosign
# while signature verification is enabled (STRATUS_UPGRADE_VERIFY_SIGNATURES).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
KIND_CLUSTER="${STRATUS_KIND_CLUSTER:-stratus}"
NODE_CONTAINER="${KIND_CLUSTER}-control-plane"
RELEASE="${STRATUS_RELEASE:-upgrade-probe}"
NAMESPACE="${STRATUS_RELEASE_NAMESPACE:-upgrade-probe}"
DOMAIN="${STRATUS_INSTALL_DOMAIN:-upgrade.local}"
PASSWORD="${STRATUS_INSTALL_PASSWORD:-stratus-upgrade}"
DATABASE="${STRATUS_UPGRADE_DATABASE:-stratus_upgrade}"
RESTORE_DATABASE="${DATABASE}_restore"
PORT="${STRATUS_UPGRADE_PORT:-18011}"
PG_URL="${STRATUS_UPGRADE_PG_URL:-postgres://postgres:postgres@stratus-postgres.default.svc.cluster.local:5432/${DATABASE}?sslmode=disable}"
VALKEY_URL="${STRATUS_UPGRADE_REDIS_URL:-redis://stratus-valkey.default.svc.cluster.local:6379}"
V02_TAG="${STRATUS_UPGRADE_V02_TAG:-v0.2}"
V02_VERSION="${STRATUS_UPGRADE_V02_VERSION:-0.4.0}"
V01_SOURCE="${STRATUS_UPGRADE_V01_SOURCE:-published}"
V01_VERSION="${STRATUS_UPGRADE_V01_VERSION:-0.1.0}"
GHCR_REGISTRY="${STRATUS_GHCR_REGISTRY:-ghcr.io/flakolefluk/stratus}"
CHART_REPO="${GHCR_REGISTRY}/charts/stratus"
COSIGN="${STRATUS_COSIGN:-cosign}"
VERIFY_SIGNATURES="${STRATUS_UPGRADE_VERIFY_SIGNATURES:-1}"
V01_CHART="$ROOT/deploy/helm/stratus"
PENDING_MIGRATION="2027_02_26_000000_add_edge_namespace_to_clusters_table"
PENDING_COLUMN="edge_namespace"
PENDING_TABLE="clusters"

for name in "$DATABASE" "$RESTORE_DATABASE"; do
  [[ "$name" =~ ^[A-Za-z0-9_]+$ ]] || { echo "invalid database name: $name" >&2; exit 1; }
done

case "$V01_SOURCE" in
  published|local) ;;
  *) echo "invalid STRATUS_UPGRADE_V01_SOURCE: $V01_SOURCE (expected published or local)" >&2; exit 1 ;;
esac

for tool in kubectl helm curl docker python3; do
  command -v "$tool" >/dev/null 2>&1 || { echo "missing $tool" >&2; exit 1; }
done
if [ "$V01_SOURCE" = "published" ] && { [ "$VERIFY_SIGNATURES" = "1" ] || [ "$VERIFY_SIGNATURES" = "true" ]; }; then
  command -v "$COSIGN" >/dev/null 2>&1 || { echo "missing cosign (set STRATUS_COSIGN)" >&2; exit 1; }
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/stratus-upgrade.XXXXXX")"
PF_PID=""
TAGGED=0

psql_admin() {
  kubectl -n default exec deploy/stratus-postgres -- psql -U postgres -d postgres -v ON_ERROR_STOP=1 "$@"
}

psql_db() {
  local database="$1"
  shift
  kubectl -n default exec deploy/stratus-postgres -- psql -U postgres -d "$database" -tAc "$@" | tr -d '[:space:]'
}

cleanup() {
  local status=$?
  if [ -n "$PF_PID" ]; then
    kill "$PF_PID" 2>/dev/null || true
    wait "$PF_PID" 2>/dev/null || true
  fi
  helm uninstall "$RELEASE" -n "$NAMESPACE" --wait >/dev/null 2>&1 || true
  kubectl delete namespace "$NAMESPACE" --ignore-not-found --timeout=90s >/dev/null 2>&1 || true
  psql_admin -c "drop database if exists \"$DATABASE\" with (force)" >/dev/null 2>&1 || true
  psql_admin -c "drop database if exists \"$RESTORE_DATABASE\" with (force)" >/dev/null 2>&1 || true
  if [ "$TAGGED" = "1" ]; then
    for image in control-plane gateway wake-proxy; do
      docker exec "$NODE_CONTAINER" ctr -n k8s.io images rm "docker.io/stratus/${image}:${V02_TAG}" >/dev/null 2>&1 || true
    done
  fi
  rm -rf "$TMP"
  if [ "$status" -ne 0 ]; then
    echo "upgrade rehearsal failed (exit $status); throwaway resources cleaned up" >&2
  fi
}
trap cleanup EXIT

step() {
  echo "==> $*"
}

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

resolve_digest() {
  local repository="$1" digest
  digest="$(docker buildx imagetools inspect --format '{{.Manifest.Digest}}' "${repository}:${V01_VERSION}" 2>/dev/null | tr -d '\r\n')"
  [[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "invalid digest for ${repository}:${V01_VERSION} (got '$digest')"
  printf '%s\n' "$digest"
}

verify_signature() {
  local reference="$1"
  local identity="${STRATUS_COSIGN_IDENTITY_REGEXP:-^https://github\.com/flakolefluk/stratus/\.github/workflows/release\.yml@refs/tags/v${V01_VERSION}\$}"
  STRATUS_COSIGN="$COSIGN" STRATUS_COSIGN_IDENTITY_REGEXP="$identity" \
    bash "$ROOT/scripts/cosign-release.sh" verify "$reference" >/dev/null \
    || fail "cosign verification failed for $reference"
}

start_port_forward() {
  if [ -n "$PF_PID" ]; then
    kill "$PF_PID" 2>/dev/null || true
    wait "$PF_PID" 2>/dev/null || true
  fi
  kubectl -n "$NAMESPACE" port-forward "svc/${RELEASE}-control-plane" "${PORT}:80" >"$TMP/port-forward.log" 2>&1 &
  PF_PID=$!
  for _ in $(seq 1 30); do
    if curl -s -o /dev/null -H "Host: console.${DOMAIN}" "http://127.0.0.1:${PORT}/up"; then
      return 0
    fi
    sleep 1
  done
  fail "control-plane port-forward did not become ready"
}

http_code() {
  local method="$1" path="$2" body="${3:-}"
  local args=(-sS -o "$TMP/response.json" -w '%{http_code}' -X "$method"
    -H "Host: console.${DOMAIN}" -H "Accept: application/json")
  if [ -n "${TOKEN:-}" ]; then
    args+=(-H "Authorization: Bearer ${TOKEN}")
  fi
  if [ -n "$body" ]; then
    args+=(-H "Content-Type: application/json" --data "$body")
  fi
  curl "${args[@]}" "http://127.0.0.1:${PORT}${path}"
}

api() {
  local method="$1" path="$2" body="${3:-}" expected="${4:-200}" code
  code="$(http_code "$method" "$path" "$body")"
  [ "$code" = "$expected" ] || fail "$method $path returned $code (expected $expected): $(cat "$TMP/response.json")"
  cat "$TMP/response.json"
}

json_value() {
  python3 -c 'import json,sys; data=json.load(sys.stdin); print(eval(sys.argv[1], {"d": data}))' "$1"
}

migrate_log() {
  kubectl -n "$NAMESPACE" logs "deploy/${RELEASE}-control-plane" -c migrate 2>/dev/null | tail -5
}

migration_count() {
  psql_db "$DATABASE" "select count(*) from migrations"
}

secret_checksum() {
  local name="$1" key="$2"
  kubectl -n "$NAMESPACE" get secret "$name" -o jsonpath="{.data.${key}}" | shasum -a 256 | awk '{print $1}'
}

seed_state() {
  local response
  response="$(api POST /api/tokens '{"name":"upgrade-probe","scopes":["read","write"]}')"
  TOKEN="$(printf '%s' "$response" | json_value 'd["token"]')"
  [ -n "$TOKEN" ] || fail "token creation returned no plaintext"

  response="$(api POST /api/organizations '{"name":"Upgrade Probe","slug":"upgrade-probe"}')"
  ORG_ID="$(printf '%s' "$response" | json_value 'd["id"]')"

  response="$(api POST /api/applications "{\"organization_id\":${ORG_ID},\"name\":\"Upgrade Probe\",\"slug\":\"upgrade-probe\",\"region\":\"local\",\"branch\":\"main\"}")"
  api PUT /api/organizations/upgrade-probe/secrets '{"secrets":{"UPGRADE_PROBE_SECRET":"keep-me-12345"}}' >/dev/null
}

verify_state() {
  local label="$1"
  [ "$(curl -s -o /dev/null -w '%{http_code}' -H "Host: console.${DOMAIN}" "http://127.0.0.1:${PORT}/up")" = "200" ] || fail "$label: /up not 200"
  [ "$(curl -s -o /dev/null -w '%{http_code}' -H "Host: console.${DOMAIN}" "http://127.0.0.1:${PORT}/api/health")" = "200" ] || fail "$label: /api/health not 200"

  api GET /api/organizations/upgrade-probe >/dev/null
  api GET /api/applications | python3 -c 'import json,sys; rows=json.load(sys.stdin); assert any(r.get("slug")=="upgrade-probe" for r in rows)' \
    || fail "$label: probe application missing"
  api GET /api/tokens | python3 -c 'import json,sys; rows=json.load(sys.stdin); assert any(r.get("name")=="upgrade-probe" for r in rows)' \
    || fail "$label: probe token missing"
  api GET /api/organizations/upgrade-probe/secrets | python3 -c 'import json,sys; assert "UPGRADE_PROBE_SECRET" in json.load(sys.stdin)["keys"]' \
    || fail "$label: sealed org secret key missing"

  [ "$(psql_db "$DATABASE" "select count(*) from organizations where slug='upgrade-probe'")" = "1" ] || fail "$label: organization row missing"
  [ "$(psql_db "$DATABASE" "select count(*) from applications where slug='upgrade-probe'")" = "1" ] || fail "$label: application row missing"
  [ "$(psql_db "$DATABASE" "select count(*) from api_tokens where name='upgrade-probe'")" = "1" ] || fail "$label: token row missing"
  local expected="$2"
  [ "$(psql_db "$DATABASE" "select count(*) from audit_logs")" -ge "$expected" ] || fail "$label: audit rows dropped below $expected"
  [ "$(secret_checksum "${RELEASE}-secrets" STRATUS_SECRET_KEY)" = "$SECRET_KEY_SUM" ] || fail "$label: STRATUS_SECRET_KEY changed"
  [ "$(secret_checksum "${RELEASE}-secrets" APP_KEY)" = "$APP_KEY_SUM" ] || fail "$label: APP_KEY changed"
  [ "$(secret_checksum org-upgrade-probe-secrets UPGRADE_PROBE_SECRET)" = "$ORG_SECRET_SUM" ] || fail "$label: org secret changed"
  echo "    ok: health, org/app/token/secret present, audit rows, sealing keys and org secret unchanged"
}

step "preflight: cluster and CRDs"
kubectl --context "kind-${KIND_CLUSTER}" get nodes >/dev/null
kubectl --context "kind-${KIND_CLUSTER}" apply --server-side --force-conflicts \
  -f "$ROOT/deploy/helm/stratus/crds/stratus.yaml" >/dev/null
echo "    CRDs applied server-side"

step "prepare throwaway database ${DATABASE} and v0.2 chart copy"
psql_admin -tAc "select 1 from pg_database where datname='${RESTORE_DATABASE}'" | grep -q 1 \
  && psql_admin -c "drop database \"${RESTORE_DATABASE}\" with (force)" >/dev/null
if psql_admin -tAc "select 1 from pg_database where datname='${DATABASE}'" | grep -q 1; then
  fail "database ${DATABASE} already exists; drop it or set STRATUS_UPGRADE_DATABASE"
fi
psql_admin -c "create database \"${DATABASE}\"" >/dev/null

if [ "$V01_SOURCE" = "published" ]; then
  step "resolve published chart ${CHART_REPO}:${V01_VERSION} and digest-pinned images"
  CHART_DIGEST="$(docker buildx imagetools inspect --format '{{.Manifest.Digest}}' "${CHART_REPO}:${V01_VERSION}" 2>/dev/null | tr -d '\r\n')"
  [[ "$CHART_DIGEST" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "could not resolve digest for ${CHART_REPO}:${V01_VERSION} (got '$CHART_DIGEST')"
  CP_DIGEST="$(resolve_digest "${GHCR_REGISTRY}/control-plane")"
  OP_DIGEST="$(resolve_digest "${GHCR_REGISTRY}/operator")"
  GW_DIGEST="$(resolve_digest "${GHCR_REGISTRY}/gateway")"
  WP_DIGEST="$(resolve_digest "${GHCR_REGISTRY}/wake-proxy")"
  MCP_DIGEST="$(resolve_digest "${GHCR_REGISTRY}/mcp")"
  echo "    chart  ${CHART_REPO}@${CHART_DIGEST}"
  echo "    images control-plane ${CP_DIGEST}, gateway ${GW_DIGEST}, wake-proxy ${WP_DIGEST}"
  if [ "$VERIFY_SIGNATURES" = "1" ] || [ "$VERIFY_SIGNATURES" = "true" ]; then
    for reference in "${CHART_REPO}@${CHART_DIGEST}" \
      "${GHCR_REGISTRY}/control-plane@${CP_DIGEST}" \
      "${GHCR_REGISTRY}/operator@${OP_DIGEST}" \
      "${GHCR_REGISTRY}/gateway@${GW_DIGEST}" \
      "${GHCR_REGISTRY}/wake-proxy@${WP_DIGEST}" \
      "${GHCR_REGISTRY}/mcp@${MCP_DIGEST}"; do
      verify_signature "$reference"
      echo "    verified $reference"
    done
  else
    echo "    WARNING: skipping keyless signature verification (STRATUS_UPGRADE_VERIFY_SIGNATURES=$VERIFY_SIGNATURES)" >&2
  fi
  V01_CHART_REF="oci://${CHART_REPO}@${CHART_DIGEST}"
else
  V01_CHART_REF="$V01_CHART"
fi

cp -R "$V01_CHART" "$TMP/chart-${V02_VERSION}"
sed -i.bak \
  -e "s/^version: .*/version: ${V02_VERSION}/" \
  -e "s/^appVersion: .*/appVersion: \"${V02_VERSION}\"/" \
  "$TMP/chart-${V02_VERSION}/Chart.yaml"
rm -f "$TMP/chart-${V02_VERSION}/Chart.yaml.bak"
grep -q "^version: ${V02_VERSION}$" "$TMP/chart-${V02_VERSION}/Chart.yaml" || fail "could not set chart version ${V02_VERSION}"
V02_CHART="$TMP/chart-${V02_VERSION}"

write_values() {
  local file="$1" mode="$2" tag="$3"
  if [ "$mode" = "published" ]; then
    cat >"$file" <<EOF
image:
  repository: ${GHCR_REGISTRY}/control-plane
  digest: ${CP_DIGEST}
  pullPolicy: IfNotPresent
mcp:
  enabled: false
operator:
  enabled: false
  wakeProxyImage:
    repository: ${GHCR_REGISTRY}/wake-proxy
    digest: ${WP_DIGEST}
gateway:
  image:
    repository: ${GHCR_REGISTRY}/gateway
    digest: ${GW_DIGEST}
    pullPolicy: IfNotPresent
postgres:
  mode: external
  url: ${PG_URL}
valkey:
  enabled: false
  url: ${VALKEY_URL}
registry:
  enabled: false
buildkit:
  enabled: false
build:
  cache:
    enabled: false
ingress:
  enabled: false
  host: console.${DOMAIN}
domain: ${DOMAIN}
secrets:
  dashboardPassword: ${PASSWORD}
controlPlane:
  replicas: 1
  env:
    STRATUS_AUTH_REQUIRED: "false"
    STRATUS_NAMESPACE: ${NAMESPACE}
EOF
  else
    cat >"$file" <<EOF
image:
  repository: stratus/control-plane
  tag: ${tag}
  pullPolicy: Never
mcp:
  enabled: false
operator:
  enabled: false
  wakeProxyImage:
    repository: stratus/wake-proxy
    tag: ${tag}
gateway:
  image:
    repository: stratus/gateway
    tag: ${tag}
    pullPolicy: Never
postgres:
  mode: external
  url: ${PG_URL}
valkey:
  enabled: false
  url: ${VALKEY_URL}
registry:
  enabled: false
buildkit:
  enabled: false
build:
  cache:
    enabled: false
ingress:
  enabled: false
  host: console.${DOMAIN}
domain: ${DOMAIN}
secrets:
  dashboardPassword: ${PASSWORD}
controlPlane:
  replicas: 1
  env:
    STRATUS_AUTH_REQUIRED: "false"
    STRATUS_NAMESPACE: ${NAMESPACE}
EOF
  fi
}
write_values "$TMP/v0.1.yaml" "$V01_SOURCE" local
write_values "$TMP/v0.2.yaml" local "$V02_TAG"
helm lint "$V02_CHART" -f "$TMP/v0.2.yaml" >/dev/null
if [ "$V01_SOURCE" = "local" ]; then
  if docker exec "$NODE_CONTAINER" crictl inspecti "docker.io/stratus/control-plane:local" >/dev/null 2>&1; then
    :
  else
    fail "kind node is missing stratus/control-plane:local; run make install-local first"
  fi
fi

step "install v0.1 release ${RELEASE} in ${NAMESPACE}"
helm upgrade --install "$RELEASE" "$V01_CHART_REF" \
  --namespace "$NAMESPACE" --create-namespace --skip-crds \
  -f "$TMP/v0.1.yaml" --wait --timeout 8m >/dev/null
kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-control-plane" --timeout=180s >/dev/null
IMAGE_V01="$(kubectl -n "$NAMESPACE" get deployment "${RELEASE}-control-plane" -o jsonpath='{.spec.template.spec.containers[0].image}')"
if [ "$V01_SOURCE" = "published" ]; then
  for pair in "control-plane:${CP_DIGEST}" "gateway:${GW_DIGEST}" "wake-proxy:${WP_DIGEST}"; do
    image="${pair%%:*}"
    digest="${pair#*:}"
    docker exec "$NODE_CONTAINER" ctr -n k8s.io images tag \
      "${GHCR_REGISTRY}/${image}@${digest}" "docker.io/stratus/${image}:${V02_TAG}" >/dev/null 2>&1 \
      || fail "could not retag published ${image} image as ${V02_TAG}"
  done
else
  for image in control-plane gateway wake-proxy; do
    docker exec "$NODE_CONTAINER" ctr -n k8s.io images tag \
      "docker.io/stratus/${image}:local" "docker.io/stratus/${image}:${V02_TAG}" >/dev/null 2>&1
  done
fi
TAGGED=1
echo "    v0.1 image: ${IMAGE_V01}; v0.2 image tag: ${V02_TAG}"
echo "    migrate init container (fresh install):"
migrate_log | grep -E "migrations? ran|migrated" | tail -1 | sed 's/^/      /'
start_port_forward

SECRET_KEY_SUM="$(secret_checksum "${RELEASE}-secrets" STRATUS_SECRET_KEY)"
APP_KEY_SUM="$(secret_checksum "${RELEASE}-secrets" APP_KEY)"

step "seed data and verify org secret"
seed_state
api GET /api/organizations/upgrade-probe/secrets | python3 -c 'import json,sys; assert "UPGRADE_PROBE_SECRET" in json.load(sys.stdin)["keys"]'
ORG_SECRET_VALUE="$(kubectl -n "$NAMESPACE" get secret org-upgrade-probe-secrets -o jsonpath='{.data.UPGRADE_PROBE_SECRET}' | base64 -d)"
[ "$ORG_SECRET_VALUE" = "keep-me-12345" ] || fail "org secret value was not stored correctly"
ORG_SECRET_SUM="$(secret_checksum org-upgrade-probe-secrets UPGRADE_PROBE_SECRET)"
AUDIT_BASE="$(psql_db "$DATABASE" "select count(*) from audit_logs")"
MIGRATIONS_BASE="$(migration_count)"
verify_state "v0.1" "$AUDIT_BASE"
echo "    migrations applied: ${MIGRATIONS_BASE}; audit rows: ${AUDIT_BASE}; org secret stored"

step "backup pre-upgrade database and rehearse restore"
./scripts/backup-control-plane.sh backup --pod deploy/stratus-postgres --database "$DATABASE" --output "$TMP/pre-upgrade.sql"
(cd "$TMP" && shasum -a 256 -c pre-upgrade.sql.sha256 >/dev/null)
./scripts/backup-control-plane.sh restore "$TMP/pre-upgrade.sql" --pod deploy/stratus-postgres --database "$RESTORE_DATABASE"
for table in organizations applications api_tokens migrations; do
  source_count="$(psql_db "$DATABASE" "select count(*) from ${table}")"
  restore_count="$(psql_db "$RESTORE_DATABASE" "select count(*) from ${table}")"
  [ "$source_count" = "$restore_count" ] || fail "restore mismatch for ${table}: ${source_count} vs ${restore_count}"
done
echo "    backup checksum ok; restored ${RESTORE_DATABASE} row counts match"
psql_admin -c "drop database \"${RESTORE_DATABASE}\"" >/dev/null

step "phase A: upgrade to ${V02_VERSION} with no pending migrations"
helm upgrade "$RELEASE" "$V02_CHART" --namespace "$NAMESPACE" --skip-crds \
  -f "$TMP/v0.2.yaml" --atomic --wait --timeout 8m >/dev/null
kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-control-plane" --timeout=180s >/dev/null
MIGRATE_OUTPUT="$(migrate_log)"
echo "    migrate init container:"
printf '%s\n' "$MIGRATE_OUTPUT" | tail -1 | sed 's/^/      /'
if printf '%s' "$MIGRATE_OUTPUT" | grep -q "No pending migrations found."; then
  [ "$(migration_count)" = "$MIGRATIONS_BASE" ] || fail "migration count changed during no-op upgrade"
elif printf '%s' "$MIGRATE_OUTPUT" | grep -Eq "1 migration"; then
  [ "$(migration_count)" = "$((MIGRATIONS_BASE + 1))" ] || fail "pending migration was not recorded"
else
  fail "migrate init container did not report a no-op or one-migration upgrade: ${MIGRATE_OUTPUT}"
fi
MIGRATIONS_AFTER_A="$(migration_count)"
IMAGE_AFTER="$(kubectl -n "$NAMESPACE" get deployment "${RELEASE}-control-plane" -o jsonpath='{.spec.template.spec.containers[0].image}')"
[ "$IMAGE_AFTER" = "stratus/control-plane:${V02_TAG}" ] || fail "control plane image is ${IMAGE_AFTER}, expected v0.2 tag"
start_port_forward
verify_state "phase A v0.2" "$AUDIT_BASE"
REVISION="$(helm history "$RELEASE" -n "$NAMESPACE" -o json | python3 -c 'import json,sys; rows=json.load(sys.stdin); print(max(r["revision"] for r in rows if r["status"]=="deployed"))')"
echo "    pod image: ${IMAGE_AFTER}; deployed revision: ${REVISION}"

step "phase A rollback: revision 1 with no new migrations"
helm rollback "$RELEASE" 1 --namespace "$NAMESPACE" --wait --timeout 8m >/dev/null
kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-control-plane" --timeout=180s >/dev/null
IMAGE_BACK="$(kubectl -n "$NAMESPACE" get deployment "${RELEASE}-control-plane" -o jsonpath='{.spec.template.spec.containers[0].image}')"
[ "$IMAGE_BACK" = "$IMAGE_V01" ] || fail "rollback image is ${IMAGE_BACK}, expected ${IMAGE_V01}"
start_port_forward
verify_state "phase A rollback" "$AUDIT_BASE"
echo "    rolled back to ${IMAGE_BACK} with data intact"

step "phase B: simulate a pending ${V02_VERSION} migration (${PENDING_MIGRATION})"
psql_db "$DATABASE" "alter table ${PENDING_TABLE} drop column if exists ${PENDING_COLUMN}" >/dev/null
psql_db "$DATABASE" "delete from migrations where migration='${PENDING_MIGRATION}'" >/dev/null
[ "$(migration_count)" = "$((MIGRATIONS_AFTER_A - 1))" ] || fail "could not remove ${PENDING_MIGRATION} row"
[ "$(psql_db "$DATABASE" "select count(*) from information_schema.columns where table_name='${PENDING_TABLE}' and column_name='${PENDING_COLUMN}'")" = "0" ] \
  || fail "could not drop ${PENDING_TABLE}.${PENDING_COLUMN}"
echo "    pending migrations: 1 (dropped ${PENDING_TABLE}.${PENDING_COLUMN})"

helm upgrade "$RELEASE" "$V02_CHART" --namespace "$NAMESPACE" --skip-crds \
  -f "$TMP/v0.2.yaml" --atomic --wait --timeout 8m >/dev/null
kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-control-plane" --timeout=180s >/dev/null
MIGRATE_OUTPUT="$(migrate_log)"
echo "    migrate init container:"
printf '%s\n' "$MIGRATE_OUTPUT" | tail -3 | sed 's/^/      /'
printf '%s' "$MIGRATE_OUTPUT" | grep -Eq "1 migration" \
  || fail "migrate init container did not report applying 1 migration: ${MIGRATE_OUTPUT}"
[ "$(migration_count)" = "$MIGRATIONS_AFTER_A" ] || fail "pending migration was not recorded"
[ "$(psql_db "$DATABASE" "select count(*) from information_schema.columns where table_name='${PENDING_TABLE}' and column_name='${PENDING_COLUMN}'")" = "1" ] \
  || fail "migration did not recreate ${PENDING_TABLE}.${PENDING_COLUMN}"
start_port_forward
verify_state "phase B v0.2" "$AUDIT_BASE"
echo "    migration applied and ${PENDING_TABLE}.${PENDING_COLUMN} recreated"

step "phase B rollback: schema stays migrated (forward-only rule)"
helm rollback "$RELEASE" 1 --namespace "$NAMESPACE" --wait --timeout 8m >/dev/null
kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-control-plane" --timeout=180s >/dev/null
[ "$(psql_db "$DATABASE" "select count(*) from information_schema.columns where table_name='${PENDING_TABLE}' and column_name='${PENDING_COLUMN}'")" = "1" ] \
  || fail "rollback unexpectedly removed the migrated column"
start_port_forward
verify_state "phase B rollback" "$AUDIT_BASE"
echo "    helm rollback restored old pods; migrated column and data remain"

step "upgrade rehearsal passed"
