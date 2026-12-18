#!/usr/bin/env bash
# Sign, attest, or verify a published Stratus image or chart with cosign.
#
#   scripts/cosign-release.sh sign <registry/name@sha256:digest>
#   scripts/cosign-release.sh verify <registry/name@sha256:digest>
#   scripts/cosign-release.sh attest-sbom <registry/name@sha256:digest> <sbom.cdx.json>
#   scripts/cosign-release.sh verify-sbom <registry/name@sha256:digest>
#
# Keyless signing is the CI path: GitHub Actions OIDC -> Sigstore Fulcio, with
# the signature or attestation recorded in the Rekor transparency log.
# Verification expects the image/chart to have been signed by the Images
# workflow on main; override the expected signer with
# STRATUS_COSIGN_IDENTITY_REGEXP or STRATUS_COSIGN_OIDC_ISSUER.
#
# For local registries or managed-key installs, set STRATUS_COSIGN_KEY (and
# optionally STRATUS_COSIGN_PUB / STRATUS_COSIGN_PASSWORD); signing and
# attesting then stay offline with --tlog-upload=false and verification checks
# the public key.

set -eu

COSIGN="${STRATUS_COSIGN:-cosign}"
if ! command -v "$COSIGN" >/dev/null 2>&1; then
    echo "error: cosign not found; install it or set STRATUS_COSIGN" >&2
    exit 1
fi

usage() {
    echo "usage: scripts/cosign-release.sh sign|verify|verify-sbom <registry/name@sha256:digest>" >&2
    echo "       scripts/cosign-release.sh attest-sbom <registry/name@sha256:digest> <sbom.cdx.json>" >&2
}

action="${1:-}"
case "$action" in
    sign|verify|verify-sbom)
        [ "$#" -eq 2 ] || { usage; exit 2; }
        ;;
    attest-sbom)
        [ "$#" -eq 3 ] || { usage; exit 2; }
        ;;
    *)
        echo "error: unknown action '$action' (expected sign, verify, attest-sbom, or verify-sbom)" >&2
        exit 2
        ;;
esac

reference="$2"
predicate="${3:-}"

registry="${reference%%/*}"
insecure=()
case "$registry" in
    127.0.0.1*|localhost*) insecure=(--allow-insecure-registry) ;;
esac

identity="${STRATUS_COSIGN_IDENTITY_REGEXP:-^https://github\.com/flakolefluk/stratus/\.github/workflows/images\.yml@refs/heads/main$}"
issuer="${STRATUS_COSIGN_OIDC_ISSUER:-https://token.actions.githubusercontent.com}"
key="${STRATUS_COSIGN_KEY:-}"

verify_cyclonedx() {
    printf '%s\n' "$1" | python3 -c '
import base64, json, sys
found = False
for line in sys.stdin:
    line = line.strip()
    if not line.startswith("{"):
        continue
    doc = json.loads(line)
    try:
        statement = json.loads(base64.b64decode(doc["payload"]))
    except (KeyError, ValueError):
        continue
    predicate = statement.get("predicate") or {}
    if statement.get("predicateType") == "https://cyclonedx.org/bom" and predicate.get("bomFormat") == "CycloneDX":
        found = True
if not found:
    sys.exit("error: no CycloneDX SBOM attestation in cosign output")
'
}

if [ -n "$key" ]; then
    public="${STRATUS_COSIGN_PUB:-${key%.key}.pub}"
    if [ ! -f "$key" ]; then
        echo "error: signing key $key is missing" >&2
        exit 1
    fi
    if [ "$action" = "verify" ] || [ "$action" = "verify-sbom" ]; then
        if [ ! -f "$public" ]; then
            echo "error: public key $public is missing" >&2
            exit 1
        fi
    fi
    case "$action" in
        sign)
            COSIGN_PASSWORD="${STRATUS_COSIGN_PASSWORD:-}" \
                "$COSIGN" sign --key "$key" --yes --tlog-upload=false ${insecure[@]+"${insecure[@]}"} "$reference" >/dev/null
            echo "signed $reference (key)"
            ;;
        attest-sbom)
            COSIGN_PASSWORD="${STRATUS_COSIGN_PASSWORD:-}" \
                "$COSIGN" attest --key "$key" --yes --tlog-upload=false ${insecure[@]+"${insecure[@]}"} --type cyclonedx --predicate "$predicate" "$reference" >/dev/null
            echo "attested SBOM for $reference (key)"
            ;;
        verify)
            "$COSIGN" verify --key "$public" --insecure-ignore-tlog=true ${insecure[@]+"${insecure[@]}"} "$reference" >/dev/null
            echo "verified $reference (key)"
            ;;
        verify-sbom)
            output="$("$COSIGN" verify-attestation --key "$public" --insecure-ignore-tlog=true ${insecure[@]+"${insecure[@]}"} --type cyclonedx "$reference")"
            verify_cyclonedx "$output"
            echo "verified SBOM attestation for $reference (key)"
            ;;
    esac
    exit 0
fi

case "$action" in
    sign)
        "$COSIGN" sign --yes ${insecure[@]+"${insecure[@]}"} "$reference" >/dev/null
        echo "signed $reference (keyless)"
        ;;
    attest-sbom)
        "$COSIGN" attest --yes ${insecure[@]+"${insecure[@]}"} --type cyclonedx --predicate "$predicate" "$reference" >/dev/null
        echo "attested SBOM for $reference (keyless)"
        ;;
    verify)
        "$COSIGN" verify ${insecure[@]+"${insecure[@]}"} "$reference" \
            --certificate-identity-regexp "$identity" \
            --certificate-oidc-issuer "$issuer" >/dev/null
        echo "verified $reference (keyless)"
        ;;
    verify-sbom)
        output="$("$COSIGN" verify-attestation ${insecure[@]+"${insecure[@]}"} --type cyclonedx \
            --certificate-identity-regexp "$identity" \
            --certificate-oidc-issuer "$issuer" "$reference")"
        verify_cyclonedx "$output"
        echo "verified SBOM attestation for $reference (keyless)"
        ;;
esac
