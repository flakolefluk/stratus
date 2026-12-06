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

echo "Installing Stratus..."
helm upgrade --install "$RELEASE" "$CHART" \
    --namespace "$NAMESPACE" \
    --create-namespace \
    --set "domain=$DOMAIN" \
    --set "ingress.host=console.$DOMAIN"

echo
echo "Stratus installed."
echo "Console: https://console.$DOMAIN"
echo "Point DNS at the node's public IP, or set ingress.host to a domain you control."
echo "Next: create an organization, connect a repo, and deploy Siren."
