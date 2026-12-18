#!/usr/bin/env bash
# Rehearse a tagged release locally against a throwaway registry repository.
#
#   make release-dry-run
#   STRATUS_RELEASE_DRY_RUN_REGISTRY=127.0.0.1:5050 ./scripts/release-dry-run.sh
#
# Runs the release validation, packages and publishes the chart at an
# explicit X.Y.Z version with scripts/chart-publish.sh, pushes minimal stub
# manifests for the four runtime images and five base images, signs and
# attests every artifact with a throwaway local cosign key, then runs
# scripts/assemble-release.sh against the real registry. It validates the
# resulting release-manifest.json, SHA256SUMS, and release bundle, and cleans
# the throwaway registry repository afterwards. No git tag or GitHub release
# is created.
#
# Requires helm, docker buildx, python3, and cosign (set STRATUS_COSIGN).
# Set STRATUS_ZOT_STORAGE to the local Zot storage directory to remove the
# empty repository directories after the registry API deletes the manifests.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REGISTRY_ADDR="${STRATUS_RELEASE_DRY_RUN_REGISTRY:-127.0.0.1:5050}"
REGISTRY_ADDR="${REGISTRY_ADDR#http://}"
REGISTRY_ADDR="${REGISTRY_ADDR#https://}"
REGISTRY_URL="${STRATUS_RELEASE_DRY_RUN_REGISTRY_URL:-http://$REGISTRY_ADDR}"
PREFIX="${STRATUS_RELEASE_DRY_RUN_PREFIX:-release-dry-run}"
COSIGN="${STRATUS_COSIGN:-cosign}"

fail() {
    echo "error: $*" >&2
    exit 1
}

step() {
    echo "==> $*"
}

[[ "$PREFIX" =~ ^[A-Za-z0-9][A-Za-z0-9._/-]*$ ]] || fail "invalid throwaway repository prefix: $PREFIX"
case "$PREFIX" in
    *..*|*/) fail "invalid throwaway repository prefix: $PREFIX" ;;
esac
[ -n "$REGISTRY_ADDR" ] || fail "missing local registry address"

for tool in helm docker python3 git; do
    command -v "$tool" >/dev/null 2>&1 || fail "missing $tool"
done
command -v "$COSIGN" >/dev/null 2>&1 || fail "cosign not found; install it or set STRATUS_COSIGN"

CHART_VERSION="$(python3 -c 'import re,sys; print(re.search(r"^version:\s*(\S+)", open(sys.argv[1]).read(), re.M).group(1))' "$ROOT/deploy/helm/stratus/Chart.yaml")"
TAG="${STRATUS_RELEASE_DRY_RUN_TAG:-v$CHART_VERSION}"
COMMIT="${STRATUS_RELEASE_DRY_RUN_COMMIT:-$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || true)}"
[[ "$COMMIT" =~ ^[0-9a-f]{40}$ ]] || fail "release commit must be a 40-character lowercase hex SHA (set STRATUS_RELEASE_DRY_RUN_COMMIT)"
REGISTRY="$REGISTRY_ADDR/$PREFIX"
KEY_PASSWORD="${STRATUS_RELEASE_DRY_RUN_COSIGN_PASSWORD:-stratus-release-dry-run}"

TMP="$(mktemp -d "${TMPDIR:-/tmp}/stratus-release-dry-run.XXXXXX")"
PUSHED=0
REGISTRY_CLEANED=0

cleanup_registry() {
    if [ "$REGISTRY_CLEANED" = "1" ]; then
        return 0
    fi
    if [ "$PUSHED" != "1" ]; then
        REGISTRY_CLEANED=1
        return 0
    fi
    python3 "$ROOT/scripts/stub-oci-image.py" cleanup \
        --registry "$REGISTRY_URL" --prefix "$PREFIX" >/dev/null
    if [ -n "${STRATUS_ZOT_STORAGE:-}" ]; then
        rm -rf "${STRATUS_ZOT_STORAGE%/}/$PREFIX"
    fi
    REGISTRY_CLEANED=1
}

cleanup() {
    local status=$?
    set +e
    cleanup_registry >/dev/null 2>&1
    rm -rf "$TMP"
    if [ "$status" -ne 0 ]; then
        echo "release dry run failed (exit $status); throwaway resources cleaned up" >&2
    fi
}
trap cleanup EXIT

sign_and_attest() {
    local reference="$1" predicate="$2"
    STRATUS_COSIGN="$COSIGN" \
    STRATUS_COSIGN_KEY="$KEY" \
    STRATUS_COSIGN_PUB="$PUB" \
    STRATUS_COSIGN_PASSWORD="$KEY_PASSWORD" \
        bash "$ROOT/scripts/cosign-release.sh" sign "$reference" >/dev/null
    STRATUS_COSIGN="$COSIGN" \
    STRATUS_COSIGN_KEY="$KEY" \
    STRATUS_COSIGN_PUB="$PUB" \
    STRATUS_COSIGN_PASSWORD="$KEY_PASSWORD" \
        bash "$ROOT/scripts/cosign-release.sh" attest-sbom "$reference" "$predicate" >/dev/null
}

step "validate release tag $TAG against Chart.yaml"
VERSION="$(python3 "$ROOT/scripts/verify-release-tag.py" --tag "$TAG" --chart "$ROOT/deploy/helm/stratus/Chart.yaml")"
echo "    version $VERSION, commit $COMMIT"

step "generate throwaway local cosign key"
mkdir -p "$TMP/keys"
KEY="$TMP/keys/cosign.key"
PUB="$TMP/keys/cosign.pub"
COSIGN_PASSWORD="$KEY_PASSWORD" "$COSIGN" generate-key-pair --output-key-prefix "$TMP/keys/cosign" >/dev/null
[ -f "$KEY" ] && [ -f "$PUB" ] || fail "cosign did not write a key pair"
echo "    local key pair ready"

step "package and publish chart $VERSION to oci://$REGISTRY/charts"
PUSHED=1
CHART_OUT="$TMP/chart"
ARTIFACTS="$TMP/artifacts"
mkdir -p "$ARTIFACTS/release-chart"
STRATUS_CHART_REGISTRY="$REGISTRY/charts" \
STRATUS_CHART_VERSION="$VERSION" \
STRATUS_CHART_PLAIN_HTTP=1 \
STRATUS_CHART_OUTPUT="$CHART_OUT" \
    bash "$ROOT/scripts/chart-publish.sh"

CHART_DIGEST="$(tr -d '[:space:]' < "$CHART_OUT/chart-digest.txt")"
[[ "$CHART_DIGEST" =~ ^sha256:[0-9a-f]{64}$ ]] || fail "invalid chart digest: $CHART_DIGEST"
SBOM_PREDICATE="$CHART_OUT/sbom.cdx.json"
[ -f "$SBOM_PREDICATE" ] || fail "chart-publish did not generate $SBOM_PREDICATE"
for file in "stratus-$VERSION.tgz" "stratus-docs-$VERSION.tar.gz"; do
    [ -f "$CHART_OUT/$file" ] || fail "chart-publish did not produce $file"
    cp "$CHART_OUT/$file" "$ARTIFACTS/release-chart/$file"
done
printf '%s\n' "$CHART_DIGEST" > "$ARTIFACTS/release-chart/chart-digest.txt"
sign_and_attest "$REGISTRY/charts/stratus@$CHART_DIGEST" "$SBOM_PREDICATE"
echo "    signed and attested chart $CHART_DIGEST"

step "push and attest stub runtime and base images in $REGISTRY"
for name in control-plane operator gateway wake-proxy; do
    build_dir="$ARTIFACTS/release-build-$name"
    mkdir -p "$build_dir"
    digest="$(python3 "$ROOT/scripts/stub-oci-image.py" push \
        --registry "$REGISTRY_URL" \
        --repository "$PREFIX/$name" \
        --tag "$VERSION" \
        --build-metadata "$build_dir/build-$name.json")"
    sign_and_attest "$REGISTRY/$name@$digest" "$SBOM_PREDICATE"
done
echo "    signed and attested 4 runtime images"

: > "$TMP/base-refs.txt"
for entry in \
    "rust=rust:1.100-bookworm" \
    "php-8.5-fpm=php:8.5-fpm-bookworm" \
    "php-8.5-octane=php:8.5-octane-bookworm" \
    "php-8.6-fpm=php:8.6-fpm-bookworm" \
    "php-8.6-octane=php:8.6-octane-bookworm"; do
    name="${entry%%=*}"
    spec="${entry#*=}"
    repo_part="${spec%%:*}"
    tag="${spec#*:}"
    repository="$PREFIX/$repo_part"
    digest="$(python3 "$ROOT/scripts/stub-oci-image.py" push \
        --registry "$REGISTRY_URL" \
        --repository "$repository" \
        --tag "$tag")"
    reference="$REGISTRY/$repo_part:$tag@$digest"
    printf '%s=%s\n' "$name" "$reference" >> "$TMP/base-refs.txt"
    sign_and_attest "$reference" "$SBOM_PREDICATE"
done
echo "    signed and attested 5 base images"

step "assemble release manifest and bundle with local-key verification"
ASSEMBLE_LOG="$TMP/assemble.log"
if ! STRATUS_COSIGN="$COSIGN" \
    STRATUS_COSIGN_KEY="$KEY" \
    STRATUS_COSIGN_PUB="$PUB" \
    STRATUS_COSIGN_PASSWORD="$KEY_PASSWORD" \
    STRATUS_GHCR_REGISTRY="$REGISTRY" \
    STRATUS_RELEASE_ARTIFACTS="$ARTIFACTS" \
    STRATUS_RELEASE_OUTPUT="$TMP/release" \
    RELEASE_VERSION="$VERSION" \
    RELEASE_TAG="$TAG" \
    RELEASE_COMMIT="$COMMIT" \
        bash "$ROOT/scripts/assemble-release.sh" > "$ASSEMBLE_LOG" 2>&1; then
    cat "$ASSEMBLE_LOG" >&2
    fail "assemble-release.sh failed"
fi
grep -E '^(wrote |release manifest: )' "$ASSEMBLE_LOG" | sed 's/^/    /' || true

step "validate release manifest, checksums, and bundle"
python3 - "$TMP/release/release-manifest.json" "$TMP/release" "$VERSION" "$TAG" "$COMMIT" "$REGISTRY" "$ARTIFACTS" "$TMP/base-refs.txt" <<'PY'
import hashlib
import json
import pathlib
import sys
import tarfile

manifest_path, out_dir, version, tag, commit, registry, artifacts, base_refs = sys.argv[1:]


def fail(message):
    raise SystemExit("error: " + message)


manifest = json.loads(pathlib.Path(manifest_path).read_text())
if manifest.get("version") != version:
    fail(f"manifest version {manifest.get('version')!r} != {version!r}")
release = manifest.get("release") or {}
if release.get("tag") != tag:
    fail(f"manifest tag {release.get('tag')!r} != {tag!r}")
if release.get("commit") != commit:
    fail(f"manifest commit {release.get('commit')!r} != {commit!r}")

images = {}
for name in ("control-plane", "operator", "gateway", "wake-proxy"):
    metadata = json.loads(
        pathlib.Path(artifacts, f"release-build-{name}", f"build-{name}.json").read_text()
    )
    digest = metadata["containerimage.digest"]
    images[name] = {"reference": f"{registry}/{name}@{digest}", "digest": digest}
if release.get("images") != images:
    fail("manifest runtime images do not match the pushed digests")

chart_digest = pathlib.Path(artifacts, "release-chart", "chart-digest.txt").read_text().strip()
expected_chart = {"reference": f"{registry}/charts/stratus@{chart_digest}", "digest": chart_digest}
if release.get("chart") != expected_chart:
    fail("manifest chart does not match the pushed digest")

base = {}
for line in pathlib.Path(base_refs).read_text().splitlines():
    if not line.strip():
        continue
    name, reference = line.split("=", 1)
    base[name] = {"reference": reference, "digest": reference.rsplit("@", 1)[1]}
if len(base) != 5:
    fail(f"expected 5 base image references, got {len(base)}")
if release.get("base_images") != base:
    fail("manifest base images do not match the pushed digests")

output = pathlib.Path(out_dir)
sums = output / "SHA256SUMS"
if not sums.is_file():
    fail("SHA256SUMS is missing")
for line in sums.read_text().splitlines():
    digest, name = line.split("  ", 1)
    path = output / name
    if not path.is_file():
        fail(f"SHA256SUMS references missing file {name}")
    actual = hashlib.sha256(path.read_bytes()).hexdigest()
    if actual != digest:
        fail(f"SHA256SUMS mismatch for {name}")

bundle = output / f"stratus-{version}-release.tar.gz"
if not bundle.is_file():
    fail(f"release bundle {bundle.name} is missing")
with tarfile.open(bundle, "r:gz") as archive:
    names = set(archive.getnames())
for required in (
    "release-manifest.json",
    "SHA256SUMS",
    "sbom.cdx.json",
    "secret-scan.json",
    f"stratus-{version}.tgz",
    f"stratus-docs-{version}.tar.gz",
):
    if required not in names:
        fail(f"release bundle is missing {required}")
if (manifest.get("secret_scan") or {}).get("status") != "clean":
    fail("secret scan status is not clean")
if int((manifest.get("sbom") or {}).get("components") or 0) <= 0:
    fail("SBOM has no components")

print("    manifest, SHA256SUMS, and bundle validated")
print(f"    chart {chart_digest}")
for name in sorted(images):
    print(f"    {name} {images[name]['digest']}")
for name in sorted(base):
    print(f"    {name} {base[name]['digest']}")
PY

step "remove throwaway registry repository $PREFIX"
cleanup_registry
echo "    cleaned $REGISTRY"
echo
echo "release dry run passed for $VERSION ($TAG)"
