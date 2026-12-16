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
"""

import argparse
import hashlib
import json
import pathlib
import shutil
import subprocess
import sys
import tarfile
from datetime import datetime, timezone

ROOT = pathlib.Path(__file__).resolve().parent.parent
VERSION = "1.0"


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
    arguments = parser.parse_args()

    version = arguments.version.lstrip("v")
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
