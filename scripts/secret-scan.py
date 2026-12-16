#!/usr/bin/env python3
"""Scan repository files for committed secrets and emit a JSON report.

The scan is dependency-free and deterministic: it reads tracked files (or the
paths passed with `--path`) line by line, applies fixed high-signal rules plus
a placeholder-filtered generic assignment rule, and writes a report with
redacted previews only. Exit status is non-zero when any finding is present so
CI and release packaging fail closed.

Usage:
    python3 scripts/secret-scan.py [--output dist/secret-scan.json] [--path FILE ...]
"""

import argparse
import json
import pathlib
import re
import subprocess
import sys
from datetime import datetime, timezone

ROOT = pathlib.Path(__file__).resolve().parent.parent
VERSION = "1.0"
MAX_BYTES = 2 * 1024 * 1024

SKIP_DIRS = {".git", "node_modules", "target", "dist", "backups"}
SKIP_PREFIXES = (
    "apps/control-plane/public/build/",
)
SKIP_NAMES = {"Cargo.lock", "go.sum", "package-lock.json", "pnpm-lock.yaml", "yarn.lock"}

RULES = [
    ("private-key", re.compile(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----")),
    ("stratus-token", re.compile(r"\bstratus_[A-Za-z0-9]{32,}\b")),
    ("aws-access-key", re.compile(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b")),
    (
        "github-token",
        re.compile(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36,}\b|\bgithub_pat_[A-Za-z0-9_]{40,}\b"),
    ),
    ("slack-token", re.compile(r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b")),
    ("openai-key", re.compile(r"\bsk-(?:proj-|ant-)?[A-Za-z0-9_-]{32,}\b")),
    ("google-api-key", re.compile(r"\bAIza[0-9A-Za-z_-]{35}\b")),
    ("jwt", re.compile(r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b")),
]

GENERIC_ASSIGNMENT = re.compile(
    r"""(?i)\b[A-Za-z0-9_-]*(?:private[_-]?key|secret[_-]?key|access[_-]?key|api[_-]?key|auth[_-]?token|client[_-]?secret|password|passwd|secret)\b"""
    r"""\s*[:=]\s*["']?([A-Za-z0-9+/=_.-]{24,})["']?"""
)

# Deliberately public test fixtures: an RSA key for SAML signature fixtures.
ALLOWED = {
    ("apps/control-plane/tests/fixtures/saml-idp-key.pem", "private-key"),
}

PLACEHOLDER_HINTS = (
    "example",
    "test",
    "sample",
    "placeholder",
    "changeme",
    "change-me",
    "redacted",
    "dummy",
    "fake",
    "your-",
    "your_",
    "not-a-",
    "not_a_",
    "ci-test",
    "stratus-install",
    "todo",
)


def is_placeholder(value: str) -> bool:
    lowered = value.lower()
    return any(hint in lowered for hint in PLACEHOLDER_HINTS)


def looks_like_secret(value: str) -> bool:
    if is_placeholder(value):
        return False
    if len(set(value)) < 6:
        return False
    classes = sum(
        [
            any(char.islower() for char in value),
            any(char.isupper() for char in value),
            any(char.isdigit() for char in value),
        ]
    )
    if classes < 2:
        return False
    return any(char.isdigit() for char in value)


def skipped_path(relative: str) -> bool:
    if pathlib.PurePosixPath(relative).name in SKIP_NAMES:
        return True
    if any(relative.startswith(prefix) for prefix in SKIP_PREFIXES):
        return True
    return any(part in SKIP_DIRS for part in pathlib.PurePosixPath(relative).parts)


def tracked_files(root: pathlib.Path) -> list[pathlib.Path]:
    try:
        result = subprocess.run(
            ["git", "-C", str(root), "ls-files", "-z"],
            check=True,
            capture_output=True,
        )
        entries = [entry for entry in result.stdout.decode("utf-8", "ignore").split("\0") if entry]
        return [root / entry for entry in entries]
    except (OSError, subprocess.CalledProcessError):
        pass
    files = []
    for path in root.rglob("*"):
        if not path.is_file():
            continue
        relative = path.relative_to(root).as_posix()
        if skipped_path(relative):
            continue
        files.append(path)
    return sorted(files)


def expand_paths(root: pathlib.Path, raw_paths: list[str]) -> list[pathlib.Path]:
    files = []
    for raw in raw_paths:
        path = pathlib.Path(raw)
        if not path.is_absolute():
            path = root / path
        if path.is_dir():
            for child in sorted(path.rglob("*")):
                if child.is_file():
                    files.append(child)
        elif path.is_file():
            files.append(path)
        else:
            raise SystemExit("path not found: {}".format(raw))
    return files


def scan_file(root: pathlib.Path, path: pathlib.Path) -> list[dict]:
    try:
        relative = path.resolve().relative_to(root.resolve()).as_posix()
    except ValueError:
        relative = path.name
    if skipped_path(relative):
        return []
    try:
        if path.stat().st_size > MAX_BYTES:
            return []
        data = path.read_bytes()
    except OSError:
        return []
    if b"\0" in data[:4096]:
        return []
    text = data.decode("utf-8", "ignore")

    findings = []
    for number, line in enumerate(text.splitlines(), start=1):
        for rule, pattern in RULES:
            for match in pattern.finditer(line):
                if is_placeholder(match.group(0)) or (relative, rule) in ALLOWED:
                    continue
                findings.append(
                    {
                        "path": relative,
                        "line": number,
                        "rule": rule,
                        "preview": "[redacted]",
                        "length": len(match.group(0)),
                    }
                )
        for match in GENERIC_ASSIGNMENT.finditer(line):
            value = match.group(1)
            if looks_like_secret(value) and (relative, "generic-secret-assignment") not in ALLOWED:
                findings.append(
                    {
                        "path": relative,
                        "line": number,
                        "rule": "generic-secret-assignment",
                        "preview": "[redacted]",
                        "length": len(value),
                    }
                )
    return findings


def build_report(findings: list[dict], scanned: int) -> dict:
    return {
        "schema": 1,
        "tool": {"name": "scripts/secret-scan.py", "version": VERSION},
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "status": "clean" if not findings else "findings",
        "scanned_files": scanned,
        "finding_count": len(findings),
        "findings": findings,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", default=str(ROOT), help="repository root to scan (default: repo)")
    parser.add_argument("--output", default="dist/secret-scan.json")
    parser.add_argument(
        "--path",
        action="append",
        default=[],
        help="scan only this file or directory (repeatable; default: git tracked files)",
    )
    arguments = parser.parse_args()

    root = pathlib.Path(arguments.root).resolve()
    files = expand_paths(root, arguments.path) if arguments.path else tracked_files(root)
    seen = set()
    findings = []
    scanned = 0
    for path in files:
        relative = path.resolve().as_posix()
        if relative in seen:
            continue
        seen.add(relative)
        if skipped_path(path.relative_to(root).as_posix() if path.resolve().is_relative_to(root) else path.name):
            continue
        scanned += 1
        findings.extend(scan_file(root, path))

    report = build_report(findings, scanned)
    output = pathlib.Path(arguments.output)
    if not output.is_absolute():
        output = root / output
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(report, indent=2) + "\n")

    try:
        shown = output.relative_to(root).as_posix()
    except ValueError:
        shown = str(output)
    if findings:
        print(
            "wrote {}: {} finding(s) in {} scanned file(s)".format(shown, len(findings), scanned),
            file=sys.stderr,
        )
        for finding in findings[:20]:
            print(
                "  {}:{} {}".format(finding["path"], finding["line"], finding["rule"]),
                file=sys.stderr,
            )
        if len(findings) > 20:
            print("  ... and {} more".format(len(findings) - 20), file=sys.stderr)
        return 1
    print("wrote {}: clean ({} files scanned)".format(shown, scanned))
    return 0


if __name__ == "__main__":
    sys.exit(main())
