#!/usr/bin/env bash
# Offline checks for the k3s installer's external registry/BuildKit flags.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

mkdir -p "$TMP/bin" "$TMP/root/deploy/install"
cp "$ROOT/deploy/install/k3s.sh" "$TMP/root/deploy/install/k3s.sh"
cat >"$TMP/bin/k3s" <<'SH'
#!/usr/bin/env sh
exit 0
SH
cat >"$TMP/bin/kubectl" <<'SH'
#!/usr/bin/env sh
printf '%s\n' "$*" >> "$KUBECTL_LOG"
exit 0
SH
cat >"$TMP/bin/helm" <<'SH'
#!/usr/bin/env sh
printf '%s\n' "$@" >"$HELM_ARGS"
exit 0
SH
chmod +x "$TMP/bin/k3s" "$TMP/bin/kubectl" "$TMP/bin/helm"
printf '%s\n' '-----BEGIN CERTIFICATE-----' >"$TMP/ca.pem"

run_install() {
    rm -f "$TMP/helm-args" "$TMP/kubectl-log"
    env PATH="$TMP/bin:$PATH" HELM_ARGS="$TMP/helm-args" KUBECTL_LOG="$TMP/kubectl-log" \
        STRATUS_DASHBOARD_PASSWORD=test-password "$@" \
        sh "$TMP/root/deploy/install/k3s.sh"
}

args_contain() {
    local needle="$1"
    grep -Fxq -- "$needle" "$TMP/helm-args"
}

args_missing() {
    local needle="$1"
    if grep -Fxq -- "$needle" "$TMP/helm-args"; then
        echo "unexpected helm argument: $needle" >&2
        exit 1
    fi
}

run_install \
    STRATUS_REGISTRY_MODE=external \
    STRATUS_REGISTRY_URL=registry.example.com:5000 \
    STRATUS_REGISTRY_API_URL=https://registry.example.com:5000 \
    STRATUS_REGISTRY_USERNAME=robot \
    STRATUS_REGISTRY_PASSWORD='s3,cret' \
    STRATUS_REGISTRY_INSECURE=true \
    STRATUS_REGISTRY_CA_FILE="$TMP/ca.pem" \
    STRATUS_BUILDKIT_MODE=external \
    STRATUS_BUILDKIT_ADDR=tcp://buildkit.example.com:1234

args_contain "--set"
args_contain "registry.enabled=false"
args_contain "registry.url=registry.example.com:5000"
args_contain "registry.apiUrl=https://registry.example.com:5000"
args_contain "registry.insecure=true"
args_contain "registry.credentials.username=robot"
args_contain "registry.credentials.password=s3\\,cret"
args_contain "registry.caCert=$TMP/ca.pem"
args_contain "buildkit.enabled=false"
args_contain "buildkit.addr=tcp://buildkit.example.com:1234"
args_missing "--wait"
args_contain "gateway.tls.enabled=true"
args_contain "gateway.tls.secretName=stratus-console-tls"
mkdir -p "$TMP/k3s"
run_install STRATUS_K3S_CONFIG_DIR="$TMP/k3s"
grep -Fq 'stratus-registry.stratus-system.svc.cluster.local:5000' "$TMP/k3s/registries.yaml"
grep -Fq 'http://stratus-registry.stratus-system.svc.cluster.local:5000' "$TMP/k3s/registries.yaml"
grep -Fxq -- "apply --server-side --force-conflicts -f https://github.com/cloudnative-pg/cloudnative-pg/releases/download/v1.25.1/cnpg-1.25.1.yaml" "$TMP/kubectl-log"
grep -Fxq -- "apply -f https://github.com/cert-manager/cert-manager/releases/download/v1.17.1/cert-manager.yaml" "$TMP/kubectl-log"

if run_install STRATUS_REGISTRY_MODE=external >/dev/null 2>&1; then
    echo "external registry mode without URL should fail" >&2
    exit 1
fi
if run_install STRATUS_REGISTRY_MODE=external STRATUS_REGISTRY_URL=registry.example.com:5000 STRATUS_REGISTRY_USERNAME=robot >/dev/null 2>&1; then
    echo "registry username without password should fail" >&2
    exit 1
fi
if run_install STRATUS_BUILDKIT_MODE=external >/dev/null 2>&1; then
    echo "external BuildKit mode without address should fail" >&2
    exit 1
fi

run_install
args_missing "registry.enabled=false"
args_missing "buildkit.enabled=false"
args_contain "mcp.image.tag=0.1.0"

run_install STRATUS_MCP_IMAGE_DIGEST=sha256:$(printf '5%.0s' {1..64})
args_contain "mcp.image.repository=ghcr.io/flakolefluk/stratus/mcp"
args_contain "mcp.image.digest=sha256:$(printf '5%.0s' {1..64})"

echo "k3s installer checks passed"
