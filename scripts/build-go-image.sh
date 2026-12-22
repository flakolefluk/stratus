#!/usr/bin/env bash
# Build the Laravel Go base image (Go 1.27 + Node) and optionally publish it to
# the local Zot registry and/or load it into the dev kind cluster.
#
#   scripts/build-go-image.sh                         # build 1.27 locally
#   scripts/build-go-image.sh --push                  # also push to Zot
#   scripts/build-go-image.sh --push --load-kind      # push and load into kind
#   scripts/build-go-image.sh --node 24               # Node 24 minimum variant (default is 26)
#
# Environment overrides:
#   STRATUS_ZOT_ADDR      127.0.0.1:5050 (local Zot host port)
#   STRATUS_KIND_CLUSTER  stratus
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ZOT="${STRATUS_ZOT_ADDR:-127.0.0.1:5050}"
KIND_CLUSTER="${STRATUS_KIND_CLUSTER:-stratus}"
NODE_VERSION="26"
PUSH=0
LOAD_KIND=0
VERSIONS=()

while [ $# -gt 0 ]; do
  case "$1" in
    --push) PUSH=1 ;;
    --load-kind) LOAD_KIND=1 ;;
    --node)
      shift
      [ $# -gt 0 ] || { echo "--node needs a version" >&2; exit 2; }
      NODE_VERSION="$1"
      ;;
    --node=*) NODE_VERSION="${1#*=}" ;;
    -h|--help)
      sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) VERSIONS+=("$1") ;;
  esac
  shift
done

if [ "${#VERSIONS[@]}" -eq 0 ]; then
  VERSIONS=(1.27)
fi

case "$NODE_VERSION" in
  24|26) ;;
  *) echo "unsupported NODE_VERSION=$NODE_VERSION (expected 24 or 26)" >&2; exit 2 ;;
esac

for version in "${VERSIONS[@]}"; do
  case "$version" in
    1.27) ;;
    *) echo "unsupported GO_VERSION=$version (expected 1.27)" >&2; exit 2 ;;
  esac
  tag="${version}-trixie"
  local_image="stratus/go:${tag}"

  echo "==> building $local_image (Go $version, Node $NODE_VERSION)"
  docker build \
    -f "$ROOT/deploy/images/go/Dockerfile" \
    --build-arg "GO_VERSION=$version" \
    --build-arg "NODE_VERSION=$NODE_VERSION" \
    --label "dev.stratus.node.version=$NODE_VERSION" \
    -t "$local_image" \
    "$ROOT/deploy/images/go"

  if [ "$PUSH" = "1" ]; then
    remote_image="${ZOT}/stratus/go:${tag}"
    echo "==> pushing $remote_image"
    docker tag "$local_image" "$remote_image"
    docker push "$remote_image"
  fi

  if [ "$LOAD_KIND" = "1" ]; then
    kind_image="host.docker.internal:${ZOT#*:}/stratus/go:${tag}"
    echo "==> loading $kind_image into kind/$KIND_CLUSTER"
    docker tag "$local_image" "$kind_image"
    kind load docker-image "$kind_image" --name "$KIND_CLUSTER"
  fi
done

if [ "$PUSH" = "1" ]; then
  echo "==> local Zot catalog"
  curl -fsS "http://${ZOT}/v2/_catalog"
  echo
fi

echo
echo "Local override for the dev control plane:"
echo "  STRATUS_BUILD_BASE_IMAGE_GO=host.docker.internal:${ZOT#*:}/stratus/go:<version>-trixie"
echo "Smoke check:"
echo "  docker run --rm stratus/go:${VERSIONS[0]}-trixie sh -c 'go version && node --version && npm --version'"
