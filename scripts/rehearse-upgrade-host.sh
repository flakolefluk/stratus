#!/usr/bin/env bash
# Rehearse a published v0.1.0 -> current 0.4.x upgrade on a real host.
#
#   scripts/rehearse-upgrade-host.sh
#
# Run on a fresh Linux host with k3s installed (root), helm, kubectl, curl,
# python3, and this repository checked out. Unlike scripts/rehearse-upgrade.sh
# (kind), this installs the published v0.1.0 OCI chart with its digest-pinned
# release images and the bundled CloudNativePG Postgres + Valkey, seeds data,
# backs up and restores the database, then upgrades to the repository chart
# (0.4.0 by default) pinned to the v0.2 image digests (default: the v0.1.0
# release digests; pass STRATUS_UPGRADE_V02_*_DIGEST to exercise newer images).
#
# Phases:
#   1. no pending migrations: migrate init container is a no-op, data/secrets
#      survive, and `helm rollback` restores v0.1.0 with data intact;
#   2. one simulated pending migration: the init container applies it and
#      rollback leaves the migrated schema in place (forward-only rule).
#
# Everything is removed on exit (release, namespace, port-forward). The host
# itself is left untouched apart from the throwaway release/namespace.
#
# Environment:
#   STRATUS_UPGRADE_V01_VERSION=0.1.0
#   STRATUS_UPGRADE_V02_VERSION=0.4.0
#   STRATUS_RELEASE_MANIFEST=...   local release-manifest.json (default: download)
#   STRATUS_UPGRADE_V02_CP_DIGEST / _GATEWAY_DIGEST / _WAKE_PROXY_DIGEST
#   STRATUS_UPGRADE_VERIFY_SIGNATURES=1
#   STRATUS_UPGRADE_V02_COSIGN_IDENTITY_REGEXP=...
#   STRATUS_COSIGN=cosign
#   STRATUS_UPGRADE_INSTALL_OPERATORS=1  install CNPG/cert-manager if missing
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -z "${KUBECONFIG:-}" ] && [ -r /etc/rancher/k3s/k3s.yaml ]; then
  export KUBECONFIG=/etc/rancher/k3s/k3s.yaml
fi
RELEASE="${STRATUS_RELEASE:-upgrade-probe}"
NAMESPACE="${STRATUS_RELEASE_NAMESPACE:-upgrade-probe}"
DOMAIN="${STRATUS_INSTALL_DOMAIN:-upgrade.local}"
PASSWORD="${STRATUS_INSTALL_PASSWORD:-stratus-upgrade}"
DATABASE="${STRATUS_UPGRADE_DATABASE:-stratus}"
RESTORE_DATABASE="${STRATUS_UPGRADE_RESTORE_DATABASE:-stratus_restore}"
PORT="${STRATUS_UPGRADE_PORT:-18011}"
V01_VERSION="${STRATUS_UPGRADE_V01_VERSION:-0.1.0}"
V02_VERSION="${STRATUS_UPGRADE_V02_VERSION:-0.4.0}"
GHCR_REGISTRY="${STRATUS_GHCR_REGISTRY:-ghcr.io/flakolefluk/stratus}"
CHART_REPO="${GHCR_REGISTRY}/charts/stratus"
COSIGN="${STRATUS_COSIGN:-cosign}"
VERIFY_SIGNATURES="${STRATUS_UPGRADE_VERIFY_SIGNATURES:-1}"
INSTALL_OPERATORS="${STRATUS_UPGRADE_INSTALL_OPERATORS:-1}"
MANIFEST="${STRATUS_RELEASE_MANIFEST:-}"
PENDING_MIGRATION="2027_02_26_000000_add_edge_namespace_to_clusters_table"
PENDING_COLUMN="edge_namespace"
PENDING_TABLE="clusters"

for name in "$DATABASE" "$RESTORE_DATABASE"; do
  [[ "$name" =~ ^[A-Za-z0-9_]+$ ]] || { echo "invalid database name: $name" >&2; exit 1; }
done

for tool in kubectl helm curl python3; do
  command -v "$tool" >/dev/null 2>&1 || { echo "missing $tool" >&2; exit 1; }
done
if [ "$VERIFY_SIGNATURES" = "1" ] || [ "$VERIFY_SIGNATURES" = "true" ]; then
  command -v "$COSIGN" >/dev/null 2>&1 || { echo "missing cosign (set STRATUS_COSIGN)" >&2; exit 1; }
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/stratus-upgrade-host.XXXXXX")"
PF_PID=""

cleanup() {
  local status=$?
  if [ -n "$PF_PID" ]; then
    kill "$PF_PID" 2>/dev/null || true
    wait "$PF_PID" 2>/dev/null || true
  fi
  helm uninstall "$RELEASE" -n "$NAMESPACE" --wait >/dev/null 2>&1 || true
  kubectl delete namespace "$NAMESPACE" --ignore-not-found --timeout=90s >/dev/null 2>&1 || true
  rm -rf "$TMP"
  if [ "$status" -ne 0 ]; then
    echo "host upgrade rehearsal failed (exit $status); throwaway resources cleaned up" >&2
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

verify_signature() {
  local reference="$1" identity="$2"
  STRATUS_COSIGN="$COSIGN" STRATUS_COSIGN_IDENTITY_REGEXP="$identity" \
    bash "$ROOT/scripts/cosign-release.sh" verify "$reference" >/dev/null \
    || fail "cosign verification failed for $reference"
}

primary_pod() {
  local pod
  pod="$(kubectl -n "$NAMESPACE" get pods \
    -l "cnpg.io/cluster=${RELEASE}-postgres,cnpg.io/instanceRole=primary" \
    -o jsonpath='{.items[0].metadata.name}' 2>/dev/null || true)"
  if [ -z "$pod" ]; then
    pod="$(kubectl -n "$NAMESPACE" get pods \
      -l "cnpg.io/cluster=${RELEASE}-postgres" \
      -o jsonpath='{.items[0].metadata.name}' 2>/dev/null || true)"
  fi
  [ -n "$pod" ] || fail "could not find bundled Postgres pod in ${NAMESPACE}"
  printf '%s\n' "$pod"
}

psql_admin() {
  kubectl -n "$NAMESPACE" exec "$PG_POD" -c postgres -- psql -U postgres -d postgres -v ON_ERROR_STOP=1 "$@"
}

psql_db() {
  local database="$1"
  shift
  kubectl -n "$NAMESPACE" exec "$PG_POD" -c postgres -- psql -U postgres -d "$database" -tAc "$@" | tr -d '[:space:]'
}

start_port_forward() {
  if [ -n "$PF_PID" ]; then
    kill "$PF_PID" 2>/dev/null || true
    wait "$PF_PID" 2>/dev/null || true
  fi
  kubectl -n "$NAMESPACE" port-forward "svc/${RELEASE}-control-plane" "${PORT}:80" >"$TMP/port-forward.log" 2>&1 &
  PF_PID=$!
  for _ in $(seq 1 45); do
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

sha256_stream() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum | awk '{print $1}'
  else
    shasum -a 256 | awk '{print $1}'
  fi
}

secret_checksum() {
  local name="$1" key="$2"
  kubectl -n "$NAMESPACE" get secret "$name" -o jsonpath="{.data.${key}}" | sha256_stream
}

seed_state() {
  local response
  response="$(api POST /api/tokens '{"name":"upgrade-probe","scopes":["read","write"]}')"
  TOKEN="$(printf '%s' "$response" | json_value 'd["token"]')"
  [ -n "$TOKEN" ] || fail "token creation returned no plaintext"

  response="$(api POST /api/organizations '{"name":"Upgrade Probe","slug":"upgrade-probe"}')"
  ORG_ID="$(printf '%s' "$response" | json_value 'd["id"]')"

  api POST /api/applications "{\"organization_id\":${ORG_ID},\"name\":\"Upgrade Probe\",\"slug\":\"upgrade-probe\",\"region\":\"local\",\"branch\":\"main\"}" >/dev/null
  api PUT /api/organizations/upgrade-probe/secrets '{"secrets":{"UPGRADE_PROBE_SECRET":"keep-me-12345"}}' >/dev/null
}

verify_state() {
  local label="$1" expected="$2"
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
  [ "$(psql_db "$DATABASE" "select count(*) from audit_logs")" -ge "$expected" ] || fail "$label: audit rows dropped below $expected"
  [ "$(secret_checksum "${RELEASE}-secrets" STRATUS_SECRET_KEY)" = "$SECRET_KEY_SUM" ] || fail "$label: STRATUS_SECRET_KEY changed"
  [ "$(secret_checksum "${RELEASE}-secrets" APP_KEY)" = "$APP_KEY_SUM" ] || fail "$label: APP_KEY changed"
  [ "$(secret_checksum "org-upgrade-probe-secrets" UPGRADE_PROBE_SECRET)" = "$ORG_SECRET_SUM" ] || fail "$label: org secret changed"
  echo "    ok: health, org/app/token/secret present, audit rows, sealing keys and org secret unchanged"
}

step "preflight: cluster and CRDs"
kubectl get nodes >/dev/null
kubectl apply --server-side --force-conflicts -f "$ROOT/deploy/helm/stratus/crds/stratus.yaml" >/dev/null
echo "    CRDs applied server-side"

if [ "$INSTALL_OPERATORS" = "1" ] || [ "$INSTALL_OPERATORS" = "true" ]; then
  if ! kubectl get crd clusters.postgresql.cnpg.io >/dev/null 2>&1; then
    step "install CloudNativePG"
    kubectl apply --server-side --force-conflicts -f https://github.com/cloudnative-pg/cloudnative-pg/releases/download/v1.25.1/cnpg-1.25.1.yaml >/dev/null
    kubectl -n cnpg-system rollout status deployment/cnpg-controller-manager --timeout=180s >/dev/null
    echo "    CNPG ready"
  fi
  if ! kubectl get crd certificates.cert-manager.io >/dev/null 2>&1; then
    step "install cert-manager"
    kubectl apply -f https://github.com/cert-manager/cert-manager/releases/download/v1.17.1/cert-manager.yaml >/dev/null
    kubectl -n cert-manager rollout status deployment/cert-manager-webhook --timeout=180s >/dev/null
    echo "    cert-manager ready"
  fi
fi

if [ -z "$MANIFEST" ]; then
  MANIFEST="$TMP/release-manifest.json"
  curl -fsSL "https://github.com/flakolefluk/stratus/releases/download/v${V01_VERSION}/release-manifest.json" -o "$MANIFEST" \
    || fail "could not download release manifest for v${V01_VERSION}"
fi
[ -f "$MANIFEST" ] || fail "release manifest not found: $MANIFEST"

manifest_value() {
  python3 - "$MANIFEST" "$1" <<'PY'
import json, sys
manifest = json.load(open(sys.argv[1]))
path = sys.argv[2].split(".")
value = manifest
for key in path:
    value = value[key]
print(value)
PY
}

CHART_DIGEST="$(manifest_value release.chart.digest)"
CP_DIGEST_V01="$(manifest_value release.images.control-plane.digest)"
OP_DIGEST_V01="$(manifest_value release.images.operator.digest)"
GW_DIGEST_V01="$(manifest_value release.images.gateway.digest)"
WP_DIGEST_V01="$(manifest_value release.images.wake-proxy.digest)"
MCP_DIGEST_V01="$(manifest_value release.images.mcp.digest)"
for digest in "$CHART_DIGEST" "$CP_DIGEST_V01" "$OP_DIGEST_V01" "$GW_DIGEST_V01" "$WP_DIGEST_V01" "$MCP_DIGEST_V01"; do
  [[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "invalid digest in release manifest: $digest"
done
CP_DIGEST_V02="${STRATUS_UPGRADE_V02_CP_DIGEST:-$CP_DIGEST_V01}"
GW_DIGEST_V02="${STRATUS_UPGRADE_V02_GATEWAY_DIGEST:-$GW_DIGEST_V01}"
WP_DIGEST_V02="${STRATUS_UPGRADE_V02_WAKE_PROXY_DIGEST:-$WP_DIGEST_V01}"
for digest in "$CP_DIGEST_V02" "$GW_DIGEST_V02" "$WP_DIGEST_V02"; do
  [[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "invalid v0.2 image digest: $digest"
done

step "resolve v${V01_VERSION} chart and verify signatures"
echo "    chart  ${CHART_REPO}@${CHART_DIGEST}"
echo "    images control-plane ${CP_DIGEST_V01}, gateway ${GW_DIGEST_V01}, wake-proxy ${WP_DIGEST_V01}"
if [ "$VERIFY_SIGNATURES" = "1" ] || [ "$VERIFY_SIGNATURES" = "true" ]; then
  V01_IDENTITY="${STRATUS_COSIGN_IDENTITY_REGEXP:-^https://github\.com/flakolefluk/stratus/\.github/workflows/release\.yml@refs/tags/v${V01_VERSION}\$}"
  for reference in "${CHART_REPO}@${CHART_DIGEST}" \
    "${GHCR_REGISTRY}/control-plane@${CP_DIGEST_V01}" \
    "${GHCR_REGISTRY}/operator@${OP_DIGEST_V01}" \
    "${GHCR_REGISTRY}/gateway@${GW_DIGEST_V01}" \
    "${GHCR_REGISTRY}/wake-proxy@${WP_DIGEST_V01}" \
    "${GHCR_REGISTRY}/mcp@${MCP_DIGEST_V01}"; do
    verify_signature "$reference" "$V01_IDENTITY"
    echo "    verified $reference"
  done
  if [ "$CP_DIGEST_V02" != "$CP_DIGEST_V01" ] || [ "$GW_DIGEST_V02" != "$GW_DIGEST_V01" ] || [ "$WP_DIGEST_V02" != "$WP_DIGEST_V01" ]; then
    V02_IDENTITY="${STRATUS_UPGRADE_V02_COSIGN_IDENTITY_REGEXP:-^https://github\.com/flakolefluk/stratus/\.github/workflows/images\.yml@refs/heads/main\$}"
    for reference in "${GHCR_REGISTRY}/control-plane@${CP_DIGEST_V02}" \
      "${GHCR_REGISTRY}/gateway@${GW_DIGEST_V02}" \
      "${GHCR_REGISTRY}/wake-proxy@${WP_DIGEST_V02}"; do
      verify_signature "$reference" "$V02_IDENTITY"
      echo "    verified $reference"
    done
  fi
else
  echo "    WARNING: skipping keyless signature verification (STRATUS_UPGRADE_VERIFY_SIGNATURES=$VERIFY_SIGNATURES)" >&2
fi

step "prepare v${V02_VERSION} chart copy"
cp -R "$ROOT/deploy/helm/stratus" "$TMP/chart-${V02_VERSION}"
sed -i.bak \
  -e "s/^version: .*/version: ${V02_VERSION}/" \
  -e "s/^appVersion: .*/appVersion: \"${V02_VERSION}\"/" \
  "$TMP/chart-${V02_VERSION}/Chart.yaml"
rm -f "$TMP/chart-${V02_VERSION}/Chart.yaml.bak"
grep -q "^version: ${V02_VERSION}$" "$TMP/chart-${V02_VERSION}/Chart.yaml" || fail "could not set chart version ${V02_VERSION}"
V02_CHART="$TMP/chart-${V02_VERSION}"

write_values() {
  local file="$1" cp_digest="$2" gw_digest="$3" wp_digest="$4"
  cat >"$file" <<EOF
image:
  repository: ${GHCR_REGISTRY}/control-plane
  digest: ${cp_digest}
  pullPolicy: IfNotPresent
mcp:
  enabled: false
operator:
  enabled: false
  wakeProxyImage:
    repository: ${GHCR_REGISTRY}/wake-proxy
    digest: ${wp_digest}
gateway:
  image:
    repository: ${GHCR_REGISTRY}/gateway
    digest: ${gw_digest}
    pullPolicy: IfNotPresent
  tls:
    enabled: false
    autoCertificates: false
postgres:
  mode: bundled
  storage: 2Gi
  database: ${DATABASE}
  username: stratus
valkey:
  enabled: true
  storage: 1Gi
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
}
write_values "$TMP/v0.1.yaml" "$CP_DIGEST_V01" "$GW_DIGEST_V01" "$WP_DIGEST_V01"
write_values "$TMP/v0.2.yaml" "$CP_DIGEST_V02" "$GW_DIGEST_V02" "$WP_DIGEST_V02"
helm lint "$V02_CHART" -f "$TMP/v0.2.yaml" >/dev/null

step "install v${V01_VERSION} release ${RELEASE} in ${NAMESPACE}"
helm upgrade --install "$RELEASE" "oci://${CHART_REPO}@${CHART_DIGEST}" \
  --namespace "$NAMESPACE" --create-namespace --skip-crds \
  -f "$TMP/v0.1.yaml" --wait --timeout 8m >/dev/null
kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-control-plane" --timeout=180s >/dev/null
kubectl -n "$NAMESPACE" rollout status "statefulset/${RELEASE}-valkey" --timeout=180s >/dev/null 2>&1 || true
IMAGE_V01="$(kubectl -n "$NAMESPACE" get deployment "${RELEASE}-control-plane" -o jsonpath='{.spec.template.spec.containers[0].image}')"
[ "$IMAGE_V01" = "${GHCR_REGISTRY}/control-plane@${CP_DIGEST_V01}" ] || fail "v0.1 control-plane image is ${IMAGE_V01}"
PG_POD="$(primary_pod)"
echo "    v0.1 image: ${IMAGE_V01}"
echo "    bundled Postgres primary: ${PG_POD}"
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
./scripts/backup-control-plane.sh backup --namespace "$NAMESPACE" --pod "$PG_POD" --database "$DATABASE" --output "$TMP/pre-upgrade.sql"
(cd "$TMP" && if command -v sha256sum >/dev/null 2>&1; then sha256sum -c pre-upgrade.sql.sha256 >/dev/null; else shasum -a 256 -c pre-upgrade.sql.sha256 >/dev/null; fi)
./scripts/backup-control-plane.sh restore "$TMP/pre-upgrade.sql" --namespace "$NAMESPACE" --pod "$PG_POD" --database "$RESTORE_DATABASE"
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
[ "$IMAGE_AFTER" = "${GHCR_REGISTRY}/control-plane@${CP_DIGEST_V02}" ] || fail "control plane image is ${IMAGE_AFTER}"
start_port_forward
verify_state "phase A v${V02_VERSION}" "$AUDIT_BASE"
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
verify_state "phase B v${V02_VERSION}" "$AUDIT_BASE"
echo "    migration applied and ${PENDING_TABLE}.${PENDING_COLUMN} recreated"

step "phase B rollback: schema stays migrated (forward-only rule)"
helm rollback "$RELEASE" 1 --namespace "$NAMESPACE" --wait --timeout 8m >/dev/null
kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-control-plane" --timeout=180s >/dev/null
[ "$(psql_db "$DATABASE" "select count(*) from information_schema.columns where table_name='${PENDING_TABLE}' and column_name='${PENDING_COLUMN}'")" = "1" ] \
  || fail "rollback unexpectedly removed the migrated column"
start_port_forward
verify_state "phase B rollback" "$AUDIT_BASE"
echo "    helm rollback restored old pods; migrated column and data remain"

step "host upgrade rehearsal passed"
