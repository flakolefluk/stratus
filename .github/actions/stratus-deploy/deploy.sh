#!/usr/bin/env bash
set -euo pipefail

: "${STRATUS_BASE_URL:?base-url is required}"
: "${STRATUS_TOKEN:?token is required}"
: "${STRATUS_ENVIRONMENT:?environment is required}"

base="${STRATUS_BASE_URL%/}"
body="{}"
if [ -n "${STRATUS_IMAGE:-}" ] || [ -n "${STRATUS_COMMIT:-}" ]; then
    body="$(python3 - <<'PY'
import json, os
payload = {}
if os.environ.get("STRATUS_IMAGE"):
    payload["image"] = os.environ["STRATUS_IMAGE"]
if os.environ.get("STRATUS_COMMIT"):
    payload["commit"] = os.environ["STRATUS_COMMIT"]
print(json.dumps(payload))
PY
)"
fi

response="$(curl -fsS -X POST \
    -H "authorization: Bearer ${STRATUS_TOKEN}" \
    -H "content-type: application/json" \
    -H "accept: application/json" \
    -d "$body" \
    "${base}/api/environments/${STRATUS_ENVIRONMENT}/deploy")"

echo "$response"
deployment="$(python3 -c 'import json,sys; d=json.load(sys.stdin); print(d.get("deployment_id", ""), d.get("status", ""))' <<<"$response")"
echo "deployment=$deployment" >> "${GITHUB_OUTPUT:-/dev/null}"
