#!/usr/bin/env bash
# Install a second Stratus release into the current kind cluster from locally
# built binaries, using the development Postgres/Valkey as external services.
#
#   STRATUS_BIN_DIR=/tmp scripts/install-local-release.sh
#
# This is an install smoke test for the chart: it exercises release-scoped
# names, migrations, secrets, the control plane, and the gateway without
# publishing images. CNPG (bundled Postgres), Zot (registry), and BuildKit are
# opt-in.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${STRATUS_BIN_DIR:-/tmp}"
RELEASE="${STRATUS_RELEASE:-stratus-two}"
NAMESPACE="${STRATUS_RELEASE_NAMESPACE:-stratus-two}"
DOMAIN="${STRATUS_INSTALL_DOMAIN:-two.local}"
PASSWORD="${STRATUS_INSTALL_PASSWORD:-stratus-install}"
PORT="${STRATUS_INSTALL_PORT:-18000}"
REGISTRY_PORT="${STRATUS_INSTALL_REGISTRY_PORT:-18001}"
KIND_CLUSTER="${STRATUS_KIND_CLUSTER:-stratus}"
PG_URL="${STRATUS_INSTALL_PG_URL:-postgres://postgres:postgres@stratus-postgres.default.svc.cluster.local:5432/stratus_two?sslmode=disable}"
POSTGRES_MODE="${STRATUS_INSTALL_POSTGRES:-external}"
CNPG_VERSION="${STRATUS_CNPG_VERSION:-1.31.0}"
VALKEY_URL="${STRATUS_INSTALL_REDIS_URL:-redis://stratus-valkey.default.svc.cluster.local:6379}"
REGISTRY_MODE="${STRATUS_INSTALL_REGISTRY:-0}"
REGISTRY_IMAGE="${STRATUS_INSTALL_REGISTRY_IMAGE:-ghcr.io/project-zot/zot:latest}"
BUILDKIT_MODE="${STRATUS_INSTALL_BUILDKIT:-0}"
BUILDKIT_IMAGE="${STRATUS_INSTALL_BUILDKIT_IMAGE:-moby/buildkit:rootless}"
BUILDKIT_PORT="${STRATUS_INSTALL_BUILDKIT_PORT:-18002}"

for binary in stratus-control-plane stratus-operator stratus-gateway stratus-wake-proxy; do
  if [ ! -x "$BIN_DIR/$binary" ]; then
    echo "missing $BIN_DIR/$binary; build it or set STRATUS_BIN_DIR" >&2
    exit 1
  fi
done
MCP_MODE="${STRATUS_INSTALL_MCP:-auto}"
if [ "$MCP_MODE" = "auto" ] && [ -x "$BIN_DIR/stratus-mcp" ]; then
  MCP_MODE=1
fi

STAGE="$ROOT/dist/local-images"
rm -rf "$STAGE"
mkdir -p "$STAGE"/{control-plane,operator,gateway,wake-proxy,mcp}

cp "$BIN_DIR/stratus-control-plane" "$STAGE/control-plane/stratus-control-plane"
cp -R "$ROOT/apps/control-plane/database" "$STAGE/control-plane/database"
cp -R "$ROOT/apps/control-plane/resources/views" "$STAGE/control-plane/views"
cp -R "$ROOT/apps/control-plane/public" "$STAGE/control-plane/public"
cp "$BIN_DIR/stratus-operator" "$STAGE/operator/stratus-operator"
cp "$BIN_DIR/stratus-gateway" "$STAGE/gateway/stratus-gateway"
cp "$BIN_DIR/stratus-wake-proxy" "$STAGE/wake-proxy/stratus-wake-proxy"
if [ "$MCP_MODE" = "1" ] || [ "$MCP_MODE" = "true" ]; then
  cp "$BIN_DIR/stratus-mcp" "$STAGE/mcp/stratus-mcp"
fi

# COPY preserves host modes; the images run as uid 1000.
chmod 0755 "$STAGE"/*/stratus-* 
chmod -R a+rX "$STAGE/control-plane/database" "$STAGE/control-plane/views" "$STAGE/control-plane/public"

echo "==> building local images"
docker build -q -t stratus/control-plane:local -f "$ROOT/deploy/images/local/control-plane.Dockerfile" "$STAGE/control-plane"
docker build -q -t stratus/operator:local -f "$ROOT/deploy/images/local/operator.Dockerfile" "$STAGE/operator"
docker build -q -t stratus/gateway:local -f "$ROOT/deploy/images/local/gateway.Dockerfile" "$STAGE/gateway"
docker build -q -t stratus/wake-proxy:local -f "$ROOT/deploy/images/local/wake-proxy.Dockerfile" "$STAGE/wake-proxy"
if [ "$MCP_MODE" = "1" ] || [ "$MCP_MODE" = "true" ]; then
  docker build -q -t stratus/mcp:local -f "$ROOT/deploy/images/local/mcp.Dockerfile" "$STAGE/mcp"
fi

echo "==> loading images into kind/$KIND_CLUSTER"
LOAD_IMAGES=(stratus/control-plane:local stratus/operator:local stratus/gateway:local stratus/wake-proxy:local)
if [ "$MCP_MODE" = "1" ] || [ "$MCP_MODE" = "true" ]; then
  LOAD_IMAGES+=(stratus/mcp:local)
fi
kind load docker-image "${LOAD_IMAGES[@]}" --name "$KIND_CLUSTER"

HELM_ARGS=(
  --set image.repository=stratus/control-plane --set image.tag=local --set image.pullPolicy=Never
  --set operator.enabled=false
  --set operator.wakeProxyImage.repository=stratus/wake-proxy --set operator.wakeProxyImage.tag=local
  --set gateway.image.repository=stratus/gateway --set gateway.image.tag=local --set gateway.image.pullPolicy=Never
  --set valkey.enabled=false --set valkey.url="$VALKEY_URL"
  --set build.cache.enabled=false
  --set ingress.enabled=false --set ingress.host="console.$DOMAIN"
  --set domain="$DOMAIN" --set secrets.dashboardPassword="$PASSWORD"
)
if [ "$MCP_MODE" = "1" ] || [ "$MCP_MODE" = "true" ]; then
  HELM_ARGS+=(--set mcp.image.repository=stratus/mcp --set mcp.image.tag=local --set mcp.image.pullPolicy=Never)
else
  HELM_ARGS+=(--set mcp.enabled=false)
fi

if [ "$REGISTRY_MODE" = "1" ] || [ "$REGISTRY_MODE" = "true" ]; then
  echo "==> loading $REGISTRY_IMAGE for the bundled registry"
  docker image inspect "$REGISTRY_IMAGE" >/dev/null 2>&1 || docker pull "$REGISTRY_IMAGE"
  kind load docker-image "$REGISTRY_IMAGE" --name "$KIND_CLUSTER"
  HELM_ARGS+=(--set registry.enabled=true --set registry.image="$REGISTRY_IMAGE")
else
  HELM_ARGS+=(--set registry.enabled=false)
fi

if [ "$BUILDKIT_MODE" = "1" ] || [ "$BUILDKIT_MODE" = "true" ]; then
  echo "==> preparing $BUILDKIT_IMAGE for the bundled buildkit"
  if ! docker exec "${KIND_CLUSTER}-control-plane" crictl inspecti "$BUILDKIT_IMAGE" >/dev/null 2>&1 \
    && ! docker exec "${KIND_CLUSTER}-control-plane" crictl inspecti "docker.io/$BUILDKIT_IMAGE" >/dev/null 2>&1; then
    docker image inspect "$BUILDKIT_IMAGE" >/dev/null 2>&1 || docker pull "$BUILDKIT_IMAGE"
    kind load docker-image "$BUILDKIT_IMAGE" --name "$KIND_CLUSTER"
  fi
  HELM_ARGS+=(--set buildkit.enabled=true --set buildkit.image="$BUILDKIT_IMAGE")
else
  HELM_ARGS+=(--set buildkit.enabled=false)
fi

if [ "$POSTGRES_MODE" = "bundled" ]; then
  echo "==> installing CloudNativePG $CNPG_VERSION for the bundled database"
  if ! kubectl get crd clusters.postgresql.cnpg.io >/dev/null 2>&1; then
    # Pull on the host and load into kind: in-node pulls from ghcr can stall.
    docker pull "ghcr.io/cloudnative-pg/cloudnative-pg:$CNPG_VERSION"
    kind load docker-image "ghcr.io/cloudnative-pg/cloudnative-pg:$CNPG_VERSION" --name "$KIND_CLUSTER"
    # The CRDs exceed the client-side apply annotation limit; use SSA.
    kubectl apply --server-side --force-conflicts -f "https://github.com/cloudnative-pg/cloudnative-pg/releases/download/v$CNPG_VERSION/cnpg-$CNPG_VERSION.yaml"
  fi
  kubectl -n cnpg-system rollout status deploy/cnpg-controller-manager --timeout=300s
  docker pull ghcr.io/cloudnative-pg/postgresql:17
  kind load docker-image ghcr.io/cloudnative-pg/postgresql:17 --name "$KIND_CLUSTER"
  HELM_ARGS+=(--set postgres.mode=bundled --set postgres.storage=1Gi)
else
  echo "==> ensuring the external database exists"
  kubectl exec deploy/stratus-postgres -- psql -U postgres -d postgres -tAc \
    "select 1 from pg_database where datname = 'stratus_two'" | grep -q 1 \
    || kubectl exec deploy/stratus-postgres -- psql -U postgres -d postgres -c "create database stratus_two"
  HELM_ARGS+=(--set postgres.mode=external --set postgres.url="$PG_URL")
fi

echo "==> installing $RELEASE in $NAMESPACE"
helm upgrade --install "$RELEASE" "$ROOT/deploy/helm/stratus" \
  --namespace "$NAMESPACE" --create-namespace \
  "${HELM_ARGS[@]}" \
  --wait --timeout 8m

if [ "$POSTGRES_MODE" = "bundled" ]; then
  kubectl -n "$NAMESPACE" wait --for=condition=Ready "cluster/$RELEASE-postgres" --timeout=300s
fi

kubectl -n "$NAMESPACE" rollout status "deploy/$RELEASE-control-plane" --timeout=180s
kubectl -n "$NAMESPACE" rollout status "deploy/$RELEASE-gateway" --timeout=180s
if [ "$REGISTRY_MODE" = "1" ] || [ "$REGISTRY_MODE" = "true" ]; then
  kubectl -n "$NAMESPACE" rollout status "deploy/$RELEASE-registry" --timeout=180s
fi
if [ "$BUILDKIT_MODE" = "1" ] || [ "$BUILDKIT_MODE" = "true" ]; then
  kubectl -n "$NAMESPACE" rollout status "deploy/$RELEASE-buildkit" --timeout=180s
fi

echo "==> health check"
kubectl -n "$NAMESPACE" port-forward "svc/$RELEASE-control-plane" "$PORT:80" >/dev/null 2>&1 &
FORWARD_PID=$!
REGISTRY_FORWARD_PID=""
BUILDKIT_FORWARD_PID=""
trap 'kill "$FORWARD_PID" ${REGISTRY_FORWARD_PID:-} ${BUILDKIT_FORWARD_PID:-} 2>/dev/null || true' EXIT
sleep 3
curl -fsS -H "Host: console.$DOMAIN" "http://127.0.0.1:$PORT/api/health"
echo
if [ "$REGISTRY_MODE" = "1" ] || [ "$REGISTRY_MODE" = "true" ]; then
  kubectl -n "$NAMESPACE" port-forward "svc/$RELEASE-registry" "$REGISTRY_PORT:5000" >/dev/null 2>&1 &
  REGISTRY_FORWARD_PID=$!
  sleep 2
  echo -n "registry catalog: "
  curl -fsS "http://127.0.0.1:$REGISTRY_PORT/v2/_catalog"
  echo
fi
if [ "$BUILDKIT_MODE" = "1" ] || [ "$BUILDKIT_MODE" = "true" ]; then
  kubectl -n "$NAMESPACE" port-forward "svc/$RELEASE-buildkit" "$BUILDKIT_PORT:1234" >/dev/null 2>&1 &
  BUILDKIT_FORWARD_PID=$!
  sleep 2
  if command -v buildctl >/dev/null 2>&1; then
    echo "==> buildkit workers"
    buildctl --addr "tcp://127.0.0.1:$BUILDKIT_PORT" debug workers
  fi
fi
echo "installed: http://127.0.0.1:$PORT (port-forward stopped)"
echo "cleanup: helm -n $NAMESPACE uninstall $RELEASE && kubectl delete namespace $NAMESPACE"
if [ "$POSTGRES_MODE" = "bundled" ]; then
  echo "         CNPG stays installed in cnpg-system; remove it with kubectl delete -f the cnpg manifest"
else
  echo "         kubectl exec deploy/stratus-postgres -- psql -U postgres -d postgres -c 'drop database stratus_two'"
fi
