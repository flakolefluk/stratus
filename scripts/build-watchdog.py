#!/usr/bin/env python3
"""Run a cargo build with a watchdog, disk preflight, and stale-lock cleanup.

Long builds used to sit behind a stale cargo lock after a disk-full link
failure, leaving the agent waiting for hours. This wrapper:

- frees disposable caches when free space is below a threshold,
- clears a target lock when no cargo process is running,
- kills the whole process group if the build exceeds the timeout,
- prints elapsed time, exit status, and free space.

Usage:
    python3 scripts/build-watchdog.py -- cargo build --release \
        --manifest-path apps/control-plane/Cargo.toml

Set STRATUS_TARGET_DIR to reuse one target across loops (recommended). The
default is <temp>/opencode/stratus-target.
"""

from __future__ import annotations

import argparse
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

GIB = 1024**3
MIN_FREE = 6 * GIB
CACHE_LIMIT = 4 * GIB


def free_bytes(path: str = "/") -> int:
    return shutil.disk_usage(path).free


def cargo_running() -> bool:
    # Match the executable name, not the shell command line (which would match
    # this wrapper's own parent command).
    for name in ("cargo", "rustc"):
        result = subprocess.run(["pgrep", "-x", name], capture_output=True, text=True)
        if result.stdout.strip():
            return True
    return False


def directory_size(path: Path) -> int:
    result = subprocess.run(["du", "-sk", str(path)], capture_output=True, text=True)
    if result.returncode != 0:
        return 0
    return int(result.stdout.split()[0]) * 1024


def clean_disposable(verbose: bool) -> None:
    """Remove build artifacts nobody is using: old loop targets and Siren's cache."""
    tmp = Path(tempfile.gettempdir()) / "opencode"
    for target in sorted(tmp.glob("loop*-target")):
        if verbose:
            print(f"[watchdog] removing old target {target}", flush=True)
        shutil.rmtree(target, ignore_errors=True)

    cache = Path.home() / ".cargo" / "build"
    if cache.exists() and not cargo_running():
        size = directory_size(cache)
        if size > CACHE_LIMIT:
            if verbose:
                print(f"[watchdog] removing {size / GIB:.1f} GiB cargo cache {cache}", flush=True)
            shutil.rmtree(cache, ignore_errors=True)


def clear_stale_lock(target: Path, verbose: bool) -> None:
    lock = target / ".cargo-lock"
    if lock.exists() and not cargo_running():
        if verbose:
            print(f"[watchdog] clearing stale target lock {lock} (no cargo process)", flush=True)
        try:
            lock.unlink()
        except OSError as error:
            print(f"[watchdog] could not remove {lock}: {error}", file=sys.stderr)


def diagnostics(target: Path) -> None:
    print("\n[watchdog] timeout diagnostics", flush=True)
    print(f"[watchdog] free: {free_bytes() / GIB:.1f} GiB", flush=True)
    print(f"[watchdog] target: {target} exists={target.exists()}", flush=True)
    lock = target / ".cargo-lock"
    print(f"[watchdog] lock: {lock} exists={lock.exists()}", flush=True)
    subprocess.run(["pgrep", "-fl", "cargo"], check=False)
    subprocess.run(["pgrep", "-fl", "rustc"], check=False)
    try:
        subprocess.run(["lsof", str(lock)], check=False)
    except FileNotFoundError:
        pass


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--timeout", type=int, default=1800, help="seconds before killing the build (default 1800)")
    parser.add_argument("--target-dir", default=os.environ.get("STRATUS_TARGET_DIR"), help="CARGO_TARGET_DIR to use")
    parser.add_argument("--no-clean", action="store_true", help="skip the disk preflight")
    parser.add_argument("command", nargs=argparse.REMAINDER, help="command to run (after --)")
    args = parser.parse_args()

    command = args.command
    if command and command[0] == "--":
        command = command[1:]
    if not command:
        parser.error("pass the command after --")

    target = Path(args.target_dir or (Path(tempfile.gettempdir()) / "opencode" / "stratus-target"))
    target.mkdir(parents=True, exist_ok=True)

    if not args.no_clean:
        if free_bytes() < MIN_FREE:
            print(f"[watchdog] free {free_bytes() / GIB:.1f} GiB < {MIN_FREE / GIB:.0f} GiB; cleaning", flush=True)
            clean_disposable(verbose=True)
        else:
            clean_disposable(verbose=False)
        clear_stale_lock(target, verbose=True)

    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(target)
    started = time.monotonic()
    print(f"[watchdog] {' '.join(command)}", flush=True)
    print(f"[watchdog] target={target} free={free_bytes() / GIB:.1f} GiB timeout={args.timeout}s", flush=True)

    process = subprocess.Popen(command, env=env, start_new_session=True)
    try:
        status = process.wait(timeout=args.timeout)
    except subprocess.TimeoutExpired:
        print(f"[watchdog] build exceeded {args.timeout}s; killing process group", file=sys.stderr, flush=True)
        try:
            os.killpg(os.getpgid(process.pid), signal.SIGTERM)
            time.sleep(3)
            os.killpg(os.getpgid(process.pid), signal.SIGKILL)
        except ProcessLookupError:
            pass
        diagnostics(target)
        return 124

    elapsed = time.monotonic() - started
    print(f"[watchdog] exit={status} elapsed={elapsed:.1f}s free={free_bytes() / GIB:.1f} GiB", flush=True)
    return status


if __name__ == "__main__":
    sys.exit(main())
