#!/usr/bin/env bash
# Resolve the manifest digest for a pushed image reference.
#
# GHCR can briefly return "not found" when a tag is inspected immediately after
# a multi-arch merge push. Retry with a short delay and require a valid sha256
# digest so callers never write an empty digest into build metadata.

set -euo pipefail

if [ "$#" -ne 1 ] || [ -z "$1" ]; then
    echo "usage: scripts/resolve-image-digest.sh <image-reference>" >&2
    exit 2
fi

reference="$1"
docker="${STRATUS_DOCKER:-docker}"
attempts="${STRATUS_DIGEST_ATTEMPTS:-12}"
delay="${STRATUS_DIGEST_DELAY_SECONDS:-2}"

case "$attempts" in
    ''|*[!0-9]*|0)
        echo "error: STRATUS_DIGEST_ATTEMPTS must be a positive integer" >&2
        exit 2
        ;;
esac
case "$delay" in
    ''|*[!0-9]*)
        echo "error: STRATUS_DIGEST_DELAY_SECONDS must be a non-negative integer" >&2
        exit 2
        ;;
esac

for attempt in $(seq 1 "$attempts"); do
    digest="$("$docker" buildx imagetools inspect --format '{{.Manifest.Digest}}' "$reference" 2>/dev/null | tr -d '\r\n' || true)"
    if [[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]]; then
        printf '%s\n' "$digest"
        exit 0
    fi
    if [ "$attempt" -lt "$attempts" ]; then
        echo "warning: digest for $reference not visible yet (attempt $attempt/$attempts); retrying in ${delay}s" >&2
        sleep "$delay"
    fi
done

echo "error: could not resolve a sha256 digest for $reference after $attempts attempts" >&2
exit 1
