#!/usr/bin/env bash
# Rehearse control-plane disaster recovery on a second kind cluster with a
# real OCI registry.
#
#   scripts/rehearse-disaster-recovery.sh
#
# What it does:
#   1. backs up the dev control-plane Postgres (`scripts/backup-control-plane.sh`)
#      and records source row counts plus the sealed-snapshot count;
#   2. pushes the first-party images and a tiny probe app image to the dev Zot
#      registry (a real OCI registry the second cluster pulls from);
#   3. creates a throwaway kind cluster, installs standalone Postgres/Valkey and
#      restores the backup into a fresh database before starting the chart;
#   4. starts the Stratus chart configured to pull all first-party images from
#      Zot, restores the same APP_KEY/sealing key into the release Secret, and
#      restarts the control plane and operator;
#   5. verifies restored rows, token auth, and a sealed-snapshot dry-run reseal
#      with zero unopenable values, then creates an environment on the restored
#      app, deploys the probe image from Zot, and checks the DR gateway serves
#      it and the operator decrypted a sealed env value into the pod.
#
# Everything in the second cluster, the pushed registry tags, and the temporary
# backup are removed on exit (including after failures).
#
# The dev cluster must be the current kube context (`kind-stratus`); the drill
# never changes the global kube context and uses a temporary kubeconfig for
# the DR cluster.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SOURCE_CLUSTER="${STRATUS_DR_SOURCE_CLUSTER:-${STRATUS_KIND_CLUSTER:-stratus}}"
SOURCE_CONTEXT="kind-${SOURCE_CLUSTER}"
SOURCE_NAMESPACE="${STRATUS_DR_SOURCE_NAMESPACE:-default}"
SOURCE_POD="${STRATUS_DR_SOURCE_POD:-deploy/stratus-postgres}"
SOURCE_DATABASE="${STRATUS_DR_SOURCE_DATABASE:-stratus}"

DR_CLUSTER="${STRATUS_DR_CLUSTER:-stratus-dr}"
RELEASE="${STRATUS_DR_RELEASE:-stratus-dr}"
NAMESPACE="${STRATUS_DR_NAMESPACE:-stratus-dr}"
DATABASE="${STRATUS_DR_DATABASE:-stratus_dr}"
DOMAIN="${STRATUS_DR_DOMAIN:-dr.local}"
PASSWORD="${STRATUS_DR_PASSWORD:-stratus-dr}"
PORT="${STRATUS_DR_PORT:-18012}"
GATEWAY_PORT="${STRATUS_DR_GATEWAY_PORT:-18013}"
TAG="${STRATUS_DR_TAG:-dr}"

REGISTRY_PUSH="${STRATUS_DR_PUSH_REGISTRY:-127.0.0.1:5050}"
REGISTRY_PULL="${STRATUS_DR_REGISTRY:-host.docker.internal:5050}"

APP_KEY="${STRATUS_DR_APP_KEY:-}"
SECRET_KEY="${STRATUS_DR_SECRET_KEY:-}"
if [ -z "$SECRET_KEY" ]; then
  SECRET_KEY_FILE="${STRATUS_DR_SECRET_KEY_FILE:-/tmp/stratus-key}"
  [ -f "$SECRET_KEY_FILE" ] && SECRET_KEY="$(tr -d '\r\n' <"$SECRET_KEY_FILE")"
fi
if [ -z "$APP_KEY" ] && [ -f "$ROOT/.dev/env" ]; then
  APP_KEY="$(grep -E '^APP_KEY=' "$ROOT/.dev/env" | head -1 | cut -d= -f2- | tr -d '"' | tr -d '\r\n')"
fi

for tool in kubectl helm kind docker curl python3 shasum; do
  command -v "$tool" >/dev/null 2>&1 || { echo "missing $tool" >&2; exit 1; }
done
[ -n "$SECRET_KEY" ] || { echo "missing sealing key: set STRATUS_DR_SECRET_KEY or STRATUS_DR_SECRET_KEY_FILE" >&2; exit 1; }
[ -n "$APP_KEY" ] || { echo "missing APP_KEY: set STRATUS_DR_APP_KEY or keep .dev/env" >&2; exit 1; }
TOKEN="${STRATUS_DR_TOKEN:-$(cat /tmp/stratus-token 2>/dev/null || true)}"
[ -n "$TOKEN" ] || { echo "missing API token: set STRATUS_DR_TOKEN or write /tmp/stratus-token" >&2; exit 1; }
[[ "$DATABASE" =~ ^[A-Za-z0-9_]+$ ]] || { echo "invalid database name: $DATABASE" >&2; exit 1; }

TMP="$(mktemp -d "${TMPDIR:-/tmp}/stratus-dr.XXXXXX")"
chmod 700 "$TMP"
DR_KUBECONFIG="$TMP/dr.kubeconfig"
CP_PF_PID=""
GW_PF_PID=""
TAGGED_NODE_IMAGE=0
PUSHED=0
PULLED_IMAGES=()
PROBE_IMAGE=""
CLUSTER_STARTED=0
PUSHED_REPOS=("stratus/control-plane" "stratus/operator" "stratus/gateway" "stratus/wake-proxy" "stratus/dr-probe" "stratus/dr-postgres" "stratus/dr-valkey")

dr_kubectl() {
  kubectl --kubeconfig "$DR_KUBECONFIG" "$@"
}

psql_source() {
  kubectl -n "$SOURCE_NAMESPACE" exec "$SOURCE_POD" -- psql -U postgres -d "$SOURCE_DATABASE" -tAc "$1" | tr -d '[:space:]'
}

psql_dr() {
  dr_kubectl -n "$NAMESPACE" exec deploy/dr-postgres -- psql -U postgres -d "$DATABASE" -tAc "$1" | tr -d '[:space:]'
}

delete_registry_tag() {
  local repo="$1" tag="$2" digest code
  digest="$(curl -sI "http://${REGISTRY_PUSH}/v2/${repo}/manifests/${tag}" 2>/dev/null \
    | awk 'tolower($1) == "docker-content-digest:" { print $2 }' | tr -d '\r' | tail -1)"
  [ -n "$digest" ] || return 0
  code="$(curl -s -o /dev/null -w '%{http_code}' -X DELETE \
    "http://${REGISTRY_PUSH}/v2/${repo}/manifests/${digest}" 2>/dev/null || true)"
  [ "$code" = "202" ] || [ "$code" = "200" ] || true
}

cleanup() {
  local status=$?
  [ -n "$CP_PF_PID" ] && kill "$CP_PF_PID" 2>/dev/null || true
  [ -n "$GW_PF_PID" ] && kill "$GW_PF_PID" 2>/dev/null || true
  if [ "$CLUSTER_STARTED" = "1" ]; then
    kind delete cluster --name "$DR_CLUSTER" >/dev/null 2>&1 || true
  fi
  if [ "$PUSHED" = "1" ]; then
    for repo in "${PUSHED_REPOS[@]}"; do
      delete_registry_tag "$repo" "$TAG"
    done
    for image in control-plane operator gateway wake-proxy; do
      docker rmi "${REGISTRY_PUSH}/stratus/${image}:${TAG}" >/dev/null 2>&1 || true
    done
    docker rmi "${REGISTRY_PUSH}/stratus/dr-postgres:${TAG}" "${REGISTRY_PUSH}/stratus/dr-valkey:${TAG}" >/dev/null 2>&1 || true
  fi
  if [ "${#PULLED_IMAGES[@]}" -gt 0 ]; then
    docker rmi "${PULLED_IMAGES[@]}" >/dev/null 2>&1 || true
  fi
  if [ -n "$PROBE_IMAGE" ]; then
    docker rmi "$PROBE_IMAGE" >/dev/null 2>&1 || true
  fi
  if [ "$TAGGED_NODE_IMAGE" = "1" ]; then
    docker rmi "kindest/node:v1.32.2" >/dev/null 2>&1 || true
  fi
  rm -rf "$TMP"
  if [ "$status" -ne 0 ]; then
    echo "disaster recovery rehearsal failed (exit $status); throwaway resources cleaned up" >&2
  fi
}
trap cleanup EXIT

step() { echo "==> $*"; }
fail() { echo "FAIL: $*" >&2; exit 1; }
info() { echo "    $*"; }

json_value() {
  python3 -c 'import json,sys; data=json.load(sys.stdin); print(eval(sys.argv[1], {"d": data}))' "$1"
}

http_code() {
  local method="$1" path="$2" body="${3:-}"
  local args=(-sS -o "$TMP/response.json" -w '%{http_code}' -X "$method"
    -H "Host: console.${DOMAIN}" -H "Accept: application/json"
    -H "Authorization: Bearer ${TOKEN}")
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

start_forward() {
  local service="$1" port="$2" target="$3" log="$4"
  dr_kubectl -n "$NAMESPACE" port-forward "svc/${service}" "${port}:${target}" >"$TMP/${log}" 2>&1 &
  echo $!
}

step "preflight: primary dev cluster and registry"
CURRENT_CONTEXT="$(kubectl config current-context 2>/dev/null || true)"
[ "$CURRENT_CONTEXT" = "$SOURCE_CONTEXT" ] || fail "current kube context is '${CURRENT_CONTEXT}', expected '${SOURCE_CONTEXT}' (the drill never switches it)"
kubectl -n "$SOURCE_NAMESPACE" get "$SOURCE_POD" >/dev/null 2>&1 || fail "primary Postgres target ${SOURCE_NAMESPACE}/${SOURCE_POD} not found"
if kind get clusters 2>/dev/null | grep -qx "$DR_CLUSTER"; then
  fail "kind cluster ${DR_CLUSTER} already exists; delete it or set STRATUS_DR_CLUSTER"
fi
curl -sf "http://${REGISTRY_PUSH}/v2/_catalog" >/dev/null || fail "registry ${REGISTRY_PUSH} is not reachable"
for image in control-plane operator gateway wake-proxy; do
  docker image inspect "stratus/${image}:local" >/dev/null 2>&1 || fail "missing local image stratus/${image}:local; run make install-local first"
done
info "context ${CURRENT_CONTEXT}, source ${SOURCE_NAMESPACE}/${SOURCE_POD}/${SOURCE_DATABASE}, registry ${REGISTRY_PUSH}"

step "record source counts and seeded data"
ORG_COUNT="$(psql_source 'select count(*) from organizations')"
APP_COUNT="$(psql_source 'select count(*) from applications')"
ENV_COUNT="$(psql_source 'select count(*) from environments')"
TOKEN_COUNT="$(psql_source 'select count(*) from api_tokens')"
DEPLOY_COUNT="$(psql_source 'select count(*) from deployments')"
MIGRATION_COUNT="$(psql_source 'select count(*) from migrations')"
SEALED_SNAPSHOTS="$(psql_source "select count(*) from deployments where config like 'enc:v1:%'")"
AUDIT_COUNT="$(psql_source 'select count(*) from audit_logs')"
[ "$ORG_COUNT" -gt 0 ] && [ "$APP_COUNT" -gt 0 ] && [ "$ENV_COUNT" -gt 0 ] && [ "$TOKEN_COUNT" -gt 0 ] \
  || fail "primary database ${SOURCE_DATABASE} has no seeded org/app/environment/token data"
info "orgs=${ORG_COUNT} apps=${APP_COUNT} envs=${ENV_COUNT} tokens=${TOKEN_COUNT} deployments=${DEPLOY_COUNT} migrations=${MIGRATION_COUNT} sealed_snapshots=${SEALED_SNAPSHOTS} audit=${AUDIT_COUNT}"

step "back up primary control-plane database"
"$ROOT/scripts/backup-control-plane.sh" backup \
  --namespace "$SOURCE_NAMESPACE" --pod "$SOURCE_POD" --database "$SOURCE_DATABASE" \
  --output "$TMP/control-plane.sql" >/dev/null
(cd "$TMP" && shasum -a 256 -c control-plane.sql.sha256 >/dev/null)
BACKUP_BYTES="$(wc -c <"$TMP/control-plane.sql" | tr -d ' ')"
info "backup written and checksum verified (${BACKUP_BYTES} bytes)"

step "push first-party images and probe app to Zot (${REGISTRY_PUSH})"
for image in control-plane operator gateway wake-proxy; do
  docker tag "stratus/${image}:local" "${REGISTRY_PUSH}/stratus/${image}:${TAG}"
  docker push "${REGISTRY_PUSH}/stratus/${image}:${TAG}" >/dev/null
done
PUSHED=1
for pair in "pgvector/pgvector:pg17:stratus/dr-postgres" "valkey/valkey:8:stratus/dr-valkey"; do
  src="${pair%:stratus/*}"
  repo="stratus/${pair##*:stratus/}"
  if ! docker image inspect "$src" >/dev/null 2>&1; then
    docker pull "$src" >/dev/null
    PULLED_IMAGES+=("$src")
  fi
  docker tag "$src" "${REGISTRY_PUSH}/${repo}:${TAG}"
  docker push "${REGISTRY_PUSH}/${repo}:${TAG}" >/dev/null
done
mkdir -p "$TMP/probe"
cat >"$TMP/probe/Dockerfile" <<'EOF'
FROM alpine:latest
COPY start.sh /start.sh
RUN chmod +x /start.sh
USER 1000:1000
EXPOSE 8080
CMD ["/start.sh"]
EOF
cat >"$TMP/probe/start.sh" <<'EOF'
#!/bin/sh
while true; do
  { printf 'HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 12\r\nConnection: close\r\n\r\ndr-recovered'; } | nc -l -p 8080 >/dev/null 2>&1 || true
done
EOF
chmod +x "$TMP/probe/start.sh"
PROBE_IMAGE="${REGISTRY_PUSH}/stratus/dr-probe:${TAG}"
docker build -q -t "$PROBE_IMAGE" "$TMP/probe" >/dev/null
docker push "$PROBE_IMAGE" >/dev/null
for repo in stratus/control-plane stratus/operator stratus/gateway stratus/wake-proxy stratus/dr-probe stratus/dr-postgres stratus/dr-valkey; do
  code="$(curl -s -o /dev/null -w '%{http_code}' "http://${REGISTRY_PUSH}/v2/${repo}/manifests/${TAG}")"
  [ "$code" = "200" ] || fail "registry manifest ${repo}:${TAG} returned ${code}"
done
info "pushed and verified seven manifests"

step "create throwaway kind cluster ${DR_CLUSTER}"
if ! docker image inspect "kindest/node:v1.32.2" >/dev/null 2>&1; then
  if docker inspect "${SOURCE_CLUSTER}-control-plane" >/dev/null 2>&1; then
    NODE_IMAGE_ID="$(docker inspect "${SOURCE_CLUSTER}-control-plane" --format '{{.Image}}')"
    if docker image inspect "$NODE_IMAGE_ID" >/dev/null 2>&1; then
      docker tag "$NODE_IMAGE_ID" "kindest/node:v1.32.2"
      TAGGED_NODE_IMAGE=1
    fi
  fi
fi
cat >"$TMP/kind.yaml" <<EOF
kind: Cluster
apiVersion: kind.x-k8s.io/v1alpha4
nodes:
  - role: control-plane
containerdConfigPatches:
  - |-
    [plugins."io.containerd.grpc.v1.cri".registry.mirrors."${REGISTRY_PULL}"]
      endpoint = ["http://${REGISTRY_PULL}"]
    [plugins."io.containerd.grpc.v1.cri".registry.configs."${REGISTRY_PULL}".tls]
      insecure_skip_verify = true
EOF
CLUSTER_STARTED=1
if ! kind create cluster --name "$DR_CLUSTER" --image kindest/node:v1.32.2 \
  --config "$TMP/kind.yaml" --kubeconfig "$DR_KUBECONFIG" --wait 120s >"$TMP/kind-create.log" 2>&1; then
  tail -20 "$TMP/kind-create.log" >&2
  fail "kind cluster creation failed"
fi
dr_kubectl get nodes >/dev/null
info "second cluster ready"

step "install standalone Postgres/Valkey and restore the backup"
dr_kubectl create namespace "$NAMESPACE" >/dev/null
dr_kubectl -n "$NAMESPACE" apply -f - >/dev/null <<EOF
apiVersion: apps/v1
kind: Deployment
metadata:
  name: dr-postgres
spec:
  replicas: 1
  selector:
    matchLabels:
      app: dr-postgres
  template:
    metadata:
      labels:
        app: dr-postgres
    spec:
      containers:
        - name: postgres
          image: ${REGISTRY_PULL}/stratus/dr-postgres:${TAG}
          env:
            - name: POSTGRES_PASSWORD
              value: postgres
            - name: POSTGRES_DB
              value: "postgres"
          ports:
            - containerPort: 5432
          readinessProbe:
            exec:
              command: ["pg_isready", "-U", "postgres"]
            periodSeconds: 2
---
apiVersion: v1
kind: Service
metadata:
  name: dr-postgres
spec:
  selector:
    app: dr-postgres
  ports:
    - port: 5432
      targetPort: 5432
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: dr-valkey
spec:
  replicas: 1
  selector:
    matchLabels:
      app: dr-valkey
  template:
    metadata:
      labels:
        app: dr-valkey
    spec:
      containers:
        - name: valkey
          image: ${REGISTRY_PULL}/stratus/dr-valkey:${TAG}
          ports:
            - containerPort: 6379
          readinessProbe:
            tcpSocket:
              port: 6379
            periodSeconds: 2
---
apiVersion: v1
kind: Service
metadata:
  name: dr-valkey
spec:
  selector:
    app: dr-valkey
  ports:
    - port: 6379
      targetPort: 6379
EOF
if ! dr_kubectl -n "$NAMESPACE" rollout status deploy/dr-postgres --timeout=240s >/dev/null; then
  dr_kubectl -n "$NAMESPACE" get pods -o wide >&2 || true
  dr_kubectl -n "$NAMESPACE" describe pods >&2 || true
  fail "DR Postgres did not become ready"
fi
if ! dr_kubectl -n "$NAMESPACE" rollout status deploy/dr-valkey --timeout=240s >/dev/null; then
  dr_kubectl -n "$NAMESPACE" get pods -o wide >&2 || true
  dr_kubectl -n "$NAMESPACE" describe pods >&2 || true
  fail "DR Valkey did not become ready"
fi
for _ in $(seq 1 60); do
  if dr_kubectl -n "$NAMESPACE" exec deploy/dr-postgres -- pg_isready -U postgres >/dev/null 2>&1; then break; fi
  sleep 2
done
PG_URL="postgres://postgres:postgres@dr-postgres.${NAMESPACE}.svc.cluster.local:5432/${DATABASE}?sslmode=disable"
VALKEY_URL="redis://dr-valkey.${NAMESPACE}.svc.cluster.local:6379"
KUBECONFIG="$DR_KUBECONFIG" "$ROOT/scripts/backup-control-plane.sh" restore "$TMP/control-plane.sql" \
  --namespace "$NAMESPACE" --pod deploy/dr-postgres --database "$DATABASE"
RESTORED_TABLES="$(psql_dr "select count(*) from information_schema.tables where table_schema='public'")"
[ "$RESTORED_TABLES" -gt 0 ] || fail "restored database has no tables"
[ "$(psql_dr 'select count(*) from organizations')" = "$ORG_COUNT" ] || fail "restored organizations count mismatch"
[ "$(psql_dr 'select count(*) from applications')" = "$APP_COUNT" ] || fail "restored applications count mismatch"
[ "$(psql_dr 'select count(*) from environments')" = "$ENV_COUNT" ] || fail "restored environments count mismatch"
[ "$(psql_dr 'select count(*) from api_tokens')" = "$TOKEN_COUNT" ] || fail "restored api_tokens count mismatch"
[ "$(psql_dr 'select count(*) from deployments')" = "$DEPLOY_COUNT" ] || fail "restored deployments count mismatch"
[ "$(psql_dr 'select count(*) from migrations')" = "$MIGRATION_COUNT" ] || fail "restored migrations count mismatch"
[ "$(psql_dr 'select count(*) from audit_logs')" -ge "$AUDIT_COUNT" ] || fail "restored audit_logs count below source"
info "restored ${RESTORED_TABLES} public tables; org/app/env/token/deployment/migration counts match source"

step "install Stratus release ${RELEASE} pulling from ${REGISTRY_PULL}"
dr_kubectl apply --server-side --force-conflicts -f "$ROOT/deploy/helm/stratus/crds/stratus.yaml" >/dev/null
cat >"$TMP/values.yaml" <<EOF
image:
  repository: ${REGISTRY_PULL}/stratus/control-plane
  tag: ${TAG}
  pullPolicy: IfNotPresent
mcp:
  enabled: false
operator:
  enabled: true
  image:
    repository: ${REGISTRY_PULL}/stratus/operator
    tag: ${TAG}
  wakeProxyImage:
    repository: ${REGISTRY_PULL}/stratus/wake-proxy
    tag: ${TAG}
gateway:
  image:
    repository: ${REGISTRY_PULL}/stratus/gateway
    tag: ${TAG}
  service:
    type: ClusterIP
  tls:
    enabled: false
    autoCertificates: false
postgres:
  mode: external
  url: ${PG_URL}
valkey:
  enabled: false
  url: ${VALKEY_URL}
registry:
  enabled: false
  url: ${REGISTRY_PULL}
buildkit:
  enabled: false
build:
  inCluster: "false"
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
    STRATUS_NAMESPACE: ${NAMESPACE}
EOF
KUBECONFIG="$DR_KUBECONFIG" helm upgrade --install "$RELEASE" "$ROOT/deploy/helm/stratus" \
  --namespace "$NAMESPACE" --skip-crds -f "$TMP/values.yaml" \
  --wait --timeout 6m >/dev/null
dr_kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-control-plane" --timeout=180s >/dev/null
dr_kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-operator" --timeout=180s >/dev/null
MIGRATE_OUTPUT="$(dr_kubectl -n "$NAMESPACE" logs "deploy/${RELEASE}-control-plane" -c migrate 2>/dev/null || true)"
printf '%s' "$MIGRATE_OUTPUT" | grep -q "No pending migrations found." \
  || fail "migrate init container did not report a no-op on the restored database: ${MIGRATE_OUTPUT}"
IMAGE_CP="$(dr_kubectl -n "$NAMESPACE" get deploy "${RELEASE}-control-plane" -o jsonpath='{.spec.template.spec.containers[0].image}')"
[ "$IMAGE_CP" = "${REGISTRY_PULL}/stratus/control-plane:${TAG}" ] || fail "control plane image is ${IMAGE_CP}, expected Zot image"
info "chart installed from Zot; migrate no-op on restored schema; control plane image ${IMAGE_CP}"

step "restore APP_KEY and sealing key into the release Secret"
PATCH="$(PATCH_APP_KEY="$APP_KEY" PATCH_SECRET_KEY="$SECRET_KEY" python3 -c '
import json, os
print(json.dumps({"stringData": {
    "APP_KEY": os.environ["PATCH_APP_KEY"],
    "STRATUS_SECRET_KEY": os.environ["PATCH_SECRET_KEY"],
}}))
')"
dr_kubectl -n "$NAMESPACE" patch secret "${RELEASE}-secrets" --type merge -p "$PATCH" >/dev/null
dr_kubectl -n "$NAMESPACE" rollout restart deploy/"${RELEASE}-control-plane" deploy/"${RELEASE}-operator" >/dev/null
dr_kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-control-plane" --timeout=180s >/dev/null
dr_kubectl -n "$NAMESPACE" rollout status "deploy/${RELEASE}-operator" --timeout=180s >/dev/null
info "control plane and operator restarted with the restored keys"

step "verify restored API, token auth, and sealed data"
CP_PF_PID="$(start_forward "${RELEASE}-control-plane" "$PORT" 80 cp-forward.log)"
for _ in $(seq 1 60); do
  if [ "$(curl -s -o /dev/null -w '%{http_code}' -H "Host: console.${DOMAIN}" "http://127.0.0.1:${PORT}/up")" = "200" ]; then break; fi
  sleep 1
done
[ "$(curl -s -o /dev/null -w '%{http_code}' -H "Host: console.${DOMAIN}" "http://127.0.0.1:${PORT}/up")" = "200" ] || fail "DR control plane /up not 200"
api GET /api/health >/dev/null
api GET /api/organizations | python3 -c 'import json,sys; rows=json.load(sys.stdin); assert any(r.get("slug")=="local" for r in rows), "local organization missing"' \
  || fail "restored organization lookup failed"
api GET /api/applications | python3 -c 'import json,sys; rows=json.load(sys.stdin); assert any(r.get("slug")=="siren" for r in rows), "siren application missing"' \
  || fail "restored application lookup failed"
api GET /api/applications/siren/environments | python3 -c 'import json,sys; rows=json.load(sys.stdin); assert any(r.get("slug")=="staging" for r in rows), "staging environment missing"' \
  || fail "restored environment lookup failed"
api GET /api/tokens | python3 -c 'import json,sys; rows=json.load(sys.stdin); assert len(rows) >= 1, "no tokens restored"' \
  || fail "restored token list failed"

DR_SEALED="$(psql_dr "select count(*) from deployments where config like 'enc:v1:%'")"
[ "$DR_SEALED" = "$SEALED_SNAPSHOTS" ] || fail "sealed snapshot count changed: source ${SEALED_SNAPSHOTS}, DR ${DR_SEALED}"
RESEAL="$(api POST /api/maintenance/secrets/reseal '{"dry_run":true}')"
printf '%s' "$RESEAL" | python3 -c '
import json, sys
report = json.load(sys.stdin)
assert report.get("dry_run") is True, report
assert report.get("unopenable") == [], report
' || fail "reseal dry run reported unopenable sealed values: ${RESEAL}"
info "restored API + token auth ok; ${DR_SEALED} sealed snapshots open with the restored key (dry-run unopenable=0)"

step "recover a workload on the second cluster from the real registry"
SECRET_VALUE="dr-secret-value-123"
api POST /api/applications/siren/environments "{\"name\":\"DR Probe\",\"slug\":\"dr-probe\",\"branch\":\"main\",\"host\":\"dr-probe.${DOMAIN}\",\"image\":\"${REGISTRY_PULL}/stratus/dr-probe:${TAG}\",\"env\":{\"DR_RECOVERED\":\"yes\",\"DR_RECOVERED_SECRET\":\"${SECRET_VALUE}\"}}" >/dev/null
DEPLOY="$(api POST /api/environments/dr-probe/deploy "{\"image\":\"${REGISTRY_PULL}/stratus/dr-probe:${TAG}\"}")"
DEPLOY_ID="$(printf '%s' "$DEPLOY" | json_value 'd["deployment_id"]')"
[ -n "$DEPLOY_ID" ] || fail "deploy did not return a deployment id: ${DEPLOY}"
STATUS=""
for _ in $(seq 1 90); do
  STATUS="$(api GET "/api/deployments/${DEPLOY_ID}" | json_value 'd["status"]')"
  case "$STATUS" in
    succeeded) break ;;
    failed|health_failed|build_failed|deploy_commands_failed|post_deploy_failed|cancelled|rolled_back)
      dr_kubectl -n "$NAMESPACE" get pods -o wide >&2 || true
      dr_kubectl -n "$NAMESPACE" describe deploy/dr-probe >&2 || true
      dr_kubectl -n "$NAMESPACE" logs deploy/dr-probe --tail=30 >&2 || true
      fail "DR deploy ${DEPLOY_ID} ended ${STATUS}: $(api GET "/api/deployments/${DEPLOY_ID}")"
      ;;
  esac
  sleep 2
done
[ "$STATUS" = "succeeded" ] || fail "DR deploy ${DEPLOY_ID} did not succeed (last status: ${STATUS})"
dr_kubectl -n "$NAMESPACE" rollout status deploy/dr-probe --timeout=120s >/dev/null
info "deployment ${DEPLOY_ID} succeeded; image pulled from ${REGISTRY_PULL}"

POD_SECRET="$(dr_kubectl -n "$NAMESPACE" exec deploy/dr-probe -- sh -c 'printf %s "$DR_RECOVERED_SECRET"' | tr -d '\r\n')"
[ "$POD_SECRET" = "$SECRET_VALUE" ] || fail "operator did not decrypt sealed env value in the DR cluster (got '${POD_SECRET}')"
GW_PF_PID="$(start_forward "${RELEASE}-gateway" "$GATEWAY_PORT" 80 gw-forward.log)"
for _ in $(seq 1 60); do
  if [ "$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${GATEWAY_PORT}/healthz")" = "200" ]; then break; fi
  sleep 1
done
GATEWAY_CODE="$(curl -s -o "$TMP/gateway-body" -w '%{http_code}' -H "Host: dr-probe.${DOMAIN}" "http://127.0.0.1:${GATEWAY_PORT}/")"
[ "$GATEWAY_CODE" = "200" ] || fail "DR gateway returned ${GATEWAY_CODE} for dr-probe.${DOMAIN}"
grep -q "dr-recovered" "$TMP/gateway-body" || fail "DR gateway body did not contain the probe marker"
info "sealed env decrypted into the pod; gateway served dr-probe.${DOMAIN} with HTTP 200"

step "disaster recovery rehearsal passed"
