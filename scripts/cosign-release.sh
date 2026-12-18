#!/usr/bin/env bash
# Sign or verify a published Stratus image or chart with cosign.
#
#   scripts/cosign-release.sh sign ghcr.io/flakolefluk/stratus/control-plane@sha256:...
#   scripts/cosign-release.sh verify ghcr.io/flakolefluk/stratus/control-plane@sha256:...
#
# Keyless signing is the CI path: GitHub Actions OIDC -> Sigstore Fulcio, with
# the signature recorded in the Rekor transparency log. Verification expects
# the image/chart to have been signed by the Images workflow on main; override
# the expected signer with STRATUS_COSIGN_IDENTITY_REGEXP or
# STRATUS_COSIGN_OIDC_ISSUER.
#
# For local registries or managed-key installs, set STRATUS_COSIGN_KEY (and
# optionally STRATUS_COSIGN_PUB / STRATUS_COSIGN_PASSWORD); signing then stays
# offline with --tlog-upload=false and verify checks the public key.

set -eu

COSIGN="${STRATUS_COSIGN:-cosign}"
if ! command -v "$COSIGN" >/dev/null 2>&1; then
    echo "error: cosign not found; install it or set STRATUS_COSIGN" >&2
    exit 1
fi

if [ "$#" -ne 2 ]; then
    echo "usage: scripts/cosign-release.sh sign|verify <registry/name@sha256:digest>" >&2
    exit 2
fi

action="$1"
reference="$2"

registry="${reference%%/*}"
insecure=()
case "$registry" in
    127.0.0.1*|localhost*) insecure=(--allow-insecure-registry) ;;
esac

identity="${STRATUS_COSIGN_IDENTITY_REGEXP:-^https://github\.com/flakolefluk/stratus/\.github/workflows/images\.yml@refs/heads/main$}"
issuer="${STRATUS_COSIGN_OIDC_ISSUER:-https://token.actions.githubusercontent.com}"
key="${STRATUS_COSIGN_KEY:-}"

if [ -n "$key" ]; then
    public="${STRATUS_COSIGN_PUB:-${key%.key}.pub}"
    if [ ! -f "$key" ]; then
        echo "error: signing key $key is missing" >&2
        exit 1
    fi
    if [ "$action" = "sign" ]; then
        COSIGN_PASSWORD="${STRATUS_COSIGN_PASSWORD:-}" \
            "$COSIGN" sign --key "$key" --yes --tlog-upload=false ${insecure[@]+"${insecure[@]}"} "$reference" >/dev/null
        echo "signed $reference (key)"
        exit 0
    fi
    if [ "$action" != "verify" ]; then
        echo "error: unknown action '$action' (expected sign or verify)" >&2
        exit 2
    fi
    if [ ! -f "$public" ]; then
        echo "error: public key $public is missing" >&2
        exit 1
    fi
    "$COSIGN" verify --key "$public" --insecure-ignore-tlog=true ${insecure[@]+"${insecure[@]}"} "$reference" >/dev/null
    echo "verified $reference (key)"
    exit 0
fi

case "$action" in
    sign)
        "$COSIGN" sign --yes ${insecure[@]+"${insecure[@]}"} "$reference" >/dev/null
        echo "signed $reference (keyless)"
        ;;
    verify)
        "$COSIGN" verify ${insecure[@]+"${insecure[@]}"} "$reference" \
            --certificate-identity-regexp "$identity" \
            --certificate-oidc-issuer "$issuer" >/dev/null
        echo "verified $reference (keyless)"
        ;;
    *)
        echo "error: unknown action '$action' (expected sign or verify)" >&2
        exit 2
        ;;
esac
