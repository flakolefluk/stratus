#!/usr/bin/env python3
"""Attach SBOM, secret-scan, manifest, and checksums to release artifacts.

Generates the CycloneDX SBOM (`scripts/sbom.py`) and the secret-scan report
(`scripts/secret-scan.py`), copies any release artifacts (chart package,
provider archives) into the output directory, writes `release-manifest.json`
and `SHA256SUMS`, and optionally bundles everything into a tarball. Any
secret-scan finding aborts packaging.

Usage:
    python3 scripts/release-artifacts.py --version 0.1.0 --output dist \
        --artifact dist/stratus-0.1.0.tgz

Release runs add pinned image, chart, base-image, commit, and tag metadata:

    python3 scripts/release-artifacts.py --version 0.1.0 --output dist \
        --artifact dist/stratus-0.1.0.tgz \
        --tag v0.1.0 --commit <40-hex> \
        --image control-plane=ghcr.io/.../control-plane@sha256:<digest> \
        --chart ghcr.io/.../charts/stratus@sha256:<digest> \
        --base-image rust=ghcr.io/.../rust:1.100-bookworm@sha256:<digest>
"""

import argparse
import hashlib
import json
import pathlib
import re
import shutil
import subprocess
import sys
import tarfile
from datetime import datetime, timezone

ROOT = pathlib.Path(__file__).resolve().parent.parent
VERSION = "1.0"
SHA256_RE = re.compile(r"^sha256:[0-9a-f]{64}$")
COMMIT_RE = re.compile(r"^[0-9a-f]{40}$")


def pinned_reference(spec: str, label: str) -> dict:
    if "@" not in spec:
        raise SystemExit("{} must be pinned by digest: {}".format(label, spec))
    name, digest = spec.rsplit("@", 1)
    if not name or not SHA256_RE.match(digest):
        raise SystemExit("{} must be <reference>@sha256:<64 hex>: {}".format(label, spec))
    return {"reference": spec, "digest": digest}


def named_pinned_references(raw: list[str], label: str) -> dict:
    entries = {}
    for entry in raw:
        if "=" not in entry:
            raise SystemExit("{} must be NAME=REFERENCE@sha256:<digest>: {}".format(label, entry))
        name, spec = entry.split("=", 1)
        name = name.strip()
        if not name:
            raise SystemExit("{} has an empty name: {}".format(label, entry))
        entries[name] = pinned_reference(spec.strip(), "{} {}".format(label, name))
    return entries


def sha256(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def collect_artifacts(output: pathlib.Path, raw: list[str]) -> list[pathlib.Path]:
    files = []
    for entry in raw:
        path = pathlib.Path(entry)
        if not path.is_absolute():
            path = pathlib.Path.cwd() / path
        if path.is_dir():
            files.extend(child for child in sorted(path.iterdir()) if child.is_file())
        elif path.is_file():
            files.append(path)
        else:
            raise SystemExit("artifact not found: {}".format(entry))
    copied = []
    for source in files:
        target = output / source.name
        if source.resolve() != target.resolve():
            if target.exists():
                raise SystemExit("artifact name collision: {}".format(source.name))
            shutil.copy2(source, target)
        if target not in copied:
            copied.append(target)
    return copied


def artifact_kind(name: str) -> str:
    if name.endswith(".tgz") or name.endswith(".tar.gz"):
        if "-docs-" in name:
            return "docs"
        return "chart" if name.startswith("stratus-") and "release" not in name else "bundle"
    if name.endswith(".zip"):
        return "provider"
    if name.endswith(".json"):
        return "metadata"
    return "checksums"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--output", default="dist")
    parser.add_argument("--artifact", action="append", default=[], help="file or directory to include")
    parser.add_argument("--bundle-name", default="", help="optional release tarball name")
    parser.add_argument("--no-bundle", action="store_true")
    parser.add_argument("--tag", default="", help="release git tag, e.g. v0.1.0")
    parser.add_argument("--commit", default="", help="release commit SHA (40 hex)")
    parser.add_argument(
        "--image",
        action="append",
        default=[],
        metavar="NAME=REFERENCE@DIGEST",
        help="publish-pinned runtime image reference",
    )
    parser.add_argument(
        "--chart",
        default="",
        metavar="REFERENCE@DIGEST",
        help="publish-pinned Helm chart reference",
    )
    parser.add_argument(
        "--base-image",
        action="append",
        default=[],
        metavar="NAME=REFERENCE@DIGEST",
        help="publish-pinned base image reference",
    )
    arguments = parser.parse_args()

    version = arguments.version.lstrip("v")
    if arguments.commit and not COMMIT_RE.match(arguments.commit):
        raise SystemExit("--commit must be a 40-character lowercase hex SHA")
    images = named_pinned_references(arguments.image, "--image")
    base_images = named_pinned_references(arguments.base_image, "--base-image")
    chart = pinned_reference(arguments.chart, "--chart") if arguments.chart else None
    output = pathlib.Path(arguments.output)
    if not output.is_absolute():
        output = pathlib.Path.cwd() / output
    output.mkdir(parents=True, exist_ok=True)

    sbom_path = output / "sbom.cdx.json"
    scan_path = output / "secret-scan.json"

    subprocess.run(
        [sys.executable, str(ROOT / "scripts" / "sbom.py"), "--check", "--output", str(sbom_path)],
        cwd=ROOT,
        check=True,
    )
    scan = subprocess.run(
        [sys.executable, str(ROOT / "scripts" / "secret-scan.py"), "--output", str(scan_path)],
        cwd=ROOT,
    )
    if scan.returncode != 0:
        print("error: secret scan reported findings; release packaging stopped", file=sys.stderr)
        return scan.returncode

    sbom = json.loads(sbom_path.read_text())
    scan_report = json.loads(scan_path.read_text())
    if scan_report.get("status") != "clean":
        print("error: secret scan status is not clean", file=sys.stderr)
        return 1

    artifacts = collect_artifacts(output, arguments.artifact)
    entries = []
    for path in artifacts + [sbom_path, scan_path]:
        entries.append(
            {
                "file": path.name,
                "kind": artifact_kind(path.name),
                "size": path.stat().st_size,
                "sha256": sha256(path),
            }
        )
    entries.sort(key=lambda entry: entry["file"])

    manifest = {
        "schema": 1,
        "tool": {"name": "scripts/release-artifacts.py", "version": VERSION},
        "version": version,
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "sbom": {
            "file": sbom_path.name,
            "components": len(sbom.get("components", [])),
            "spec_version": sbom.get("specVersion"),
        },
        "secret_scan": {
            "file": scan_path.name,
            "status": scan_report.get("status"),
            "scanned_files": scan_report.get("scanned_files"),
            "finding_count": scan_report.get("finding_count"),
        },
        "artifacts": entries,
    }
    release = {}
    if arguments.tag:
        release["tag"] = arguments.tag
    if arguments.commit:
        release["commit"] = arguments.commit
    if images:
        release["images"] = images
    if chart is not None:
        release["chart"] = chart
    if base_images:
        release["base_images"] = base_images
    if release:
        manifest["release"] = release
    manifest_path = output / "release-manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")

    sums_path = output / "SHA256SUMS"
    lines = [
        "{}  {}".format(sha256(path), path.name)
        for path in sorted(artifacts + [sbom_path, scan_path, manifest_path], key=lambda item: item.name)
    ]
    sums_path.write_text("\n".join(lines) + "\n")

    bundled = artifacts + [sbom_path, scan_path, manifest_path, sums_path]
    if not arguments.no_bundle:
        bundle_name = arguments.bundle_name or "stratus-{}-release.tar.gz".format(version)
        bundle_path = output / bundle_name
        with tarfile.open(bundle_path, "w:gz") as archive:
            for path in sorted(bundled, key=lambda item: item.name):
                archive.add(path, arcname=path.name)
        print(
            "wrote {} ({} files, {} bytes)".format(
                bundle_path.name, len(bundled), bundle_path.stat().st_size
            )
        )

    print(
        "release manifest: version {} ({} artifacts, SBOM {} components, secret scan clean over {} files)".format(
            version,
            len(entries),
            manifest["sbom"]["components"],
            manifest["secret_scan"]["scanned_files"],
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
