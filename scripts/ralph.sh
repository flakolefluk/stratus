#!/usr/bin/env bash
# Run Stratus loops as fresh OpenCode sessions ("ralph" mode).
#
# Each iteration starts with an empty context, reads the handoff in
# docs/08-current-state.md, ships exactly one loop, commits, and exits.
# The repository is the only memory between iterations.
#
# Usage: scripts/ralph.sh [options] [iterations] [timeout-seconds]
#
#   --for <duration>      run until the wall-clock deadline (1h, 90m, 3600);
#                         a running iteration is allowed to finish
#   -n, --iterations <n>  stop after n iterations
#   --timeout <seconds>   cap each iteration (default 3600)
#
# With --for, iterations run back-to-back until the deadline or the stop
# conditions below. The deadline only gates starting new iterations.
#
# Env:
#   RALPH_ITERATIONS     default 5 when no --for/--iterations is given
#   RALPH_TIMEOUT        per-iteration cap in seconds, default 3600 (60 min)
#   RALPH_MIN_REMAINING  don't start new iterations with less time left, 0
#   RALPH_MODEL          default opencode-go/deepseek-v4.1-flash
#   RALPH_AGENT          default build
#   RALPH_OPENCODE       opencode binary/command, default opencode
#   RALPH_PUSH           set to 1 to push after the last successful iteration
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: scripts/ralph.sh [options] [iterations] [timeout-seconds]

  --for <duration>      run until the wall-clock deadline (1h, 90m, 3600);
                        a running iteration is allowed to finish
  -n, --iterations <n>  stop after n iterations (default 5 without --for)
  --timeout <seconds>   cap each iteration (default 3600)
  -h, --help            show this help
USAGE
}

parse_seconds() {
  local value=$1 total=0 number unit
  if [[ "$value" =~ ^[0-9]+$ ]]; then
    echo "$value"
    return 0
  fi
  if [[ "$value" =~ [^0-9hms] ]] || [[ -z "$value" ]]; then
    echo "ralph: bad duration '$value' (use e.g. 1h, 90m, 1h30m)" >&2
    return 1
  fi
  while [[ "$value" =~ ^([0-9]+)([hms])(.*)$ ]]; do
    number=${BASH_REMATCH[1]}
    unit=${BASH_REMATCH[2]}
    value=${BASH_REMATCH[3]}
    case "$unit" in
      h) total=$((total + number * 3600)) ;;
      m) total=$((total + number * 60)) ;;
      s) total=$((total + number)) ;;
    esac
  done
  if [ -n "$value" ]; then
    echo "ralph: bad duration '$1' (use e.g. 1h, 90m, 1h30m)" >&2
    return 1
  fi
  echo "$total"
}

deadline_duration=""
iterations=""
iteration_timeout=""
positional=()

while [ $# -gt 0 ]; do
  case "$1" in
    --for | --duration)
      deadline_duration=${2:?ralph: --for needs a duration}
      shift 2
      ;;
    -n | --iterations)
      iterations=${2:?ralph: --iterations needs a count}
      shift 2
      ;;
    --timeout | --iteration-timeout)
      iteration_timeout=${2:?ralph: --timeout needs seconds}
      shift 2
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    --)
      shift
      positional+=("$@")
      break
      ;;
    -*)
      echo "ralph: unknown option $1" >&2
      usage >&2
      exit 2
      ;;
    *)
      positional+=("$1")
      shift
      ;;
  esac
done

if [ ${#positional[@]} -ge 1 ] && [ -z "$iterations" ]; then
  iterations=${positional[0]}
fi
if [ ${#positional[@]} -ge 2 ] && [ -z "$iteration_timeout" ]; then
  iteration_timeout=${positional[1]}
fi

if [ -n "$iterations" ] && ! [[ "$iterations" =~ ^[0-9]+$ ]]; then
  echo "ralph: iterations must be a number, got '$iterations'" >&2
  exit 2
fi
if [ -n "$iteration_timeout" ] && ! [[ "$iteration_timeout" =~ ^[0-9]+$ ]]; then
  echo "ralph: timeout must be seconds, got '$iteration_timeout'" >&2
  exit 2
fi

default_timeout=${iteration_timeout:-${RALPH_TIMEOUT:-3600}}
min_remaining=${RALPH_MIN_REMAINING:-0}
model=${RALPH_MODEL:-opencode-go/deepseek-v4.1-flash}
agent=${RALPH_AGENT:-build}
opencode_bin=${RALPH_OPENCODE:-opencode}

repo_root=$(git rev-parse --show-toplevel)
cd "$repo_root"

if ! command -v "$opencode_bin" >/dev/null 2>&1; then
  echo "ralph: '$opencode_bin' not found" >&2
  exit 1
fi
if [ ! -f docs/08-current-state.md ]; then
  echo "ralph: run this from the Stratus repository" >&2
  exit 1
fi
if [ -n "$(git status --porcelain)" ]; then
  echo "ralph: working tree is dirty; commit or stash before looping" >&2
  git status --short >&2
  exit 1
fi

started=$(date +%s)
deadline=0
if [ -n "$deadline_duration" ]; then
  deadline_seconds=$(parse_seconds "$deadline_duration")
  deadline=$((started + deadline_seconds))
fi

max_iterations=${iterations:-${RALPH_ITERATIONS:-0}}
if [ "$max_iterations" -eq 0 ] && [ "$deadline" -eq 0 ]; then
  max_iterations=5
fi

log_dir="${TMPDIR:-/tmp}/stratus-ralph-$(date +%Y%m%d-%H%M%S)"
mkdir -p "$log_dir"

if [ "$deadline" -gt 0 ]; then
  echo "ralph: up to ${deadline_seconds}s wall clock, ${default_timeout}s per iteration, logs in $log_dir"
else
  echo "ralph: $max_iterations iteration(s), ${default_timeout}s each, logs in $log_dir"
fi

read -r -d '' base_prompt <<'PROMPT' || true
You are one iteration of a fresh-session loop. The repository is the only
memory: read AGENTS.md, docs/08-current-state.md, and
docs/09-session-performance.md first. Run the resume checklist and the live
checks, report them briefly, then:

1. Pick exactly ONE unblocked candidate from "Next loop candidates" in
   docs/08-current-state.md. Skip anything under Blocked or awaiting a
   decision.
2. Ship it end-to-end: code, tests, and docs in the same loop. Match sibling
   code instead of inventing a second pattern.
3. Verify against the live kind cluster with curl/kubectl when the change is
   user-visible; unit tests alone are not acceptance. Clean up throwaway
   resources afterwards.
4. Long-lived services (control plane, port-forwards, MCP, operator) must be
   started detached with `nohup ... >/tmp/<name>.log 2>&1 &`, never with the
   shell tool's background mode: `opencode run` waits for tracked background
   jobs and hangs at the end of the iteration. Reuse a running service first.
5. Commit the loop (do not push unless it is a milestone).
6. Update docs/08-current-state.md with what shipped, the verification output,
   disk headroom, and the next candidate; keep it a handoff, not a diary.
7. Stop after this one loop. Do not start a second one.

You have about __MINUTES__ minutes. Finish and commit before the budget runs
out; if you cannot finish, stop at a clean boundary and leave the rest as the
next candidate instead of half-editing files.

If every candidate is blocked, edit no files: reply with the single line
NO_UNBLOCKED_CANDIDATES and stop. Check disk before large builds and build
binaries with scripts/build-watchdog.py using an explicit SSD target
(`STRATUS_TARGET_DIR=/Volumes/PortableSSD/stratus-release-target` or
`--target-dir ...`); `CARGO_TARGET_DIR` alone is not honored by the watchdog
and can fill `$TMPDIR`. Kill builds by exact PID after checking
`pgrep -x cargo`/`rustc`; never use `pkill -f <pattern>` — patterns such as
`scripts/build-watchdog.py` appear in this prompt and can kill the opencode
process itself.
PROMPT

# macOS has no GNU timeout; run the child in its own process group and kill it.
run_with_timeout() {
  RALPH_TIMEOUT="$1" python3 - "${@:2}" <<'PY'
import os, signal, subprocess, sys

timeout = int(os.environ["RALPH_TIMEOUT"])
proc = subprocess.Popen(sys.argv[1:], start_new_session=True)
try:
    sys.exit(proc.wait(timeout=timeout))
except subprocess.TimeoutExpired:
    print(f"ralph: iteration timed out after {timeout}s", file=sys.stderr)
    for sig in (signal.SIGTERM, signal.SIGKILL):
        try:
            os.killpg(proc.pid, sig)
            proc.wait(timeout=15)
            break
        except subprocess.TimeoutExpired:
            continue
        except ProcessLookupError:
            break
    sys.exit(124)
PY
}

# Match only a standalone sentinel in the agent's final message. docs/08 and
# this prompt mention NO_UNBLOCKED_CANDIDATES, so scanning the whole log for
# the substring would false-trigger on every iteration that reads docs/08.
has_no_unblocked_sentinel() {
  tail -n 20 "$1" | python3 -c '
import re, sys

lines = []
for raw in sys.stdin:
    line = re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", raw).strip().strip("`*_ ")
    if line:
        lines.append(line)
sys.exit(0 if "NO_UNBLOCKED_CANDIDATES" in lines[-5:] else 1)
'
}

completed=0
i=0
while :; do
  if [ "$max_iterations" -gt 0 ] && [ "$i" -ge "$max_iterations" ]; then
    break
  fi
  if [ -e .ralph-stop ]; then
    echo "ralph: .ralph-stop found; stopping before iteration $((i + 1))"
    break
  fi

  if [ "$deadline" -gt 0 ]; then
    remaining=$((deadline - $(date +%s)))
    if [ "$remaining" -le "$min_remaining" ]; then
      echo "ralph: deadline reached; not starting another iteration"
      break
    fi
  fi

  i=$((i + 1))
  timeout_seconds=$default_timeout
  minutes=$(((timeout_seconds + 59) / 60))
  prompt=${base_prompt//__MINUTES__/$minutes}
  before=$(git rev-parse HEAD)
  log="$log_dir/loop-$i.log"
  echo "ralph: iteration $i (timeout ${timeout_seconds}s)"

  set +e
  run_with_timeout "$timeout_seconds" "$opencode_bin" run --auto --agent "$agent" \
    --model "$model" --title "ralph loop $i" "$prompt" 2>&1 | tee "$log"
  status=${PIPESTATUS[0]}
  set -e

  after=$(git rev-parse HEAD)
  if [ "$status" -eq 124 ]; then
    echo "ralph: iteration $i timed out; inspect $log" >&2
    exit 124
  fi
  if [ "$status" -ne 0 ]; then
    echo "ralph: iteration $i exited $status; inspect $log" >&2
    exit "$status"
  fi
  if has_no_unblocked_sentinel "$log"; then
    if [ "$before" = "$after" ] && [ -z "$(git status --porcelain)" ]; then
      echo "ralph: no unblocked candidates; stopping cleanly"
      break
    fi
    echo "ralph: sentinel reported but HEAD or the tree changed; stopping (inspect $log)" >&2
    exit 1
  fi
  if [ "$before" = "$after" ]; then
    echo "ralph: iteration $i made no commit; stopping (inspect $log)" >&2
    exit 1
  fi
  completed=$((completed + 1))
  echo "ralph: $after $(git log -1 --format=%s)"
  if [ -n "$(git status --porcelain)" ]; then
    echo "ralph: iteration $i left a dirty tree; stopping" >&2
    git status --short >&2
    exit 1
  fi
done

if [ "${RALPH_PUSH:-0}" = "1" ] && [ "$completed" -gt 0 ]; then
  git push
fi

echo "ralph: done after $completed of $i started iteration(s); logs in $log_dir"
