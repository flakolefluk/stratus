#!/usr/bin/env bash
# Offline tests for scripts/backup-control-plane.sh using fake kubectl and
# Postgres client binaries. Run from the repository root or via make ci.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$ROOT/scripts/backup-control-plane.sh"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/stratus-backup-test.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

BIN="$WORK/bin"
STATE="$WORK/state"
mkdir -p "$BIN" "$STATE"
export FAKE_STATE="$STATE"
export FAKE_LOG="$WORK/calls.log"
: >"$FAKE_LOG"

cat >"$BIN/kubectl" <<'EOF'
#!/usr/bin/env bash
printf 'kubectl %s\n' "$*" >>"$FAKE_LOG"
args=("$@")
idx=0
# Skip global -n namespace.
while [ "${#args[@]}" -gt 0 ]; do
    case "${args[0]}" in
        -n) args=("${args[@]:2}") ;;
        *) break ;;
    esac
done
verb="${args[0]:-}"
sub="${args[1]:-}"
rest=("${args[@]:2}")
if [ "$verb" = "get" ] && [ "$sub" = "deployment" ] && [ "${rest[0]:-}" = "stratus-postgres" ]; then
    exit 0
fi
if [ "$verb" = "get" ] && [ "$sub" = "pod" ] && [ "${rest[0]:-}" = "stratus-postgres-1" ]; then
    exit 0
fi
if [ "$verb" = "get" ] && [ "$sub" = "pods" ]; then
    printf 'stratus-postgres-1'
    exit 0
fi
if [ "$verb" != "exec" ]; then
    echo "fake kubectl: unexpected command $*" >&2
    exit 2
fi
# Drop target and "--".
while [ "${#args[@]}" -gt 0 ] && [ "${args[0]}" != "--" ]; do
    args=("${args[@]:1}")
done
args=("${args[@]:1}")
cmd="${args[0]:-}"
shift || true
if [ "$cmd" = "pg_dump" ]; then
    printf -- '--\n-- PostgreSQL database dump\n--\nCREATE TABLE probe_table (id integer);\n'
    exit 0
fi
if [ "$cmd" = "psql" ]; then
    sql=""
    db=""
    action=""
    while [ "$#" -gt 0 ]; do
        case "$1" in
            -d) db="$2"; shift 2 ;;
            -tAc) action="query"; sql="$2"; shift 2 ;;
            -c) action="command"; sql="$2"; shift 2 ;;
            -f) action="file"; sql="$2"; shift 2 ;;
            -v|-U) shift 2 ;;
            *) shift ;;
        esac
    done
    if [ "$action" = "query" ]; then
        case "$sql" in
            "select 1 from pg_database where datname = '"*)
                name="${sql#select 1 from pg_database where datname = \'}"; name="${name%\'}"
                if [ -f "$FAKE_STATE/db-$name" ]; then printf '1\n'; fi
                ;;
            "select count(*) from information_schema.tables"*)
                printf '47\n'
                ;;
            *) echo "fake psql: unexpected query $sql" >&2; exit 2 ;;
        esac
        exit 0
    fi
    if [ "$action" = "command" ]; then
        name="${sql#create database \"}"; name="${name%\"}"
        touch "$FAKE_STATE/db-$name"
        exit 0
    fi
    if [ "$action" = "file" ]; then
        cat "$sql" >"$FAKE_STATE/restored-$db"
        exit 0
    fi
    cat >"$FAKE_STATE/restored-$db"
    exit 0
fi
echo "fake kubectl: unexpected exec command $cmd" >&2
exit 2
EOF
chmod +x "$BIN/kubectl"

cat >"$BIN/pg_dump" <<'EOF'
#!/usr/bin/env bash
printf 'pg_dump %s\n' "$*" >>"$FAKE_LOG"
printf -- '--\n-- PostgreSQL database dump\n--\nCREATE TABLE direct_probe (id integer);\n'
EOF
cat >"$BIN/psql" <<'EOF'
#!/usr/bin/env bash
printf 'psql %s\n' "$*" >>"$FAKE_LOG"
dbname=""
sql=""
file=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --dbname=*) dbname="${1#--dbname=}"; shift ;;
        -tAc|-c) sql="$2"; shift 2 ;;
        -f) file="$2"; shift 2 ;;
        -v) shift 2 ;;
        *) shift ;;
    esac
done
case "$sql" in
    "select 1 from pg_database where datname = '"*)
        name="${sql#select 1 from pg_database where datname = \'}"; name="${name%\'}"
        if [ -f "$FAKE_STATE/url-$name" ]; then printf '1\n'; fi
        ;;
    "select count(*) from information_schema.tables"*)
        printf '47\n'
        ;;
    "create database \""*)
        name="${sql#create database \"}"; name="${name%\"}"
        touch "$FAKE_STATE/url-$name"
        ;;
esac
if [ -n "$file" ]; then
    cp "$file" "$FAKE_STATE/url-restored"
fi
EOF
chmod +x "$BIN/pg_dump" "$BIN/psql"
export PATH="$BIN:$PATH"
chmod +x "$SCRIPT"

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

expect_fail() {
    local pattern="$1"; shift
    local output status
    set +e
    output="$("$@" 2>&1)"
    status=$?
    set -e
    [ "$status" -ne 0 ] || fail "expected failure for: $*"
    printf '%s' "$output" | grep -q "$pattern" || fail "expected '$pattern' in output: $output"
}

# Backup writes a 0600 dump and checksum, and invokes pg_dump on the resolved deployment.
OUT="$WORK/dumps/control-plane.sql"
"$SCRIPT" backup --output "$OUT" >"$WORK/backup.out"
grep -q "backup: wrote $OUT" "$WORK/backup.out" || fail "backup did not report output"
grep -q "sha256 " "$WORK/backup.out" || fail "backup did not report checksum"
[ -s "$OUT" ] || fail "backup file empty"
mode="$(stat -f '%Lp' "$OUT" 2>/dev/null || stat -c '%a' "$OUT")"
[ "$mode" = "600" ] || fail "backup file mode is $mode, not 0600"
[ -s "$OUT.sha256" ] || fail "checksum sidecar missing"
grep -q "PostgreSQL database dump" "$OUT" || fail "backup content missing dump header"
grep -q "kubectl -n default exec deploy/stratus-postgres -- pg_dump -U postgres -d stratus --no-owner --no-privileges --clean --if-exists" "$FAKE_LOG" \
    || fail "pg_dump not invoked through kubectl exec"

# Restore into a scratch database creates it and pipes the dump with ON_ERROR_STOP.
"$SCRIPT" restore "$OUT" --database stratus_restore_check >"$WORK/restore.out"
grep -q "created database stratus_restore_check" "$WORK/restore.out" || fail "did not create scratch database"
grep -q "restored $OUT into stratus_restore_check (47 public tables)" "$WORK/restore.out" || fail "restore summary wrong"
grep -q "PostgreSQL database dump" "$STATE/restored-stratus_restore_check" || fail "dump was not piped into psql"
grep -q "psql -U postgres -d stratus_restore_check -v ON_ERROR_STOP=1" "$FAKE_LOG" || fail "restore did not use ON_ERROR_STOP"

# Restoring over an existing database requires --force.
expect_fail "already exists" "$SCRIPT" restore "$OUT" --database stratus_restore_check
"$SCRIPT" restore "$OUT" --database stratus_restore_check --force >"$WORK/force.out"
grep -q "restored $OUT into stratus_restore_check (47 public tables)" "$WORK/force.out" || fail "--force restore failed"

# Bad database names and missing files are rejected before touching Postgres.
expect_fail "invalid database name" "$SCRIPT" restore "$OUT" --database "bad;drop"
expect_fail "backup file not found" "$SCRIPT" restore "$WORK/missing.sql" --database fresh
printf 'not a dump\n' >"$WORK/bad.sql"
expect_fail "does not look like a pg_dump" "$SCRIPT" restore "$WORK/bad.sql" --database fresh
expect_fail "unknown restore option" "$SCRIPT" restore "$OUT" --bogus

# Direct URL mode uses pg_dump/psql and targets the scratch database in the URL.
"$SCRIPT" backup --url "postgres://u:p@db.example:5432/stratus?sslmode=require" --output "$WORK/direct.sql" >/dev/null
grep -q "pg_dump --dbname=postgres://u:p@db.example:5432/stratus?sslmode=require" "$FAKE_LOG" || fail "direct pg_dump URL wrong"
"$SCRIPT" restore "$WORK/direct.sql" --url "postgres://u:p@db.example:5432/stratus?sslmode=require" --database direct_probe >"$WORK/direct-restore.out"
grep -q "restored $WORK/direct.sql into direct_probe (47 public tables)" "$WORK/direct-restore.out" || fail "direct restore summary wrong"
grep -q "psql --dbname=postgres://u:p@db.example:5432/postgres" "$FAKE_LOG" || fail "direct admin URL did not target postgres"
grep -q "psql --dbname=postgres://u:p@db.example:5432/direct_probe?sslmode=require -v ON_ERROR_STOP=1 -f $WORK/direct.sql" "$FAKE_LOG" \
    || fail "direct restore URL wrong"
expect_fail "already exists" "$SCRIPT" restore "$WORK/direct.sql" --url "postgres://u:p@db.example:5432/stratus" --database direct_probe

echo "ok: backup-control-plane.sh tests passed"
