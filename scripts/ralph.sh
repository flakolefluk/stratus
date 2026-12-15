#!/usr/bin/env bash
# Run Stratus loops as fresh OpenCode sessions ("ralph" mode).
#
# Each iteration starts with an empty context, reads the handoff in
# docs/08-current-state.md, ships exactly one loop, commits, and exits.
# The repository is the only memory between iterations.
#
# Usage: scripts/ralph.sh [iterations] [timeout-seconds]
#
# Env:
#   RALPH_ITERATIONS  default 5
#   RALPH_TIMEOUT     per-iteration timeout in seconds, default 3600 (60 min)
#   RALPH_MODEL       default opencode-go/deepseek-v4.1-flash
#   RALPH_AGENT       default build
#   RALPH_OPENCODE    opencode binary/command, default opencode
#   RALPH_PUSH        set to 1 to push after the last successful iteration
set -euo pipefail

repo_root=$(git rev-parse --show-toplevel)
cd "$repo_root"

iterations=${1:-${RALPH_ITERATIONS:-5}}
timeout_seconds=${2:-${RALPH_TIMEOUT:-3600}}
model=${RALPH_MODEL:-opencode-go/deepseek-v4.1-flash}
agent=${RALPH_AGENT:-build}
opencode_bin=${RALPH_OPENCODE:-opencode}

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

log_dir="${TMPDIR:-/tmp}/stratus-ralph-$(date +%Y%m%d-%H%M%S)"
mkdir -p "$log_dir"
echo "ralph: $iterations iteration(s), ${timeout_seconds}s each, logs in $log_dir"

read -r -d '' prompt <<'PROMPT' || true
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
4. Commit the loop (do not push unless it is a milestone).
5. Update docs/08-current-state.md with what shipped, the verification output,
   disk headroom, and the next candidate; keep it a handoff, not a diary.
6. Stop after this one loop. Do not start a second one.

If every candidate is blocked, append a "no unblocked candidates" note to
docs/08-current-state.md and stop without committing. Reuse one
CARGO_TARGET_DIR, check disk before large builds, and build binaries with
scripts/build-watchdog.py.
PROMPT

# macOS has no GNU timeout; run the child in its own process group and kill it.
run_with_timeout() {
  RALPH_TIMEOUT="$timeout_seconds" python3 - "$@" <<'PY'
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

for ((i = 1; i <= iterations; i++)); do
  if [ -e .ralph-stop ]; then
    echo "ralph: .ralph-stop found; stopping before iteration $i"
    break
  fi

  before=$(git rev-parse HEAD)
  log="$log_dir/loop-$i.log"
  echo "ralph: iteration $i/$iterations (timeout ${timeout_seconds}s)"

  set +e
  run_with_timeout "$opencode_bin" run --auto --agent "$agent" --model "$model" \
    --title "ralph loop $i" "$prompt" 2>&1 | tee "$log"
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
  if [ "$before" = "$after" ]; then
    echo "ralph: iteration $i made no commit; stopping (inspect $log)" >&2
    exit 1
  fi
  echo "ralph: $after $(git log -1 --format=%s)"
  if [ -n "$(git status --porcelain)" ]; then
    echo "ralph: iteration $i left a dirty tree; stopping" >&2
    git status --short >&2
    exit 1
  fi
done

if [ "${RALPH_PUSH:-0}" = "1" ]; then
  git push
fi

echo "ralph: done; logs in $log_dir"
