#!/usr/bin/env bash
# Back up and restore the Stratus control-plane Postgres database.
#
#   scripts/backup-control-plane.sh backup [--output FILE]
#   scripts/backup-control-plane.sh restore FILE [--database DB] [--force]
#
# Options:
#   --namespace NS   Kubernetes namespace for the bundled Postgres (default: default)
#   --pod TARGET     kubectl target for Postgres, e.g. deploy/stratus-postgres
#                    or stratus-postgres-1 (default: auto-detect)
#   --database DB    Control-plane database (default: stratus)
#   --user USER      Postgres user inside the pod (default: postgres)
#   --url URL        Connect directly with pg_dump/psql instead of kubectl
#                    (or set STRATUS_CONTROL_PLANE_DATABASE_URL)
#   --force          Restore into a database that already exists
#
# Backups contain sealed secrets and password hashes; the file is written with
# mode 0600 and a .sha256 sidecar. Restoring into an existing database requires
# --force. Rehearse a restore into a scratch database before relying on it:
#
#   scripts/backup-control-plane.sh restore dump.sql --database stratus_restore_check

set -euo pipefail

usage() {
    awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"
    exit "${1:-1}"
}

die() {
    echo "backup-control-plane: $*" >&2
    exit 1
}

NAMESPACE="${STRATUS_CONTROL_PLANE_NAMESPACE:-default}"
TARGET="${STRATUS_CONTROL_PLANE_POSTGRES:-}"
DATABASE="${STRATUS_CONTROL_PLANE_DATABASE:-stratus}"
PG_USER="${STRATUS_CONTROL_PLANE_PG_USER:-postgres}"
URL="${STRATUS_CONTROL_PLANE_DATABASE_URL:-}"
OUTPUT=""
FORCE=0

validate_database() {
    case "$1" in
        ""|*[!A-Za-z0-9_]*) die "invalid database name '$1' (letters, digits, underscore only)" ;;
    esac
}

url_with_database() {
    local url="$1" database="$2" base query=""
    base="${url%%\?*}"
    if [ "$base" != "$url" ]; then
        query="?${url#*\?}"
    fi
    if [[ "$base" == */* ]]; then
        base="${base%/*}"
    fi
    printf '%s/%s%s' "$base" "$database" "$query"
}

resolve_target() {
    if [ -n "$TARGET" ]; then
        printf '%s' "$TARGET"
        return
    fi
    if kubectl -n "$NAMESPACE" get deployment stratus-postgres >/dev/null 2>&1; then
        printf 'deploy/stratus-postgres'
        return
    fi
    if kubectl -n "$NAMESPACE" get pod stratus-postgres-1 >/dev/null 2>&1; then
        printf 'stratus-postgres-1'
        return
    fi
    local pod
    pod="$(kubectl -n "$NAMESPACE" get pods -l cnpg.io/cluster=stratus-postgres \
        -o jsonpath='{.items[0].metadata.name}' 2>/dev/null || true)"
    if [ -n "$pod" ]; then
        printf '%s' "$pod"
        return
    fi
    die "no Postgres deployment or pod found in namespace $NAMESPACE; pass --pod or --url"
}

kube_exec() {
    kubectl -n "$NAMESPACE" exec "$RESOLVED_TARGET" -- "$@"
}

require_local_binary() {
    command -v "$1" >/dev/null 2>&1 || die "$1 not found; install the Postgres client or omit --url to use kubectl exec"
}

file_size_bytes() {
    wc -c <"$1" | tr -d ' '
}

checksum_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    else
        echo ""
    fi
}

check_backup_file() {
    local file="$1"
    [ -f "$file" ] || die "backup file not found: $file"
    [ -s "$file" ] || die "backup file is empty: $file"
    if ! grep -q "PostgreSQL database dump" "$file" 2>/dev/null; then
        die "$file does not look like a pg_dump SQL file"
    fi
}

do_backup() {
    validate_database "$DATABASE"
    local stamp default_output
    stamp="$(date -u +%Y%m%dT%H%M%SZ)"
    default_output="backups/control-plane-${DATABASE}-${stamp}.sql"
    if [ -z "$OUTPUT" ]; then
        OUTPUT="$default_output"
    fi
    local dir tmp
    dir="$(dirname "$OUTPUT")"
    if [ ! -d "$dir" ]; then
        mkdir -p "$dir"
        chmod 700 "$dir"
    fi
    tmp="$(mktemp "${OUTPUT}.tmp.XXXXXX")"
    TMP_FILE="$tmp"
    trap 'rm -f "$TMP_FILE"' EXIT

    umask 077
    if [ -n "$URL" ]; then
        require_local_binary pg_dump
        pg_dump --dbname="$URL" --no-owner --no-privileges --clean --if-exists >"$tmp"
    else
        command -v kubectl >/dev/null 2>&1 || die "kubectl not found (or pass --url)"
        RESOLVED_TARGET="$(resolve_target)"
        kube_exec pg_dump -U "$PG_USER" -d "$DATABASE" --no-owner --no-privileges --clean --if-exists >"$tmp"
    fi

    [ -s "$tmp" ] || die "pg_dump produced an empty file"
    grep -q "PostgreSQL database dump" "$tmp" || die "pg_dump output is not a PostgreSQL dump"
    chmod 600 "$tmp"
    mv "$tmp" "$OUTPUT"
    trap - EXIT

    local checksum
    checksum="$(checksum_file "$OUTPUT")"
    if [ -n "$checksum" ]; then
        printf '%s  %s\n' "$checksum" "$(basename "$OUTPUT")" >"${OUTPUT}.sha256"
        chmod 600 "${OUTPUT}.sha256"
        echo "backup: wrote $OUTPUT ($(file_size_bytes "$OUTPUT") bytes, sha256 $checksum)"
    else
        echo "backup: wrote $OUTPUT ($(file_size_bytes "$OUTPUT") bytes)"
    fi
}

do_restore() {
    local file="${1:-}"
    [ -n "$file" ] || usage 1
    validate_database "$DATABASE"
    check_backup_file "$file"

    if [ -n "$URL" ]; then
        require_local_binary psql
        local admin_url target_url exists tables
        admin_url="$(url_with_database "$URL" postgres)"
        target_url="$(url_with_database "$URL" "$DATABASE")"
        exists="$(psql --dbname="$admin_url" -tAc "select 1 from pg_database where datname = '$DATABASE'" 2>/dev/null | tr -d '[:space:]')"
        if [ "$exists" = "1" ]; then
            [ "$FORCE" = "1" ] || die "database '$DATABASE' already exists; pass --force to restore into it or choose a scratch database"
        else
            psql --dbname="$admin_url" -v ON_ERROR_STOP=1 -c "create database \"$DATABASE\"" >/dev/null
            echo "restore: created database $DATABASE"
        fi
        psql --dbname="$target_url" -v ON_ERROR_STOP=1 -f "$file" >/dev/null
        tables="$(psql --dbname="$target_url" -tAc "select count(*) from information_schema.tables where table_schema = 'public'" | tr -d '[:space:]')"
        echo "restore: restored $file into $DATABASE ($tables public tables)"
        return
    fi

    command -v kubectl >/dev/null 2>&1 || die "kubectl not found (or pass --url)"
    RESOLVED_TARGET="$(resolve_target)"
    local exists tables
    exists="$(kube_exec psql -U "$PG_USER" -d postgres -tAc "select 1 from pg_database where datname = '$DATABASE'" | tr -d '[:space:]')"
    if [ "$exists" = "1" ]; then
        [ "$FORCE" = "1" ] || die "database '$DATABASE' already exists; pass --force to restore into it or choose a scratch database"
    else
        kube_exec psql -U "$PG_USER" -d postgres -v ON_ERROR_STOP=1 -c "create database \"$DATABASE\"" >/dev/null
        echo "restore: created database $DATABASE"
    fi
    kubectl -n "$NAMESPACE" exec -i "$RESOLVED_TARGET" -- psql -U "$PG_USER" -d "$DATABASE" -v ON_ERROR_STOP=1 <"$file" >/dev/null
    tables="$(kube_exec psql -U "$PG_USER" -d "$DATABASE" -tAc "select count(*) from information_schema.tables where table_schema = 'public'" | tr -d '[:space:]')"
    echo "restore: restored $file into $DATABASE ($tables public tables)"
}

command="${1:-}"
if [ -z "$command" ]; then
    usage 1
fi
shift

case "$command" in
    backup)
        while [ "$#" -gt 0 ]; do
            case "$1" in
                --output) OUTPUT="${2:-}"; [ -n "$OUTPUT" ] || usage 1; shift 2 ;;
                --namespace) NAMESPACE="${2:-}"; [ -n "$NAMESPACE" ] || usage 1; shift 2 ;;
                --pod) TARGET="${2:-}"; [ -n "$TARGET" ] || usage 1; shift 2 ;;
                --database) DATABASE="${2:-}"; [ -n "$DATABASE" ] || usage 1; shift 2 ;;
                --user) PG_USER="${2:-}"; [ -n "$PG_USER" ] || usage 1; shift 2 ;;
                --url) URL="${2:-}"; [ -n "$URL" ] || usage 1; shift 2 ;;
                -h|--help) usage 0 ;;
                *) die "unknown backup option: $1" ;;
            esac
        done
        do_backup
        ;;
    restore)
        FILE=""
        while [ "$#" -gt 0 ]; do
            case "$1" in
                --namespace) NAMESPACE="${2:-}"; [ -n "$NAMESPACE" ] || usage 1; shift 2 ;;
                --pod) TARGET="${2:-}"; [ -n "$TARGET" ] || usage 1; shift 2 ;;
                --database) DATABASE="${2:-}"; [ -n "$DATABASE" ] || usage 1; shift 2 ;;
                --user) PG_USER="${2:-}"; [ -n "$PG_USER" ] || usage 1; shift 2 ;;
                --url) URL="${2:-}"; [ -n "$URL" ] || usage 1; shift 2 ;;
                --force) FORCE=1; shift ;;
                -h|--help) usage 0 ;;
                -*)
                    die "unknown restore option: $1"
                    ;;
                *)
                    [ -z "$FILE" ] || die "unexpected argument: $1"
                    FILE="$1"
                    shift
                    ;;
            esac
        done
        do_restore "$FILE"
        ;;
    -h|--help|help)
        usage 0
        ;;
    *)
        die "unknown command: $command"
        ;;
esac
