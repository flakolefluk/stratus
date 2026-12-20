#!/usr/bin/env bash
# Build the Laravel PHP base image matrix and optionally publish it to the
# local Zot registry and/or load it into the dev kind cluster.
#
#   scripts/build-php-image.sh                       # build 8.5 + 8.6 locally
#   scripts/build-php-image.sh 8.6                   # one version (8.6 is the default runtime)
#   scripts/build-php-image.sh --push 8.5            # also push to Zot
#   scripts/build-php-image.sh --push --load-kind 8.5 8.6
#   scripts/build-php-image.sh --node 24 8.5         # Node 24 minimum variant (default is 26)
#   scripts/build-php-image.sh --server octane 8.5   # FrankenPHP/Octane base variant
#
# Environment overrides:
#   STRATUS_ZOT_ADDR      127.0.0.1:5050 (local Zot host port)
#   STRATUS_KIND_CLUSTER  stratus
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ZOT="${STRATUS_ZOT_ADDR:-127.0.0.1:5050}"
KIND_CLUSTER="${STRATUS_KIND_CLUSTER:-stratus}"
NODE_VERSION="26"
SERVER="fpm"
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
    --server)
      shift
      [ $# -gt 0 ] || { echo "--server needs fpm or octane" >&2; exit 2; }
      SERVER="$1"
      ;;
    --server=*) SERVER="${1#*=}" ;;
    -h|--help)
      sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) VERSIONS+=("$1") ;;
  esac
  shift
done

if [ "${#VERSIONS[@]}" -eq 0 ]; then
  VERSIONS=(8.5 8.6)
fi

case "$NODE_VERSION" in
  22|24) ;;
  *) echo "unsupported NODE_VERSION=$NODE_VERSION (expected 24 or 26)" >&2; exit 2 ;;
esac

case "$SERVER" in
  fpm) DOCKERFILE="$ROOT/deploy/images/php/Dockerfile" ;;
  octane) DOCKERFILE="$ROOT/deploy/images/php/Dockerfile.octane" ;;
  *) echo "unsupported --server $SERVER (expected fpm or octane)" >&2; exit 2 ;;
esac

for version in "${VERSIONS[@]}"; do
  case "$version" in
    8.5|8.6) ;;
    *) echo "unsupported PHP_VERSION=$version (expected 8.5 or 8.6)" >&2; exit 2 ;;
  esac
  tag="${version}-${SERVER}-bookworm"
  local_image="stratus/php:${tag}"

  echo "==> building $local_image (PHP $version, Node $NODE_VERSION, server $SERVER)"
  docker build \
    -f "$DOCKERFILE" \
    --build-arg "PHP_VERSION=$version" \
    --build-arg "NODE_VERSION=$NODE_VERSION" \
    --label "dev.stratus.node.version=$NODE_VERSION" \
    -t "$local_image" \
    "$ROOT/deploy/images/php"

  if [ "$PUSH" = "1" ]; then
    remote_image="${ZOT}/stratus/php:${tag}"
    echo "==> pushing $remote_image"
    docker tag "$local_image" "$remote_image"
    docker push "$remote_image"
  fi

  if [ "$LOAD_KIND" = "1" ]; then
    kind_image="host.docker.internal:${ZOT#*:}/stratus/php:${tag}"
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
echo "  STRATUS_BUILD_BASE_IMAGE_PHP=host.docker.internal:${ZOT#*:}/stratus/php:<version>-${SERVER}-bookworm"
echo "Smoke check:"
echo "  docker run --rm stratus/php:${VERSIONS[0]}-${SERVER}-bookworm php-entrypoint --check"
