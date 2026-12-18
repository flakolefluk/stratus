#!/usr/bin/env bash
# Sign a published chart with cosign and verify the signature.
#
#   make chart-sign
#   STRATUS_CHART_REGISTRY=127.0.0.1:5050/stratus \
#   STRATUS_COSIGN_KEY=dist/keys/cosign.key \
#   STRATUS_COSIGN_PASSWORD=... make chart-sign
#   STRATUS_COSIGN_KEYLESS=1 make chart-sign   # Sigstore keyless (CI/operator OIDC)
#
# Key signing stays local and does not upload to the public transparency log by
# default. Keyless signing uses the ambient OIDC identity (GitHub Actions) and
# records the signature in Rekor; verification expects the Images workflow on
# main unless STRATUS_COSIGN_IDENTITY_REGEXP / STRATUS_COSIGN_OIDC_ISSUER are set.

set -eu

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

COSIGN="${STRATUS_COSIGN:-cosign}"
if ! command -v "$COSIGN" >/dev/null 2>&1; then
    echo "error: cosign not found; install it or set STRATUS_COSIGN" >&2
    exit 1
fi

CHART="deploy/helm/stratus"
REGISTRY="${STRATUS_CHART_REGISTRY:-ghcr.io/flakolefluk/stratus/charts}"
VERSION="$(ruby -ryaml -e 'puts YAML.load_file(ARGV[0])["version"]' "$CHART/Chart.yaml")"
KEY="${STRATUS_COSIGN_KEY:-$ROOT/dist/keys/cosign.key}"
PUBLIC="${STRATUS_COSIGN_PUB:-${KEY%.key}.pub}"
reference="$REGISTRY/stratus:$VERSION"

if [ "${STRATUS_COSIGN_KEYLESS:-0}" = "1" ]; then
    STRATUS_COSIGN="$COSIGN" bash "$ROOT/scripts/cosign-release.sh" sign "$reference"
    STRATUS_COSIGN="$COSIGN" bash "$ROOT/scripts/cosign-release.sh" verify "$reference"
    exit 0
fi

if [ ! -f "$KEY" ]; then
    echo "error: signing key $KEY is missing" >&2
    echo "generate one with: COSIGN_PASSWORD=... cosign generate-key-pair --output-key-prefix dist/keys/cosign" >&2
    exit 1
fi
if [ ! -f "$PUBLIC" ]; then
    echo "error: public key $PUBLIC is missing" >&2
    exit 1
fi

insecure=()
case "$REGISTRY" in
    127.0.0.1*|localhost*) insecure=(--allow-insecure-registry) ;;
esac

echo "signing $reference"
COSIGN_PASSWORD="${STRATUS_COSIGN_PASSWORD:-}" \
    "$COSIGN" sign --key "$KEY" --yes --tlog-upload=false "${insecure[@]}" "$reference" >/dev/null

echo "verifying $reference"
"$COSIGN" verify --key "$PUBLIC" --insecure-ignore-tlog=true "${insecure[@]}" "$reference" >/dev/null

echo "signed and verified $reference"
