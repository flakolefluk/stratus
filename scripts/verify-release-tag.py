#!/usr/bin/env python3
"""Validate a release tag against the Helm chart version.

The release workflow runs on `v*` tags. A tag must be a semantic version
`vX.Y.Z` and match `version` in `deploy/helm/stratus/Chart.yaml`; on success
the version without the leading `v` is printed for workflow outputs.

Usage:
    python3 scripts/verify-release-tag.py --tag v0.1.0 \
        --chart deploy/helm/stratus/Chart.yaml
"""

import argparse
import pathlib
import re
import sys

TAG_RE = re.compile(r"^v(\d+\.\d+\.\d+)$")
CHART_VERSION_RE = re.compile(
    r'^version:\s*["\']?([^"\'\s#]+)["\']?\s*(?:#.*)?$', re.MULTILINE
)


def fail(message: str) -> None:
    print("error: {}".format(message), file=sys.stderr)
    raise SystemExit(1)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True, help="git tag, e.g. v0.1.0")
    parser.add_argument(
        "--chart",
        default="deploy/helm/stratus/Chart.yaml",
        help="path to the Helm chart Chart.yaml",
    )
    arguments = parser.parse_args()

    tag = arguments.tag.strip()
    match = TAG_RE.match(tag)
    if not match:
        fail(
            "release tag '{}' is not a semantic version vX.Y.Z".format(tag)
        )
    version = match.group(1)

    chart_path = pathlib.Path(arguments.chart)
    if not chart_path.is_file():
        fail("chart file not found: {}".format(chart_path))
    chart_match = CHART_VERSION_RE.search(chart_path.read_text())
    if not chart_match:
        fail("could not read version from {}".format(chart_path))
    chart_version = chart_match.group(1)
    if chart_version != version:
        fail(
            "tag {} does not match {} version {} (expected v{})".format(
                tag, chart_path, chart_version, chart_version
            )
        )

    print(version)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
