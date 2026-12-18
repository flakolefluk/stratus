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

echo "Installing CloudNativePG (Postgres operator)..."
kubectl apply -f https://github.com/cloudnative-pg/cloudnative-pg/releases/download/v1.25.1/cnpg-1.25.1.yaml

echo "Installing cert-manager..."
kubectl apply -f https://github.com/cert-manager/cert-manager/releases/download/v1.16.1/cert-manager.yaml

echo "Waiting for operators..."
kubectl -n cnpg-system rollout status deployment/cnpg-controller-manager --timeout=180s
kubectl -n cert-manager rollout status deployment/cert-manager-webhook --timeout=180s

if [ -x "$ROOT/scripts/preflight.sh" ]; then
    echo "Running preflight..."
    bash "$ROOT/scripts/preflight.sh" || true
fi

helm_args="--set domain=$DOMAIN --set ingress.host=console.$DOMAIN --set secrets.dashboardPassword=$STRATUS_DASHBOARD_PASSWORD --set image.tag=${STRATUS_IMAGE_TAG:-0.1.0} --set operator.image.tag=${STRATUS_IMAGE_TAG:-0.1.0} --set gateway.image.tag=${STRATUS_IMAGE_TAG:-0.1.0} --set operator.wakeProxyImage.tag=${STRATUS_IMAGE_TAG:-0.1.0}"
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

echo "Installing Stratus..."
# shellcheck disable=SC2086
helm upgrade --install "$RELEASE" "$CHART" \
    --namespace "$NAMESPACE" \
    --create-namespace \
    $helm_args

echo
echo "Stratus installed."
echo "Console: https://console.$DOMAIN"
echo "Point DNS at the node's public IP, or set ingress.host to a domain you control."
echo "Next: create an organization, connect a repo, and deploy Siren."
