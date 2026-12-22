#!/usr/bin/env bash
# Rehearse installing a published GHCR Stratus release on a kind cluster.
#
#   scripts/rehearse-ghcr-install.sh
#
# Resolves the published chart and image manifest digests, verifies their
# keyless cosign signatures, installs the signed OCI chart with all five
# first-party images pinned by digest into a throwaway namespace, smoke-checks
# the control plane, gateway, operator, and wake-proxy pods, then removes the
# release, namespace, and databases. The operator Deployment stays disabled so
# a co-located rehearsal does not run a second cluster-wide operator; the
# published operator and wake-proxy images are exercised as standalone pods.
#
# Set STRATUS_CHART_VERSION and STRATUS_IMAGE_TAG for dev builds (for example
# chart 0.1.0-dev.g<sha> with images sha-<full-sha>). Defaults match Chart.yaml.
#
# Requires kubectl, helm, docker buildx, curl, python3, cosign, and the
# development Postgres/Valkey in the default namespace. Set
# STRATUS_REHEARSAL_VERIFY_IMAGES=0 only for pre-signing image digests; the
# chart signature is always verified.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
KIND_CLUSTER="${STRATUS_KIND_CLUSTER:-stratus}"
RELEASE="${STRATUS_RELEASE:-ghcr-probe}"
NAMESPACE="${STRATUS_RELEASE_NAMESPACE:-$RELEASE}"
DOMAIN="${STRATUS_INSTALL_DOMAIN:-ghcr.local}"
PASSWORD="${STRATUS_INSTALL_PASSWORD:-stratus-ghcr}"
PORT="${STRATUS_INSTALL_PORT:-18012}"
GATEWAY_PORT="${STRATUS_INSTALL_GATEWAY_PORT:-18013}"
VERSION="${STRATUS_CHART_VERSION:-$(python3 -c 'import re,sys; print(re.search(r"^version:\s*(\S+)", open(sys.argv[1]).read(), re.M).group(1))' "$ROOT/deploy/helm/stratus/Chart.yaml")}"
IMAGE_TAG="${STRATUS_IMAGE_TAG:-$VERSION}"
REGISTRY="${STRATUS_GHCR_REGISTRY:-ghcr.io/flakolefluk/stratus}"
CHART_REPO="${REGISTRY}/charts/stratus"
COSIGN="${STRATUS_COSIGN:-cosign}"
VERIFY_IMAGES="${STRATUS_REHEARSAL_VERIFY_IMAGES:-1}"
DATABASE="${STRATUS_REHEARSAL_PG_DATABASE:-stratus_ghcr}"
PG_URL="${STRATUS_REHEARSAL_PG_URL:-postgres://postgres:postgres@stratus-postgres.default.svc.cluster.local:5432/${DATABASE}?sslmode=disable}"
REDIS_URL="${STRATUS_REHEARSAL_REDIS_URL:-redis://stratus-valkey.default.svc.cluster.local:6379}"

CP_REPO="$REGISTRY/control-plane"
OP_REPO="$REGISTRY/operator"
GW_REPO="$REGISTRY/gateway"
WP_REPO="$REGISTRY/wake-proxy"
MCP_REPO="$REGISTRY/mcp"

CP_DIGEST="${STRATUS_IMAGE_DIGEST:-}"
OP_DIGEST="${STRATUS_OPERATOR_IMAGE_DIGEST:-}"
GW_DIGEST="${STRATUS_GATEWAY_IMAGE_DIGEST:-}"
WP_DIGEST="${STRATUS_WAKE_PROXY_IMAGE_DIGEST:-}"
MCP_DIGEST="${STRATUS_MCP_IMAGE_DIGEST:-}"

[[ "$DATABASE" =~ ^[A-Za-z0-9_]+$ ]] || { echo "invalid database name: $DATABASE" >&2; exit 1; }

for tool in kubectl helm curl docker python3; do
  command -v "$tool" >/dev/null 2>&1 || { echo "missing $tool" >&2; exit 1; }
done
command -v "$COSIGN" >/dev/null 2>&1 || { echo "missing cosign (set STRATUS_COSIGN)" >&2; exit 1; }

TMP="$(mktemp -d "${TMPDIR:-/tmp}/stratus-ghcr.XXXXXX")"
PF_PID=""

psql_admin() {
  kubectl --context "kind-${KIND_CLUSTER}" -n default exec deploy/stratus-postgres -- psql -U postgres -d postgres -v ON_ERROR_STOP=1 "$@"
}

cleanup() {
  local status=$?
  if [ -n "$PF_PID" ]; then
    kill "$PF_PID" 2>/dev/null || true
    wait "$PF_PID" 2>/dev/null || true
  fi
  helm uninstall "$RELEASE" -n "$NAMESPACE" --wait >/dev/null 2>&1 || true
  kubectl --context "kind-${KIND_CLUSTER}" delete namespace "$NAMESPACE" --ignore-not-found --timeout=90s >/dev/null 2>&1 || true
  psql_admin -c "drop database if exists \"$DATABASE\" with (force)" >/dev/null 2>&1 || true
  rm -rf "$TMP"
  if [ "$status" -ne 0 ]; then
    echo "GHCR install rehearsal failed (exit $status); throwaway resources cleaned up" >&2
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
  local repository="$1" current="$2" digest
  if [ -n "$current" ]; then
    digest="$current"
  else
    digest="$(docker buildx imagetools inspect --format '{{.Manifest.Digest}}' "${repository}:${IMAGE_TAG}" 2>/dev/null | tr -d '\r\n')"
  fi
  [[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "invalid digest for ${repository} (got '$digest')"
  printf '%s\n' "$digest"
}

verify_signature() {
  local reference="$1" identity="${STRATUS_COSIGN_IDENTITY_REGEXP:-}"
  if [ -z "$identity" ]; then
    if [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
      identity='^https://github\.com/flakolefluk/stratus/\.github/workflows/release\.yml@refs/tags/v'"${VERSION}"'$'
    else
      identity='^https://github\.com/flakolefluk/stratus/\.github/workflows/images\.yml@refs/heads/main$'
    fi
  fi
  STRATUS_COSIGN="$COSIGN" STRATUS_COSIGN_IDENTITY_REGEXP="$identity" \
    bash "$ROOT/scripts/cosign-release.sh" verify "$reference" \
    || fail "cosign verification failed for $reference"
}

step "preflight: cluster and CRDs (kind-${KIND_CLUSTER})"
kubectl --context "kind-${KIND_CLUSTER}" get nodes >/dev/null
kubectl --context "kind-${KIND_CLUSTER}" apply --server-side --force-conflicts \
  -f "$ROOT/deploy/helm/stratus/crds/stratus.yaml" >/dev/null
echo "    CRDs applied server-side"

step "resolve published GHCR artifacts for chart $VERSION and images $IMAGE_TAG"
CHART_DIGEST="$(docker buildx imagetools inspect --format '{{.Manifest.Digest}}' "${CHART_REPO}:${VERSION}" 2>/dev/null | tr -d '\r\n')"
[[ "$CHART_DIGEST" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "could not resolve digest for ${CHART_REPO}:${VERSION} (got '$CHART_DIGEST')"
CP_DIGEST="$(resolve_digest "$CP_REPO" "$CP_DIGEST")"
OP_DIGEST="$(resolve_digest "$OP_REPO" "$OP_DIGEST")"
GW_DIGEST="$(resolve_digest "$GW_REPO" "$GW_DIGEST")"
WP_DIGEST="$(resolve_digest "$WP_REPO" "$WP_DIGEST")"
MCP_DIGEST="$(resolve_digest "$MCP_REPO" "$MCP_DIGEST")"
echo "    chart  $CHART_REPO@$CHART_DIGEST"
echo "    control-plane $CP_REPO@$CP_DIGEST"
echo "    operator      $OP_REPO@$OP_DIGEST"
echo "    gateway       $GW_REPO@$GW_DIGEST"
echo "    wake-proxy    $WP_REPO@$WP_DIGEST"
    echo "    mcp           $MCP_REPO@$MCP_DIGEST"

step "verify keyless signatures"
verify_signature "${CHART_REPO}@${CHART_DIGEST}"
echo "    verified ${CHART_REPO}@${CHART_DIGEST}"
if [ "$VERIFY_IMAGES" = "1" ] || [ "$VERIFY_IMAGES" = "true" ]; then
  for reference in "${CP_REPO}@${CP_DIGEST}" "${OP_REPO}@${OP_DIGEST}" "${GW_REPO}@${GW_DIGEST}" "${WP_REPO}@${WP_DIGEST}" "${MCP_REPO}@${MCP_DIGEST}"; do
    verify_signature "$reference"
    echo "    verified $reference"
  done
else
  echo "    WARNING: skipping image signature verification (STRATUS_REHEARSAL_VERIFY_IMAGES=$VERIFY_IMAGES)" >&2
fi

step "prepare throwaway database ${DATABASE}"
if psql_admin -tAc "select 1 from pg_database where datname='${DATABASE}'" | grep -q 1; then
  fail "database ${DATABASE} already exists; drop it or set STRATUS_REHEARSAL_PG_DATABASE"
fi
psql_admin -c "create database \"${DATABASE}\"" >/dev/null

# Throwaway local rehearsal: no public ingress and no token bootstrap, so
# smoke-check /api/health without the production default bearer gate.
step "install signed chart oci://${CHART_REPO}@${CHART_DIGEST} in ${NAMESPACE}"
helm upgrade --install "$RELEASE" "oci://${CHART_REPO}@${CHART_DIGEST}" \
  --namespace "$NAMESPACE" --create-namespace \
  --set domain="$DOMAIN" \
  --set ingress.enabled=false \
  --set ingress.host="console.${DOMAIN}" \
  --set secrets.dashboardPassword="$PASSWORD" \
  --set controlPlane.env.STRATUS_AUTH_REQUIRED=false \
  --set image.repository="$CP_REPO" --set image.digest="$CP_DIGEST" \
  --set operator.enabled=false \
  --set operator.image.repository="$OP_REPO" --set operator.image.digest="$OP_DIGEST" \
  --set operator.wakeProxyImage.repository="$WP_REPO" --set operator.wakeProxyImage.digest="$WP_DIGEST" \
  --set gateway.image.repository="$GW_REPO" --set gateway.image.digest="$GW_DIGEST" \
  --set mcp.image.repository="$MCP_REPO" --set mcp.image.digest="$MCP_DIGEST" \
  --set postgres.mode=external --set postgres.url="$PG_URL" \
  --set valkey.enabled=false --set valkey.url="$REDIS_URL" \
  --set registry.enabled=false \
  --set buildkit.enabled=false --set build.cache.enabled=false \
  --wait --timeout 6m >/dev/null

kubectl --context "kind-${KIND_CLUSTER}" -n "$NAMESPACE" rollout status "deploy/${RELEASE}-control-plane" --timeout=180s >/dev/null
kubectl --context "kind-${KIND_CLUSTER}" -n "$NAMESPACE" rollout status "deploy/${RELEASE}-gateway" --timeout=180s >/dev/null
kubectl --context "kind-${KIND_CLUSTER}" -n "$NAMESPACE" rollout status "deploy/${RELEASE}-mcp" --timeout=180s >/dev/null

step "check every running container is pinned by digest"
images="$(kubectl --context "kind-${KIND_CLUSTER}" -n "$NAMESPACE" get pods -o jsonpath='{range .items[*].spec.containers[*]}{.image}{"\n"}{end}')"
[ -n "$images" ] || fail "no pods found in $NAMESPACE"
while IFS= read -r image; do
  [ -z "$image" ] && continue
  case "$image" in
    *@sha256:*) ;;
    *) fail "container image is not digest-pinned: $image" ;;
  esac
done <<<"$images"
echo "    all pod images are pinned by sha256 digest"

step "smoke-run published operator and wake-proxy images"
kubectl --context "kind-${KIND_CLUSTER}" -n "$NAMESPACE" run "${RELEASE}-operator-smoke" \
  --image="${OP_REPO}@${OP_DIGEST}" --restart=Never --labels="stratus.dev/rehearsal=operator" \
  --env="RUST_LOG=info" >/dev/null
kubectl --context "kind-${KIND_CLUSTER}" -n "$NAMESPACE" run "${RELEASE}-wake-proxy-smoke" \
  --image="${WP_REPO}@${WP_DIGEST}" --restart=Never --labels="stratus.dev/rehearsal=wake-proxy" \
  --env="RUST_LOG=info" --env="WAKE_PROXY_LISTEN=0.0.0.0:9999" --env="WAKE_TARGET_DEPLOYMENT=stratus" \
  --env="WAKE_TARGET_SERVICE=stratus" >/dev/null
pod_logs() {
  kubectl --context "kind-${KIND_CLUSTER}" -n "$NAMESPACE" logs "$1" 2>/dev/null || true
}
operator_logs=""
wake_proxy_logs=""
for _ in $(seq 1 60); do
  operator_logs="$(pod_logs "${RELEASE}-operator-smoke")"
  wake_proxy_logs="$(pod_logs "${RELEASE}-wake-proxy-smoke")"
  if printf '%s\n' "$operator_logs" | grep -F 'stratus operator started' >/dev/null \
    && printf '%s\n' "$wake_proxy_logs" | grep -F 'wake proxy started' >/dev/null; then
    break
  fi
  sleep 1
done
printf '%s\n' "$operator_logs" | grep -F 'stratus operator started' >/dev/null \
  || fail "operator image did not start (logs: $(printf '%s\n' "$operator_logs" | tail -5))"
printf '%s\n' "$wake_proxy_logs" | grep -F 'wake proxy started' >/dev/null \
  || fail "wake-proxy image did not start (logs: $(printf '%s\n' "$wake_proxy_logs" | tail -5))"
kubectl --context "kind-${KIND_CLUSTER}" -n "$NAMESPACE" delete pod "${RELEASE}-operator-smoke" "${RELEASE}-wake-proxy-smoke" --wait=false >/dev/null
echo "    operator and wake-proxy started from pinned digests"

step "health check through the control-plane and gateway services"
kubectl --context "kind-${KIND_CLUSTER}" -n "$NAMESPACE" port-forward "svc/${RELEASE}-control-plane" "${PORT}:80" >"$TMP/port-forward.log" 2>&1 &
PF_PID=$!
up_code=""
for _ in $(seq 1 60); do
  up_code="$(curl -s -o /dev/null -w '%{http_code}' -H "Host: console.${DOMAIN}" "http://127.0.0.1:${PORT}/up" || true)"
  [ "$up_code" = "200" ] && break
  sleep 1
done
[ "$up_code" = "200" ] || fail "control-plane /up returned '$up_code'"
health="$(curl -s -o "$TMP/health.json" -w '%{http_code}' -H "Host: console.${DOMAIN}" "http://127.0.0.1:${PORT}/api/health")"
[ "$health" = "200" ] || fail "control-plane /api/health returned '$health': $(cat "$TMP/health.json")"
echo "    console /up 200, /api/health 200 $(cat "$TMP/health.json")"
kill "$PF_PID" 2>/dev/null || true
wait "$PF_PID" 2>/dev/null || true
PF_PID=""

kubectl --context "kind-${KIND_CLUSTER}" -n "$NAMESPACE" port-forward "svc/${RELEASE}-gateway" "${GATEWAY_PORT}:80" >"$TMP/gateway-port-forward.log" 2>&1 &
PF_PID=$!
gateway_code=""
for _ in $(seq 1 30); do
  gateway_code="$(curl -s -o /dev/null -w '%{http_code}' -H "Host: unknown.${DOMAIN}" "http://127.0.0.1:${GATEWAY_PORT}/" || true)"
  [ "$gateway_code" != "000" ] && [ -n "$gateway_code" ] && break
  sleep 1
done
[ "$gateway_code" != "000" ] && [ -n "$gateway_code" ] || fail "gateway did not answer on port ${GATEWAY_PORT}"
echo "    gateway answered HTTP $gateway_code for an unknown host"

step "cleanup"
helm uninstall "$RELEASE" -n "$NAMESPACE" --wait >/dev/null
kubectl --context "kind-${KIND_CLUSTER}" delete namespace "$NAMESPACE" --ignore-not-found --timeout=90s >/dev/null
psql_admin -c "drop database if exists \"$DATABASE\" with (force)" >/dev/null
echo "    removed release $RELEASE, namespace $NAMESPACE, and database $DATABASE"
echo
echo "GHCR install rehearsal passed for chart $VERSION and images $IMAGE_TAG"
