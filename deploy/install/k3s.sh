#!/usr/bin/env sh
set -eu

# Stratus one-command install on a single VPS (k3s).
#
# Usage:
#   curl -sfL https://get.k3s.io | sh -
#   STRATUS_DOMAIN=apps.example.com ./deploy/install/k3s.sh
#
# Requirements: a fresh Linux host, 2 vCPU / 4 GB RAM, ports 80/443 free.

DOMAIN="${STRATUS_DOMAIN:-apps.example.com}"
NAMESPACE="${STRATUS_NAMESPACE:-stratus-system}"
RELEASE="${STRATUS_RELEASE:-stratus}"
CHART="${STRATUS_CHART:-deploy/helm/stratus}"
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)"

case "${1:-}" in
    --check|--preflight)
        if [ -x "$ROOT/scripts/preflight.sh" ]; then
            exec bash "$ROOT/scripts/preflight.sh"
        fi
        echo "scripts/preflight.sh not found; run make preflight from the repository" >&2
        exit 1
        ;;
esac

if [ -z "${STRATUS_DASHBOARD_PASSWORD:-}" ]; then
    echo "STRATUS_DASHBOARD_PASSWORD is required (an empty value would disable the console login)." >&2
    exit 1
fi

if ! command -v k3s >/dev/null 2>&1; then
    echo "k3s not found. Install it first:"
    echo "  curl -sfL https://get.k3s.io | sh -"
    exit 1
fi

if ! command -v helm >/dev/null 2>&1; then
    echo "helm not found. Install it from https://helm.sh/docs/intro/install/"
    exit 1
fi

echo "Waiting for k3s to be ready..."
kubectl wait --for=condition=Ready node --all --timeout=120s

# Bundled Zot is exposed on a NodePort so containerd on the node can reach it
# by IP: k3s containerd cannot resolve cluster-DNS names for mirror endpoints.
# External registry mode leaves node configuration untouched.
if [ "${STRATUS_REGISTRY_MODE:-bundled}" = "bundled" ] && { [ "$(id -u)" = "0" ] || [ -n "${STRATUS_K3S_CONFIG_DIR:-}" ]; }; then
    k3s_config_dir="${STRATUS_K3S_CONFIG_DIR:-/etc/rancher/k3s}"
    registry_host="${RELEASE}-registry.${NAMESPACE}.svc.cluster.local:5000"
    registry_node_port="${STRATUS_REGISTRY_NODE_PORT:-30500}"
    node_ip="${STRATUS_NODE_IP:-$(hostname -I 2>/dev/null | awk '{print $1}')}"
    [ -n "$node_ip" ] || node_ip="127.0.0.1"
    registry_endpoint="http://${node_ip}:${registry_node_port}"
    registries="$k3s_config_dir/registries.yaml"
    if [ -d "$k3s_config_dir" ] && [ ! -f "$registries" ]; then
        cat > "$registries" <<YAML
mirrors:
  "${registry_host}":
    endpoint:
      - "${registry_endpoint}"
YAML
        echo "Configured containerd HTTP mirror for bundled registry ${registry_host} via ${registry_endpoint}..."
        if [ -z "${STRATUS_K3S_CONFIG_DIR:-}" ] && command -v systemctl >/dev/null 2>&1; then
            systemctl restart k3s || true
            kubectl wait --for=condition=Ready node --all --timeout=180s || true
        fi
    elif [ -f "$registries" ] && ! grep -q "$registry_host" "$registries"; then
        echo "warning: $registries exists without an HTTP mirror for $registry_host; tenant image pulls from bundled Zot may fail" >&2
    fi
fi

echo "Installing CloudNativePG (Postgres operator)..."
kubectl apply --server-side --force-conflicts -f https://github.com/cloudnative-pg/cloudnative-pg/releases/download/v1.25.1/cnpg-1.25.1.yaml

echo "Installing cert-manager..."
kubectl apply -f https://github.com/cert-manager/cert-manager/releases/download/v1.17.1/cert-manager.yaml

echo "Waiting for operators..."
kubectl -n cnpg-system rollout status deployment/cnpg-controller-manager --timeout=180s
kubectl -n cert-manager rollout status deployment/cert-manager-webhook --timeout=180s

if [ -x "$ROOT/scripts/preflight.sh" ]; then
    echo "Running preflight..."
    bash "$ROOT/scripts/preflight.sh" || true
fi

gateway_tls_secret="${STRATUS_GATEWAY_TLS_SECRET:-${RELEASE}-console-tls}"
helm_args="--set domain=$DOMAIN --set ingress.host=console.$DOMAIN --set secrets.dashboardPassword=$STRATUS_DASHBOARD_PASSWORD --set gateway.tls.enabled=true --set gateway.tls.secretName=$gateway_tls_secret --set image.tag=${STRATUS_IMAGE_TAG:-0.2.0} --set operator.image.tag=${STRATUS_IMAGE_TAG:-0.2.0} --set gateway.image.tag=${STRATUS_IMAGE_TAG:-0.2.0} --set operator.wakeProxyImage.tag=${STRATUS_IMAGE_TAG:-0.2.0} --set mcp.image.tag=${STRATUS_IMAGE_TAG:-0.2.0}"
if [ -n "${STRATUS_IMAGE_DIGEST:-}" ]; then
    helm_args="$helm_args --set image.repository=${STRATUS_IMAGE_REPOSITORY:-ghcr.io/flakolefluk/stratus/control-plane} --set image.digest=$STRATUS_IMAGE_DIGEST"
elif [ -n "${STRATUS_IMAGE_REPOSITORY:-}" ]; then
    helm_args="$helm_args --set image.repository=$STRATUS_IMAGE_REPOSITORY"
fi
if [ -n "${STRATUS_OPERATOR_IMAGE_DIGEST:-}" ]; then
    helm_args="$helm_args --set operator.image.repository=${STRATUS_OPERATOR_IMAGE_REPOSITORY:-ghcr.io/flakolefluk/stratus/operator} --set operator.image.digest=$STRATUS_OPERATOR_IMAGE_DIGEST"
elif [ -n "${STRATUS_OPERATOR_IMAGE_REPOSITORY:-}" ]; then
    helm_args="$helm_args --set operator.image.repository=$STRATUS_OPERATOR_IMAGE_REPOSITORY"
fi
if [ -n "${STRATUS_GATEWAY_IMAGE_DIGEST:-}" ]; then
    helm_args="$helm_args --set gateway.image.repository=${STRATUS_GATEWAY_IMAGE_REPOSITORY:-ghcr.io/flakolefluk/stratus/gateway} --set gateway.image.digest=$STRATUS_GATEWAY_IMAGE_DIGEST"
elif [ -n "${STRATUS_GATEWAY_IMAGE_REPOSITORY:-}" ]; then
    helm_args="$helm_args --set gateway.image.repository=$STRATUS_GATEWAY_IMAGE_REPOSITORY"
fi
if [ -n "${STRATUS_WAKE_PROXY_IMAGE_DIGEST:-}" ]; then
    helm_args="$helm_args --set operator.wakeProxyImage.repository=${STRATUS_WAKE_PROXY_IMAGE_REPOSITORY:-ghcr.io/flakolefluk/stratus/wake-proxy} --set operator.wakeProxyImage.digest=$STRATUS_WAKE_PROXY_IMAGE_DIGEST"
elif [ -n "${STRATUS_WAKE_PROXY_IMAGE_REPOSITORY:-}" ]; then
    helm_args="$helm_args --set operator.wakeProxyImage.repository=$STRATUS_WAKE_PROXY_IMAGE_REPOSITORY"
fi
if [ -n "${STRATUS_MCP_IMAGE_DIGEST:-}" ]; then
    helm_args="$helm_args --set mcp.image.repository=${STRATUS_MCP_IMAGE_REPOSITORY:-ghcr.io/flakolefluk/stratus/mcp} --set mcp.image.digest=$STRATUS_MCP_IMAGE_DIGEST"
elif [ -n "${STRATUS_MCP_IMAGE_REPOSITORY:-}" ]; then
    helm_args="$helm_args --set mcp.image.repository=$STRATUS_MCP_IMAGE_REPOSITORY"
fi

helm_escape() {
    printf '%s' "$1" | sed 's/\\/\\\\/g; s/,/\\,/g'
}

if [ "${STRATUS_REGISTRY_MODE:-bundled}" = "external" ]; then
    if [ -z "${STRATUS_REGISTRY_URL:-}" ]; then
        echo "STRATUS_REGISTRY_MODE=external requires STRATUS_REGISTRY_URL" >&2
        exit 1
    fi
    helm_args="$helm_args --set registry.enabled=false --set registry.url=$(helm_escape "$STRATUS_REGISTRY_URL")"
    if [ -n "${STRATUS_REGISTRY_API_URL:-}" ]; then
        helm_args="$helm_args --set registry.apiUrl=$(helm_escape "$STRATUS_REGISTRY_API_URL")"
    fi
    if [ -n "${STRATUS_REGISTRY_USERNAME:-}" ]; then
        if [ -z "${STRATUS_REGISTRY_PASSWORD:-}" ]; then
            echo "STRATUS_REGISTRY_USERNAME requires STRATUS_REGISTRY_PASSWORD" >&2
            exit 1
        fi
        helm_args="$helm_args --set-string registry.credentials.username=$(helm_escape "$STRATUS_REGISTRY_USERNAME") --set-string registry.credentials.password=$(helm_escape "$STRATUS_REGISTRY_PASSWORD")"
    fi
    if [ "${STRATUS_REGISTRY_INSECURE:-false}" = "true" ]; then
        helm_args="$helm_args --set registry.insecure=true"
    fi
    if [ -n "${STRATUS_REGISTRY_CA_FILE:-}" ]; then
        if [ ! -r "$STRATUS_REGISTRY_CA_FILE" ]; then
            echo "STRATUS_REGISTRY_CA_FILE is not readable: $STRATUS_REGISTRY_CA_FILE" >&2
            exit 1
        fi
        helm_args="$helm_args --set-file registry.caCert=$STRATUS_REGISTRY_CA_FILE"
    fi
elif [ "${STRATUS_REGISTRY_MODE:-bundled}" != "bundled" ]; then
    echo "STRATUS_REGISTRY_MODE must be bundled or external" >&2
    exit 1
fi

if [ "${STRATUS_BUILDKIT_MODE:-bundled}" = "external" ] && [ -z "${STRATUS_BUILDKIT_ADDR:-}" ]; then
    echo "STRATUS_BUILDKIT_MODE=external requires STRATUS_BUILDKIT_ADDR" >&2
    exit 1
fi
if [ -n "${STRATUS_BUILDKIT_ADDR:-}" ]; then
    helm_args="$helm_args --set buildkit.enabled=false --set buildkit.addr=$(helm_escape "$STRATUS_BUILDKIT_ADDR")"
fi

echo "Installing Stratus..."
# shellcheck disable=SC2086
helm upgrade --install "$RELEASE" "$CHART" \
    --namespace "$NAMESPACE" \
    --create-namespace \
    $helm_args

echo "Waiting for Stratus workloads..."
for deployment in $(kubectl -n "$NAMESPACE" get deployments -o name); do
    kubectl -n "$NAMESPACE" rollout status "$deployment" --timeout=300s
done

echo
echo "Stratus installed."
echo "Console: https://console.$DOMAIN"
echo "Remote MCP: https://console.$DOMAIN/mcp"
echo "Point DNS at the node's public IP, or set ingress.host to a domain you control."
echo "Next: create an organization, connect a repo, and deploy Siren."
