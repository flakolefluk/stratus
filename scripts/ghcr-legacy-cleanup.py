#!/usr/bin/env python3
"""Plan or delete legacy GHCR package versions for Stratus.

Before the pre-release tag policy, main builds published ``0.1.0`` and short
``sha-*`` tags on runtime images, and ``charts/stratus:0.1.0`` on the chart.
This tool lists package versions through the GitHub Packages REST API,
classifies tags, prints a plan by default, and only deletes versions when run
with ``apply --confirm-delete-legacy``.

Runtime cleanup protection rules:
- Base-image packages (``stratus/rust``, ``stratus/php``) are never queried.
- ``main``, full 40-char ``sha-*`` tags, untagged versions, and unknown tags
  are always protected.
- A semantic version tag is protected when a matching ``vX.Y.Z`` git tag
  exists (release tags are discovered from ``git tag -l 'v*'`` unless
  ``--release-tag`` is passed).
- A package version is deleted only when every tag on it is a legacy tag; a
  version that also carries a protected tag (for example ``main``) is kept.

``plan-base`` / ``apply-base`` retire superseded Debian bookworm base-image
tags after the move to trixie. Only ``stratus/rust`` and ``stratus/php`` are
queried, and only versions whose every tag is an explicit bookworm allowlist
tag (``X.Y-bookworm``, ``X.Y-{fpm,octane}-bookworm``, or
``buildcache-*-bookworm-{amd64,arm64}``) are removable; current trixie tags,
shared buildcache tags, signatures/attestations, untagged versions, and
unknown tags are kept.

Usage:
    python3 scripts/ghcr-legacy-cleanup.py plan
    python3 scripts/ghcr-legacy-cleanup.py apply --confirm-delete-legacy
    python3 scripts/ghcr-legacy-cleanup.py plan-base
    python3 scripts/ghcr-legacy-cleanup.py apply-base --confirm-retire-bookworm-base-tags
"""

import argparse
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request

OWNER = "flakolefluk"
RUNTIME_PACKAGES = (
    "stratus/control-plane",
    "stratus/operator",
    "stratus/gateway",
    "stratus/wake-proxy",
    "stratus/mcp",
)
CHART_PACKAGE = "stratus/charts/stratus"
TARGET_PACKAGES = RUNTIME_PACKAGES + (CHART_PACKAGE,)
BASE_IMAGE_PACKAGES = ("stratus/rust", "stratus/php")
PROTECTED_PACKAGES = BASE_IMAGE_PACKAGES
DEFAULT_LEGACY_VERSIONS = ("0.1.0",)
FULL_SHA_RE = re.compile(r"^sha-[0-9a-f]{40}$")
SHORT_SHA_RE = re.compile(r"^sha-[0-9a-f]{1,39}$")
SEMVER_RE = re.compile(r"^\d+\.\d+\.\d+$")
RELEASE_TAG_RE = re.compile(r"^v(\d+\.\d+\.\d+)$")
STALE_BOOKWORM_TAG_RE = re.compile(
    r"^(?:\d+\.\d+(?:\.\d+)?(?:-(?:fpm|octane))?-bookworm|"
    r"buildcache-.+-bookworm-(?:amd64|arm64))$"
)
LINK_NEXT_RE = re.compile(r'<([^>]+)>\s*;\s*rel="next"')
PER_PAGE = 100
MAX_PAGES = 100


def fail(message, code=1):
    print("error: {}".format(message), file=sys.stderr)
    raise SystemExit(code)


def discover_release_versions(explicit_tags):
    if explicit_tags:
        tags = list(explicit_tags)
    else:
        try:
            result = subprocess.run(
                ["git", "tag", "-l", "v*"],
                text=True,
                capture_output=True,
                check=True,
            )
        except (OSError, subprocess.CalledProcessError) as error:
            fail(
                "could not discover git tags ({}); pass --release-tag explicitly".format(error)
            )
        tags = result.stdout.splitlines()
    versions = set()
    for tag in tags:
        tag = tag.strip()
        if not tag:
            continue
        match = RELEASE_TAG_RE.match(tag)
        if not match:
            fail("unexpected release tag {!r}; expected vX.Y.Z".format(tag))
        versions.add(match.group(1))
    return versions


def legacy_versions_from_args(values):
    versions = []
    for value in values or DEFAULT_LEGACY_VERSIONS:
        if not SEMVER_RE.match(value):
            fail("legacy version {!r} must be X.Y.Z".format(value))
        if value not in versions:
            versions.append(value)
    return set(versions)


def classify_tags(tags, legacy_versions, release_versions):
    """Return (legacy_tags, protected_tags) for one package version."""
    legacy = []
    protected = []
    for tag in tags:
        if tag in ("main", "master") or FULL_SHA_RE.match(tag):
            protected.append(tag)
        elif SHORT_SHA_RE.match(tag):
            legacy.append(tag)
        elif tag in legacy_versions and tag not in release_versions:
            legacy.append(tag)
        elif SEMVER_RE.match(tag) and tag in release_versions:
            protected.append(tag)
        else:
            protected.append(tag)
    return legacy, protected


def classify_stale_base_tags(tags):
    """Return (stale_tags, protected_tags) for one base-image package version."""
    stale = []
    protected = []
    for tag in tags:
        if STALE_BOOKWORM_TAG_RE.match(tag):
            stale.append(tag)
        else:
            protected.append(tag)
    return stale, protected


def request_json(url, token, method="GET"):
    request = urllib.request.Request(
        url,
        method=method,
        headers={
            "Accept": "application/vnd.github+json",
            "Authorization": "Bearer {}".format(token),
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "stratus-ghcr-legacy-cleanup",
        },
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return response.status, response.headers, response.read()
    except urllib.error.HTTPError as error:
        body = error.read().decode("utf-8", "replace")[:300]
        fail("GitHub API {} {} returned {}: {}".format(method, url, error.code, body))
    except urllib.error.URLError as error:
        fail("GitHub API {} {} failed: {}".format(method, url, error.reason))


def api_base(args):
    return args.api_url.rstrip("/")


def package_versions(args, token, package):
    encoded = urllib.parse.quote(package, safe="")
    if args.owner_type == "org":
        prefix = "{}/orgs/{}/packages/container/{}/versions".format(
            api_base(args), urllib.parse.quote(args.owner, safe=""), encoded
        )
    else:
        prefix = "{}/users/{}/packages/container/{}/versions".format(
            api_base(args), urllib.parse.quote(args.owner, safe=""), encoded
        )
    url = "{}?per_page={}&page=1".format(prefix, PER_PAGE)
    versions = []
    seen_ids = set()
    for _ in range(MAX_PAGES):
        _, headers, body = request_json(url, token)
        try:
            page = json.loads(body.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            fail("GitHub API returned invalid JSON for {}: {}".format(package, error))
        if not isinstance(page, list):
            fail("GitHub API returned a non-list for {} versions".format(package))
        for entry in page:
            if not isinstance(entry, dict) or not isinstance(entry.get("id"), int):
                fail("GitHub API returned a malformed version entry for {}".format(package))
            version_id = entry["id"]
            if version_id in seen_ids:
                fail("duplicate package version id {} for {}".format(version_id, package))
            seen_ids.add(version_id)
            metadata = entry.get("metadata") or {}
            container = metadata.get("container") if isinstance(metadata, dict) else None
            tags = container.get("tags") if isinstance(container, dict) else None
            if not isinstance(tags, list):
                tags = []
            clean_tags = []
            for tag in tags:
                if not isinstance(tag, str):
                    fail("malformed tag on version {} in {}".format(version_id, package))
                clean_tags.append(tag)
            versions.append({"id": version_id, "tags": clean_tags})
        next_url = None
        link = headers.get("Link")
        if link:
            match = LINK_NEXT_RE.search(link)
            if match:
                next_url = urllib.parse.urljoin(url, match.group(1))
        if next_url:
            url = next_url
            continue
        if len(page) < PER_PAGE:
            break
        page_number = int(urllib.parse.parse_qs(urllib.parse.urlsplit(url).query).get("page", ["1"])[0])
        url = "{}?per_page={}&page={}".format(prefix, PER_PAGE, page_number + 1)
    else:
        fail("too many pages listing {} versions".format(package))
    return versions


def delete_version(args, token, package, version_id):
    encoded = urllib.parse.quote(package, safe="")
    if args.owner_type == "org":
        url = "{}/orgs/{}/packages/container/{}/versions/{}".format(
            api_base(args),
            urllib.parse.quote(args.owner, safe=""),
            encoded,
            version_id,
        )
    else:
        url = "{}/users/{}/packages/container/{}/versions/{}".format(
            api_base(args),
            urllib.parse.quote(args.owner, safe=""),
            encoded,
            version_id,
        )
    status, _, _ = request_json(url, token, method="DELETE")
    if status not in (200, 204):
        fail(
            "unexpected status {} deleting {} version {}".format(
                status, package, version_id
            )
        )


def build_plan(args, token, legacy_versions, release_versions):
    return build_package_plan(
        args,
        token,
        TARGET_PACKAGES,
        lambda tags: classify_tags(tags, legacy_versions, release_versions),
    )


def build_base_plan(args, token):
    return build_package_plan(args, token, BASE_IMAGE_PACKAGES, classify_stale_base_tags)


def build_package_plan(args, token, packages, classify):
    plan = []
    total = 0
    for package in packages:
        versions = package_versions(args, token, package)
        entries = []
        for version in versions:
            total += 1
            legacy, protected = classify(version["tags"])
            removable = bool(legacy) and not protected
            entries.append(
                {
                    "id": version["id"],
                    "tags": version["tags"],
                    "legacy": legacy,
                    "protected": protected,
                    "removable": removable,
                }
            )
        plan.append((package, entries))
    return plan, total


def print_plan(plan, total, release_versions):
    deletions = 0
    for package, entries in plan:
        print("{}:".format(package))
        if not entries:
            print("  (no versions)")
            continue
        for entry in entries:
            tags = ", ".join(entry["tags"]) if entry["tags"] else "(untagged)"
            if entry["removable"]:
                deletions += 1
                print(
                    "  delete {}: legacy tags: {} (all tags removable)".format(
                        entry["id"], tags
                    )
                )
            else:
                reasons = []
                if entry["protected"]:
                    reasons.append("protected tags: " + ", ".join(entry["protected"]))
                if not entry["tags"]:
                    reasons.append("untagged")
                if not reasons:
                    reasons.append("no legacy tags")
                print("  keep {}: {} ({})".format(entry["id"], tags, "; ".join(reasons)))
    print(
        "protected packages (never queried or deleted): {}".format(
            ", ".join(PROTECTED_PACKAGES)
        )
    )
    if release_versions:
        print(
            "release tags protected: {}".format(
                ", ".join("v" + version for version in sorted(release_versions))
            )
        )
    else:
        print("release tags protected: none (no vX.Y.Z git tags found)")
    print(
        "plan: {} versions to delete, {} kept (dry run; run apply --confirm-delete-legacy to delete)".format(
            deletions, total - deletions
        )
    )
    return deletions


def print_base_plan(plan, total):
    deletions = 0
    for package, entries in plan:
        print("{}:".format(package))
        if not entries:
            print("  (no versions)")
            continue
        for entry in entries:
            tags = ", ".join(entry["tags"]) if entry["tags"] else "(untagged)"
            if entry["removable"]:
                deletions += 1
                print(
                    "  delete {}: superseded bookworm tags: {} (all tags removable)".format(
                        entry["id"], tags
                    )
                )
            else:
                reasons = []
                if entry["protected"]:
                    reasons.append("protected tags: " + ", ".join(entry["protected"]))
                if not entry["tags"]:
                    reasons.append("untagged")
                if not reasons:
                    reasons.append("no superseded bookworm tags")
                print("  keep {}: {} ({})".format(entry["id"], tags, "; ".join(reasons)))
    print(
        "retired allowlist: -bookworm base tags and "
        "buildcache-*-bookworm-{amd64,arm64} tags only"
    )
    print(
        "base plan: {} versions to delete, {} kept (dry run; run apply-base "
        "--confirm-retire-bookworm-base-tags to delete)".format(deletions, total - deletions)
    )
    return deletions


def add_connection_arguments(parser):
    parser.add_argument("--owner", default=OWNER, help="package owner (default: %(default)s)")
    parser.add_argument(
        "--owner-type",
        choices=("user", "org"),
        default="user",
        help="GitHub owner type (default: %(default)s)",
    )
    parser.add_argument(
        "--api-url",
        default="https://api.github.com",
        help="GitHub API base URL (default: %(default)s)",
    )
    parser.add_argument(
        "--token",
        default=os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN") or "",
        help="GitHub token with packages read/write scope (default: GH_TOKEN or GITHUB_TOKEN)",
    )


def add_common_arguments(parser):
    add_connection_arguments(parser)
    parser.add_argument(
        "--release-tag",
        action="append",
        default=[],
        metavar="vX.Y.Z",
        help="release tag to protect (repeatable; default: discover local git v* tags)",
    )
    parser.add_argument(
        "--legacy-version",
        action="append",
        default=[],
        metavar="X.Y.Z",
        help="pre-policy version tag to remove unless released (default: 0.1.0)",
    )


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    subparsers = parser.add_subparsers(dest="command", required=True)
    plan_parser = subparsers.add_parser("plan", help="read-only cleanup plan")
    add_common_arguments(plan_parser)
    apply_parser = subparsers.add_parser("apply", help="delete planned legacy versions")
    add_common_arguments(apply_parser)
    apply_parser.add_argument(
        "--confirm-delete-legacy",
        action="store_true",
        help="required acknowledgement before deleting package versions",
    )
    plan_base_parser = subparsers.add_parser(
        "plan-base", help="read-only plan for superseded bookworm base-image tags"
    )
    add_connection_arguments(plan_base_parser)
    apply_base_parser = subparsers.add_parser(
        "apply-base", help="delete superseded bookworm base-image versions"
    )
    add_connection_arguments(apply_base_parser)
    apply_base_parser.add_argument(
        "--confirm-retire-bookworm-base-tags",
        action="store_true",
        help="required acknowledgement before deleting base-image package versions",
    )
    args = parser.parse_args(argv)

    if args.command == "apply" and not args.confirm_delete_legacy:
        fail(
            "refusing to delete without --confirm-delete-legacy (run plan first)",
            code=2,
        )
    if args.command == "apply-base" and not args.confirm_retire_bookworm_base_tags:
        fail(
            "refusing to delete without --confirm-retire-bookworm-base-tags "
            "(run plan-base first)",
            code=2,
        )
    token = args.token.strip()
    if not token:
        fail("missing GitHub token (set GH_TOKEN/GITHUB_TOKEN or pass --token)", code=2)

    if args.command in ("plan-base", "apply-base"):
        plan, total = build_base_plan(args, token)
        if args.command == "plan-base":
            print_base_plan(plan, total)
            return 0
        deletes = 0
        for package, entries in plan:
            for entry in entries:
                if not entry["removable"]:
                    continue
                delete_version(args, token, package, entry["id"])
                tags = ", ".join(entry["tags"])
                print("deleted {} version {} tags: {}".format(package, entry["id"], tags))
                deletes += 1
        print(
            "base apply: deleted {} versions across {} packages; {} versions kept".format(
                deletes, len(BASE_IMAGE_PACKAGES), total - deletes
            )
        )
        return 0

    release_versions = discover_release_versions(args.release_tag)
    legacy_versions = legacy_versions_from_args(args.legacy_version)
    if release_versions & legacy_versions:
        print(
            "note: released versions are protected: {}".format(
                ", ".join(sorted(release_versions & legacy_versions))
            )
        )

    plan, total = build_plan(args, token, legacy_versions, release_versions)
    if args.command == "plan":
        print_plan(plan, total, release_versions)
        return 0

    deletes = 0
    for package, entries in plan:
        for entry in entries:
            if not entry["removable"]:
                continue
            delete_version(args, token, package, entry["id"])
            tags = ", ".join(entry["tags"])
            print("deleted {} version {} tags: {}".format(package, entry["id"], tags))
            deletes += 1
    print(
        "apply: deleted {} versions across {} packages; {} versions kept".format(
            deletes, len(TARGET_PACKAGES), total - deletes
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
