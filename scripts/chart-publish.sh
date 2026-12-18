#!/usr/bin/env bash
# Package the Helm chart and push it to an OCI registry, then read it back.
#
#   make chart-publish
#   STRATUS_CHART_REGISTRY=127.0.0.1:5050/stratus make chart-publish
#   STRATUS_CHART_PLAIN_HTTP=1 ...        # force plain HTTP (local registries)
#
# The chart package ships with a CycloneDX SBOM, a secret-scan report,
# release-manifest.json, SHA256SUMS, and a release tarball in dist/.
# The default registry is the project's public GHCR path; pushing requires an
# authenticated Helm session (`helm registry login ghcr.io`) with packages:write.

set -eu

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

CHART="deploy/helm/stratus"
REGISTRY="${STRATUS_CHART_REGISTRY:-ghcr.io/flakolefluk/stratus/charts}"
VERSION="$(ruby -ryaml -e 'puts YAML.load_file(ARGV[0])["version"]' "$CHART/Chart.yaml")"

plain_http=()
case "${STRATUS_CHART_PLAIN_HTTP:-auto}" in
    1|true|yes) plain_http=(--plain-http) ;;
    auto) case "$REGISTRY" in 127.0.0.1*|localhost*) plain_http=(--plain-http) ;; esac ;;
esac

artifacts="$ROOT/dist"
rm -rf "$artifacts"
mkdir -p "$artifacts"

echo "packaging $CHART $VERSION"
helm package "$CHART" -d "$artifacts" >/dev/null
package="$artifacts/stratus-$VERSION.tgz"

echo "building the versioned docs site and changelog"
python3 scripts/docs-site.py \
    --version "$VERSION" \
    --output "$artifacts/docs" \
    --archive "$artifacts/stratus-docs-$VERSION.tar.gz"

echo "attaching docs site, SBOM, secret scan, manifest, and checksums"
python3 scripts/release-artifacts.py \
    --version "$VERSION" \
    --output "$artifacts" \
    --artifact "$package" \
    --artifact "$artifacts/stratus-docs-$VERSION.tar.gz"

echo "pushing $package to oci://$REGISTRY"
helm push "$package" "oci://$REGISTRY" "${plain_http[@]}" >/dev/null

echo "verifying oci://$REGISTRY/stratus:$VERSION"
helm show chart "oci://$REGISTRY/stratus" --version "$VERSION" "${plain_http[@]}" >/dev/null

echo "release artifacts in $artifacts:"
ls -1 "$artifacts" | sed 's/^/  /'
echo "published and read back oci://$REGISTRY/stratus:$VERSION"
