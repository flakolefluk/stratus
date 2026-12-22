#!/usr/bin/env bash
# Verify published release artifacts and assemble the release manifest bundle.
#
# Reads the downloaded release workflow artifacts:
#   $STRATUS_RELEASE_ARTIFACTS/release-build-<name>/build-<name>.json
#   $STRATUS_RELEASE_ARTIFACTS/release-chart/chart-digest.txt
#   $STRATUS_RELEASE_ARTIFACTS/release-chart/stratus-<version>.tgz
#   $STRATUS_RELEASE_ARTIFACTS/release-chart/stratus-docs-<version>.tar.gz
# verifies the keyless signatures and SBOM attestations of the five release
# images, the chart, and the pinned base images, then writes the manifest,
# checksums, SBOM/secret scan, and release bundle to $STRATUS_RELEASE_OUTPUT.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REGISTRY="${STRATUS_GHCR_REGISTRY:-ghcr.io/flakolefluk/stratus}"
ARTIFACTS_DIR="${STRATUS_RELEASE_ARTIFACTS:-dist/artifacts}"
OUTPUT_DIR="${STRATUS_RELEASE_OUTPUT:-dist/release}"
VERSION="${RELEASE_VERSION:?RELEASE_VERSION is required}"
TAG="${RELEASE_TAG:?RELEASE_TAG is required}"
COMMIT="${RELEASE_COMMIT:-${GITHUB_SHA:-}}"
IDENTITY="${RELEASE_IDENTITY:-^https://github\\.com/flakolefluk/stratus/\\.github/workflows/release\\.yml@refs/tags/${TAG}$}"
MAIN_IDENTITY="${MAIN_IDENTITY:-^https://github\\.com/flakolefluk/stratus/\\.github/workflows/images\\.yml@refs/heads/main$}"

fail() {
  echo "error: $*" >&2
  exit 1
}

[ -n "$COMMIT" ] || fail "RELEASE_COMMIT (or GITHUB_SHA) is required"
for tool in docker python3; do
  command -v "$tool" >/dev/null 2>&1 || fail "missing $tool"
done

verify_reference() {
  local identity="$1" reference="$2"
  STRATUS_COSIGN_IDENTITY_REGEXP="$identity" bash "$ROOT/scripts/cosign-release.sh" verify "$reference"
  STRATUS_COSIGN_IDENTITY_REGEXP="$identity" bash "$ROOT/scripts/cosign-release.sh" verify-sbom "$reference"
}

image_args=()
for name in control-plane operator gateway wake-proxy mcp; do
  metadata="$ARTIFACTS_DIR/release-build-${name}/build-${name}.json"
  [ -f "$metadata" ] || fail "missing build metadata for $name: $metadata"
  digest="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["containerimage.digest"])' "$metadata")"
  reference="${REGISTRY}/${name}@${digest}"
  verify_reference "$IDENTITY" "$reference"
  image_args+=(--image "${name}=${reference}")
done

chart_digest_file="$ARTIFACTS_DIR/release-chart/chart-digest.txt"
[ -f "$chart_digest_file" ] || fail "missing chart digest: $chart_digest_file"
chart_digest="$(tr -d '[:space:]' < "$chart_digest_file")"
chart_reference="${REGISTRY}/charts/stratus@${chart_digest}"
verify_reference "$IDENTITY" "$chart_reference"

base_args=()
for entry in \
  "rust=${REGISTRY}/rust:1.100-trixie" \
  "php-8.5-fpm=${REGISTRY}/php:8.5-fpm-trixie" \
  "php-8.5-octane=${REGISTRY}/php:8.5-octane-trixie" \
  "php-8.6-fpm=${REGISTRY}/php:8.6-fpm-trixie" \
  "php-8.6-octane=${REGISTRY}/php:8.6-octane-trixie" \
  "go=${REGISTRY}/go:1.27-trixie"; do
  name="${entry%%=*}"
  source="${entry#*=}"
  digest="$(docker buildx imagetools inspect --format '{{.Manifest.Digest}}' "$source" 2>/dev/null | tr -d '\r\n')"
  [[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "could not resolve base image $source"
  reference="${source}@${digest}"
  verify_reference "$MAIN_IDENTITY" "$reference"
  base_args+=(--base-image "${name}=${reference}")
done

python3 "$ROOT/scripts/release-artifacts.py" \
  --version "$VERSION" \
  --output "$OUTPUT_DIR" \
  --artifact "$ARTIFACTS_DIR/release-chart/stratus-${VERSION}.tgz" \
  --artifact "$ARTIFACTS_DIR/release-chart/stratus-docs-${VERSION}.tar.gz" \
  --tag "$TAG" \
  --commit "$COMMIT" \
  --chart "$chart_reference" \
  "${image_args[@]}" \
  "${base_args[@]}" \
  --bundle-name "stratus-${VERSION}-release.tar.gz"

cat "$OUTPUT_DIR/release-manifest.json"
