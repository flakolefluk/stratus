#!/usr/bin/env python3
"""Verify that GitHub Actions references are pinned to full commit SHAs.

Every remote ``uses:`` entry in ``.github/workflows`` and local composite
actions must look like::

    uses: owner/repo@<40-hex-commit-sha> # <version-tag>

Local actions (``./path``) are allowed without a pin. The same action must
resolve to the same commit SHA and version comment everywhere it is used.
"""

import argparse
import pathlib
import re
import sys

USES_RE = re.compile(r"^\s*(?:-\s*)?uses:\s*(\S+)(?:\s+#\s*(.*?))?\s*$")
SHA_RE = re.compile(r"^[0-9a-f]{40}$")
WORKFLOW_GLOBS = (
    ".github/workflows/*.yml",
    ".github/workflows/*.yaml",
    ".github/actions/*/action.yml",
    ".github/actions/*/action.yaml",
)


def check(root: pathlib.Path) -> list[str]:
    files = sorted({p for pattern in WORKFLOW_GLOBS for p in root.glob(pattern)})
    if not files:
        return [f"no workflow files found under {root}"]

    errors: list[str] = []
    seen: dict[str, tuple[str, str, str]] = {}
    references = 0

    for path in files:
        rel = path.relative_to(root) if root in path.parents else path
        for lineno, line in enumerate(path.read_text().splitlines(), 1):
            if "uses:" not in line:
                continue
            match = USES_RE.match(line)
            if not match:
                errors.append(f"{rel}:{lineno}: could not parse uses line")
                continue
            ref, comment = match.group(1), (match.group(2) or "").strip()
            if ref.startswith("./"):
                continue
            references += 1
            if "@" not in ref:
                errors.append(f"{rel}:{lineno}: {ref} is missing @<full commit SHA>")
                continue
            action, sha = ref.rsplit("@", 1)
            if not SHA_RE.match(sha):
                errors.append(
                    f"{rel}:{lineno}: {action} must be pinned to a full 40-char lowercase "
                    f"commit SHA, got {sha!r}"
                )
                continue
            if not comment:
                errors.append(
                    f"{rel}:{lineno}: {action}@{sha} needs a trailing version comment "
                    f"(for example '# v7')"
                )
                continue
            previous = seen.get(action)
            if previous is not None and previous[1:] != (sha, comment):
                prev_path, prev_sha, prev_comment = previous
                errors.append(
                    f"{rel}:{lineno}: {action} is pinned to {sha} # {comment}, but "
                    f"{prev_path} uses {prev_sha} # {prev_comment}"
                )
                continue
            seen[action] = (str(rel), sha, comment)

    if errors:
        return errors
    print(f"action pins ok: {references} references ({len(seen)} actions) in {len(files)} files")
    return []


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root",
        type=pathlib.Path,
        default=pathlib.Path(__file__).resolve().parent.parent,
        help="repository root containing .github/workflows (default: repo root)",
    )
    args = parser.parse_args()
    errors = check(args.root.resolve())
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
