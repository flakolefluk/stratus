#!/usr/bin/env bash
# Check the local Stratus development environment.
#
#   make doctor
#
# Exits non-zero when something the next loop needs is broken (tools, cluster,
# port-forwards, control plane, Siren URLs, disk). Unpushed commits and a dirty
# tree are reported but do not fail.

set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

failures=0
ok() { printf 'ok   %s\n' "$*"; }
warn() { printf 'warn %s\n' "$*"; }
bad() { printf 'FAIL %s\n' "$*"; failures=$((failures + 1)); }

if ! command -v cargo >/dev/null 2>&1; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi

echo "== tools"
for tool in cargo node npm kubectl helm docker python3 ruby; do
    if command -v "$tool" >/dev/null 2>&1; then
        case "$tool" in
            kubectl) version="$(kubectl version --client 2>/dev/null | head -1)" ;;
            helm) version="$(helm version --short 2>/dev/null | head -1)" ;;
            *) version="$("$tool" --version 2>/dev/null | head -1)" ;;
        esac
        ok "$tool ${version:-(installed)}"
    else
        bad "$tool missing"
    fi
done

echo "== cluster"
context="$(kubectl config current-context 2>/dev/null)"
if [ -n "$context" ]; then
    ok "kube context $context"
else
    bad "no kube context"
fi

if kubectl get --raw=/readyz >/dev/null 2>&1; then
    ok "cluster API ready"
else
    bad "cluster API not ready"
fi

pods="$(kubectl get pods --no-headers 2>/dev/null | wc -l | tr -d ' ')"
if [ "${pods:-0}" -ge 5 ]; then
    ok "$pods pods running"
else
    bad "only ${pods:-0} pods (expected at least 5)"
fi
for component in stratus-postgres stratus-valkey stratus-gateway; do
    if kubectl get pods --no-headers 2>/dev/null | grep -q "^${component}"; then
        ok "$component pod"
    else
        bad "$component pod missing"
    fi
done

jobs="$(kubectl get jobs --no-headers 2>/dev/null | wc -l | tr -d ' ')"
if [ "${jobs:-0}" -eq 0 ]; then
    ok "no Jobs"
else
    warn "${jobs} Job(s) still present"
fi

echo "== port-forwards"
for port in 55432 56379 18084 18443; do
    if nc -z -w 1 127.0.0.1 "$port" >/dev/null 2>&1; then
        ok "127.0.0.1:$port"
    else
        bad "127.0.0.1:$port is not listening (restart the port-forward)"
    fi
done

echo "== control plane"
token="${STRATUS_TOKEN:-}"
if [ -z "$token" ] && [ -f /tmp/stratus-token ]; then
    token="$(cat /tmp/stratus-token)"
fi
if [ -n "$token" ]; then
    health="$(curl -s --max-time 5 -H "authorization: Bearer $token" http://127.0.0.1:8000/api/health 2>/dev/null)"
    case "$health" in
        *'"status":"ok"'*) ok "control-plane health" ;;
        *) bad "control-plane health: ${health:-no response}" ;;
    esac
else
    if [ "$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 http://127.0.0.1:8000/up)" = "200" ]; then
        ok "control-plane /up (no STRATUS_TOKEN for /api/health)"
    else
        bad "control-plane not responding on :8000"
    fi
fi

echo "== Siren"
staging="$(curl -s -o /dev/null -w '%{http_code}' --max-time 30 -H 'Host: staging.siren.local' http://127.0.0.1:18084/siren)"
if [ "$staging" = "200" ]; then
    ok "staging 200"
else
    bad "staging returned $staging"
fi
production="$(curl -s -o /dev/null -w '%{http_code}' --max-time 60 http://127.0.0.1:18084/siren)"
if [ "$production" = "200" ]; then
    ok "production 200 (woken if it was asleep)"
else
    bad "production returned $production"
fi
ws="$(curl -s --max-time 15 -H 'Host: ws.siren.local' http://127.0.0.1:18084/up 2>/dev/null)"
case "$ws" in
    *OK*) ok "ws health" ;;
    *) bad "ws health: ${ws:-no response}" ;;
esac

echo "== disk and binaries"
free_gb="$(df -Pk "$ROOT" | awk 'NR == 2 { printf "%d", $4 / 1024 / 1024 }')"
if [ "${free_gb:-0}" -ge 4 ]; then
    ok "${free_gb} GB free"
else
    warn "only ${free_gb:-0} GB free; remove build targets before a large build"
fi
for binary in stratus-control-plane stratus-operator stratus-cli stratus-mcp; do
    if [ -x "/tmp/$binary" ]; then
        ok "/tmp/$binary"
    else
        warn "/tmp/$binary missing"
    fi
done

echo "== dev stack"
if [ -f "$ROOT/.dev/env" ]; then
    ok ".dev/env present"
else
    warn "no .dev/env (run make dev)"
fi
for process in control-plane operator; do
    pid_file="$ROOT/.dev/$process.pid"
    if [ -f "$pid_file" ] && kill -0 "$(cat "$pid_file")" 2>/dev/null; then
        ok "make dev $process (pid $(cat "$pid_file"))"
    else
        warn "$process is not running under make dev"
    fi
done

# A dead operator leaves environment CRs unreconciled: deploys stay at
# "health_checking" with no Deployment and no error. Check the process even
# when the stack was started by hand (loop 597).
if pgrep -f 'stratus-operator' >/dev/null 2>&1; then
    ok "operator process"
else
    bad "no operator process (environment CRs will not reconcile)"
fi

echo "== git"
dirty="$(git status --porcelain | wc -l | tr -d ' ')"
if [ "${dirty:-0}" -eq 0 ]; then
    ok "tree clean"
else
    warn "$dirty uncommitted file(s)"
fi
unpushed="$(git log --oneline '@{u}..HEAD' 2>/dev/null | wc -l | tr -d ' ')"
if [ "${unpushed:-0}" -eq 0 ]; then
    ok "nothing unpushed"
else
    warn "$unpushed unpushed commit(s)"
fi

echo
if [ "$failures" -eq 0 ]; then
    echo "doctor: all checks passed"
    exit 0
fi
echo "doctor: $failures check(s) failed"
exit 1
