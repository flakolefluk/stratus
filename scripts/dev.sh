#!/usr/bin/env bash
# Start the local Stratus stack against the dev Kubernetes cluster.
#
#   make dev            # start (blocks; Ctrl-C stops what it started)
#   make dev-stop       # stop the processes and port-forwards it started
#
# This machine's setup: Postgres and Valkey run in the cluster, the control
# plane and operator run as host binaries. The script creates `.dev/env` with a
# generated dashboard password and reuses /tmp/stratus-key when it exists so
# sealed values stay readable. It does not bootstrap a fresh cluster; see the
# chart/installer for that.

set -eu

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

STATE="$ROOT/.dev"
CP="${STRATUS_DEV_CONTROL_PLANE:-/tmp/stratus-control-plane}"
OPERATOR="${STRATUS_DEV_OPERATOR:-/tmp/stratus-operator}"
PG_PORT=55432
REDIS_PORT=56379
HTTP_PORT=8000

stop_started() {
    for pid_file in "$STATE"/*.pid; do
        [ -f "$pid_file" ] || continue
        pid="$(cat "$pid_file")"
        if kill -0 "$pid" 2>/dev/null; then
            kill "$pid" 2>/dev/null || true
        fi
        rm -f "$pid_file"
    done
}

if [ "${1:-}" = "--stop" ]; then
    stop_started
    rm -f "$STATE"/*.log
    echo "dev: stopped the control plane, operator, and port-forwards it started"
    exit 0
fi

if [ ! -x "$CP" ] || [ ! -x "$OPERATOR" ]; then
    echo "dev: build the binaries first:" >&2
    echo "  cargo build --release --manifest-path apps/control-plane/Cargo.toml" >&2
    echo "  cargo build --release --manifest-path services/operator/Cargo.toml" >&2
    echo "then copy them to /tmp/stratus-control-plane and /tmp/stratus-operator" >&2
    exit 1
fi

mkdir -p "$STATE"
if [ ! -f "$STATE/env" ]; then
    secret_key="$(cat /tmp/stratus-key 2>/dev/null || printf 'base64:%s' "$(openssl rand -base64 32 | tr -d '\n')")"
    cat >"$STATE/env" <<EOF
APP_KEY="base64:$(openssl rand -base64 32 | tr -d '\n')"
STRATUS_SECRET_KEY="$secret_key"
STRATUS_DASHBOARD_PASSWORD="stratus-dev"
EOF
    chmod 600 "$STATE/env"
    echo "dev: wrote $STATE/env (dashboard password: stratus-dev)"
fi
# shellcheck disable=SC1090
set -a
. "$STATE/env"
set +a

if nc -z -w 1 127.0.0.1 "$HTTP_PORT" >/dev/null 2>&1; then
    echo "dev: something is already listening on :$HTTP_PORT; run make dev-stop first" >&2
    exit 1
fi

forward() {
    name="$1"
    local_port="$2"
    remote_port="$3"
    if ! nc -z -w 1 127.0.0.1 "$local_port" >/dev/null 2>&1; then
        kubectl port-forward "svc/$name" "$local_port:$remote_port" >"$STATE/$name-forward.log" 2>&1 &
        echo $! >"$STATE/$name-forward.pid"
    fi
}

forward stratus-postgres "$PG_PORT" 5432
forward stratus-valkey "$REDIS_PORT" 6379
forward stratus-gateway 18084 80
forward stratus-gateway 18443 443

for port in "$PG_PORT" "$REDIS_PORT" 18084 18443; do
    tries=0
    until nc -z -w 1 127.0.0.1 "$port" >/dev/null 2>&1; do
        tries=$((tries + 1))
        if [ "$tries" -ge 30 ]; then
            echo "dev: port $port did not come up; see $STATE/*-forward.log" >&2
            exit 1
        fi
        sleep 1
    done
done

env_vars=(
    APP_NAME=Stratus
    APP_ENV=production
    APP_DEBUG=false
    APP_URL="http://127.0.0.1:$HTTP_PORT"
    SERVER_HOST=0.0.0.0
    SERVER_PORT="$HTTP_PORT"
    "APP_KEY=$APP_KEY"
    "STRATUS_SECRET_KEY=$STRATUS_SECRET_KEY"
    "DATABASE_URL=postgres://postgres:postgres@127.0.0.1:$PG_PORT/stratus"
    "REDIS_URL=redis://127.0.0.1:$REDIS_PORT"
    STRATUS_BASE_DOMAIN=siren.local
    STRATUS_DEFAULT_REGION=local
    STRATUS_REGISTRY=host.docker.internal:5050
    STRATUS_REGISTRY_URL=http://127.0.0.1:5050
    STRATUS_NAMESPACE=default
    STRATUS_BACKUP_RETENTION=2
    STRATUS_AUTH_REQUIRED=true
    "STRATUS_DASHBOARD_PASSWORD=$STRATUS_DASHBOARD_PASSWORD"
    STRATUS_AUDIT_RETENTION_DAYS=90
    STRATUS_IDEMPOTENCY_RETENTION_DAYS=30
    STRATUS_PREVIEW_TTL_DAYS=7
    "STRATUS_QUEUE_REDIS_URL=redis://127.0.0.1:$REDIS_PORT"
    GITHUB_WEBHOOK_SECRET=testsecret
    GITLAB_WEBHOOK_SECRET=gitlabsecret
    BITBUCKET_WEBHOOK_SECRET=bitbucketsecret
    STRATUS_PREVIEW_HOST_SUFFIX=siren.local
    STRATUS_PREVIEW_URL_PORT=18084
    STRATUS_PREVIEW_URL_SCHEME=http
    STRATUS_APP_URL_SCHEME=http
    STRATUS_APP_URL_PORT=18084
    STRATUS_REVERB_INTERNAL_HOST=stratus-gateway.default.svc.cluster.local
    STRATUS_PREVIEW_IMAGE=siren:linux
    STRATUS_PREVIEW_BASE_ENV=production
    STRATUS_CERT_MANAGER_ISSUER=stratus-ca
    STRATUS_AUTO_CERTIFICATES=false
    MAIL_MAILER=log
    STRATUS_TOKEN_EXPIRY_ALERT_DAYS=7
    STRATUS_APPROVAL_REMINDER_HOURS=12
    STRATUS_DOMAIN_PENDING_ALERT_DAYS=7
    STRATUS_BUILDKIT_ADDR=tcp://127.0.0.1:1234
    STRATUS_BUILD_IN_CLUSTER=auto
    STRATUS_SOURCE_ROOT=/tmp/siren-build-src
    STRATUS_BUILD_BASE_IMAGE=host.docker.internal:5050/stratus/rust:1.100-trixie
)

# Views and built assets are resolved relative to the application directory.
cd "$ROOT/apps/control-plane"

echo "dev: migrating"
env "${env_vars[@]}" "$CP" migrate --force

echo "dev: starting operator"
env "${env_vars[@]}" RUST_LOG=info "$OPERATOR" >"$STATE/operator.log" 2>&1 &
operator_pid=$!
echo "$operator_pid" >"$STATE/operator.pid"

cleanup() {
    kill "$operator_pid" 2>/dev/null || true
    stop_started
}
trap cleanup EXIT INT TERM

echo "dev: starting control plane"
env "${env_vars[@]}" RUST_LOG=info "$CP" >"$STATE/control-plane.log" 2>&1 &
control_plane_pid=$!
echo "$control_plane_pid" >"$STATE/control-plane.pid"

tries=0
until [ "$(curl -s -o /dev/null -w '%{http_code}' --max-time 2 "http://127.0.0.1:$HTTP_PORT/up" 2>/dev/null)" = "200" ]; do
    tries=$((tries + 1))
    if [ "$tries" -ge 30 ]; then
        echo "dev: control plane did not become ready; see $STATE/control-plane.log" >&2
        exit 1
    fi
    sleep 1
done

cat <<EOF

Stratus is running:
  console   http://127.0.0.1:$HTTP_PORT
  password  $STRATUS_DASHBOARD_PASSWORD
  logs      $STATE/control-plane.log, $STATE/operator.log
  stop      make dev-stop
EOF

wait "$control_plane_pid"
