#!/usr/bin/env bash
# Package the Helm chart and push it to an OCI registry, then read it back.
#
#   make chart-publish
#   STRATUS_CHART_REGISTRY=127.0.0.1:5050/stratus make chart-publish
#   STRATUS_CHART_PLAIN_HTTP=1 ...        # force plain HTTP (local registries)
#   STRATUS_CHART_VERSION=0.1.0-dev.g...  # override the packaged chart version
#   STRATUS_CHART_OUTPUT=/path/to/out     # override the dist/ output directory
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
VERSION="${STRATUS_CHART_VERSION:-$(ruby -ryaml -e 'puts YAML.load_file(ARGV[0])["version"]' "$CHART/Chart.yaml")}"

plain_http=()
case "${STRATUS_CHART_PLAIN_HTTP:-auto}" in
    1|true|yes) plain_http=(--plain-http) ;;
    auto) case "$REGISTRY" in 127.0.0.1*|localhost*) plain_http=(--plain-http) ;; esac ;;
esac

artifacts="${STRATUS_CHART_OUTPUT:-$ROOT/dist}"
case "$artifacts" in
    /*) ;;
    *) artifacts="$ROOT/$artifacts" ;;
esac
[ "$artifacts" != "/" ] || { echo "error: refusing to use / as the chart output directory" >&2; exit 1; }
rm -rf "$artifacts"
mkdir -p "$artifacts"

echo "packaging $CHART $VERSION"
helm package "$CHART" --version "$VERSION" -d "$artifacts" >/dev/null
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
push_output="$(helm push "$package" "oci://$REGISTRY" "${plain_http[@]}" 2>&1)"
printf '%s\n' "$push_output"
digest="$(printf '%s\n' "$push_output" | sed -n 's/^Digest: \(sha256:[0-9a-f]\{64\}\)$/\1/p' | tail -1)"
if [ -z "$digest" ]; then
    echo "error: helm push did not report a sha256 digest" >&2
    exit 1
fi
printf '%s\n' "$digest" > "$artifacts/chart-digest.txt"
echo "chart digest: $digest"

echo "verifying oci://$REGISTRY/stratus:$VERSION"
helm show chart "oci://$REGISTRY/stratus" --version "$VERSION" "${plain_http[@]}" >/dev/null

echo "release artifacts in $artifacts:"
ls -1 "$artifacts" | sed 's/^/  /'
echo "published and read back oci://$REGISTRY/stratus:$VERSION"
