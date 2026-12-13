#!/usr/bin/env bash
# Check or add the local hostnames the dev gateway serves.
#
#   scripts/dev-hosts.sh            # report missing entries
#   scripts/dev-hosts.sh --apply    # append them with sudo and flush DNS
#
# STRATUS_HOSTS_FILE overrides /etc/hosts (used by tests).
set -euo pipefail

HOSTS_FILE="${STRATUS_HOSTS_FILE:-/etc/hosts}"
DOMAIN="${STRATUS_BASE_DOMAIN:-siren.local}"
HOSTS=("$DOMAIN" "staging.$DOMAIN" "pr-7.$DOMAIN" "ws.$DOMAIN")
LINE="127.0.0.1 ${HOSTS[*]}"

missing=()
for host in "${HOSTS[@]}"; do
  if ! grep -Eq "(^|[[:space:]])${host//./\\.}([[:space:]]|$)" "$HOSTS_FILE" 2>/dev/null; then
    missing+=("$host")
  fi
done

if [ ${#missing[@]} -eq 0 ]; then
  echo "hosts: all dev hostnames resolve from $HOSTS_FILE"
else
  echo "hosts: missing in $HOSTS_FILE: ${missing[*]}"
  echo "add with:"
  echo "  echo '$LINE' | sudo tee -a $HOSTS_FILE"

  if [ "${1:-}" = "--apply" ]; then
    if [ "$HOSTS_FILE" != "/etc/hosts" ]; then
      printf '%s\n' "$LINE" >>"$HOSTS_FILE"
      echo "hosts: appended to $HOSTS_FILE"
    else
      printf '%s\n' "$LINE" | sudo tee -a "$HOSTS_FILE" >/dev/null
      sudo dscacheutil -flushcache 2>/dev/null || true
      sudo killall -HUP mDNSResponder 2>/dev/null || true
      echo "hosts: appended to $HOSTS_FILE and DNS cache flushed"
    fi
  fi
fi

echo
echo "URLs (gateway port-forward on 18084/18443):"
echo "  http://$DOMAIN:18084/siren"
echo "  http://staging.$DOMAIN:18084/siren"
echo "  http://pr-7.$DOMAIN:18084/siren"

if command -v curl >/dev/null 2>&1; then
  status=$(curl -s -o /dev/null -w '%{http_code}' -H "Host: staging.$DOMAIN" http://127.0.0.1:18084/siren || true)
  echo "  gateway probe: HTTP $status"
fi
