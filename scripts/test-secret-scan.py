#!/usr/bin/env python3
"""Offline tests for scripts/secret-scan.py and scripts/release-artifacts.py.

Uses temporary repositories/fixtures only; run from the repository root or via
make ci.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCAN_SCRIPT = ROOT / "scripts" / "secret-scan.py"
RELEASE_SCRIPT = ROOT / "scripts" / "release-artifacts.py"
FAKE_STRATUS = "stratus_" + "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8S9t0"
FAKE_GITHUB = "ghp_" + "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8"


def load_module():
    spec = importlib.util.spec_from_file_location("secret_scan", SCAN_SCRIPT)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


scanner = load_module()


class SecretScanTests(unittest.TestCase):
    def test_scan_file_detects_rules(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            leak = root / "leak.txt"
            leak.write_text(
                "\n".join(
                    [
                        "token = " + FAKE_STRATUS,
                        "github = " + FAKE_GITHUB,
                        "aws = " + "AKIA" + "IOSFODNN7REALKEY",
                        "-----BEGIN " + "RSA PRIVATE KEY-----",
                        "DATABASE_PASSWORD=" + "Q9vX2mK7pL4sT8wZ3nR6yB4c",
                    ]
                )
                + "\n"
            )
            findings = scanner.scan_file(root, leak)
            rules = {finding["rule"] for finding in findings}
            self.assertIn("stratus-token", rules)
            self.assertIn("github-token", rules)
            self.assertIn("aws-access-key", rules)
            self.assertIn("private-key", rules)
            self.assertIn("generic-secret-assignment", rules)
            for finding in findings:
                self.assertEqual(finding["preview"], "[redacted]")

    def test_placeholders_and_fixtures_are_ignored(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            clean = root / "clean.txt"
            clean.write_text(
                "\n".join(
                    [
                        'access_key = "AKIAIOSFODNN7EXAMPLE"',
                        'password = "example-password-123456789"',
                        'secret_key = "changeme-secret-value-123456"',
                        'api_key = "ci-test-placeholder-key-12345"',
                    ]
                )
                + "\n"
            )
            self.assertEqual(scanner.scan_file(root, clean), [])

    def test_skipped_paths(self) -> None:
        self.assertTrue(scanner.skipped_path("Cargo.lock"))
        self.assertTrue(scanner.skipped_path("apps/control-plane/public/build/assets/app.js"))
        self.assertFalse(scanner.skipped_path("scripts/secret-scan.py"))

    def test_cli_writes_redacted_report_and_fails_on_findings(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            (root / "leak.txt").write_text("token = " + FAKE_STRATUS + "\n")
            output = root / "report.json"
            result = subprocess.run(
                [
                    sys.executable,
                    str(SCAN_SCRIPT),
                    "--root",
                    str(root),
                    "--path",
                    "leak.txt",
                    "--output",
                    str(output),
                ],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 1, result.stderr)
            report_text = output.read_text()
            self.assertNotIn(FAKE_STRATUS, report_text)
            report = json.loads(report_text)
            self.assertEqual(report["status"], "findings")
            self.assertEqual(report["finding_count"], 1)
            self.assertEqual(report["findings"][0]["path"], "leak.txt")
            self.assertEqual(report["findings"][0]["rule"], "stratus-token")

    def test_cli_clean_exit_zero(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            (root / "ok.txt").write_text("nothing sensitive here\n")
            output = root / "report.json"
            result = subprocess.run(
                [
                    sys.executable,
                    str(SCAN_SCRIPT),
                    "--root",
                    str(root),
                    "--path",
                    "ok.txt",
                    "--output",
                    str(output),
                ],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(output.read_text())
            self.assertEqual(report["status"], "clean")
            self.assertEqual(report["scanned_files"], 1)


class ReleaseArtifactsTests(unittest.TestCase):
    def test_release_package_contains_sbom_scan_manifest_and_bundle(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            chart = root / "stratus-9.9.9.tgz"
            chart.write_bytes(b"fake-chart-package")
            docs = root / "stratus-docs-9.9.9.tar.gz"
            docs.write_bytes(b"fake-docs-site")
            output = root / "dist" / "release"
            result = subprocess.run(
                [
                    sys.executable,
                    str(RELEASE_SCRIPT),
                    "--version",
                    "9.9.9",
                    "--output",
                    str(output),
                    "--artifact",
                    str(chart),
                    "--artifact",
                    str(docs),
                    "--bundle-name",
                    "stratus-9.9.9-release.tar.gz",
                ],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)

            for name in (
                "sbom.cdx.json",
                "secret-scan.json",
                "release-manifest.json",
                "SHA256SUMS",
                "stratus-9.9.9.tgz",
                "stratus-docs-9.9.9.tar.gz",
                "stratus-9.9.9-release.tar.gz",
            ):
                self.assertTrue((output / name).is_file(), name)

            manifest = json.loads((output / "release-manifest.json").read_text())
            self.assertEqual(manifest["version"], "9.9.9")
            self.assertEqual(manifest["secret_scan"]["status"], "clean")
            self.assertGreater(manifest["sbom"]["components"], 0)
            kinds = {entry["file"]: entry["kind"] for entry in manifest["artifacts"]}
            self.assertEqual(kinds["stratus-9.9.9.tgz"], "chart")
            self.assertEqual(kinds["stratus-docs-9.9.9.tar.gz"], "docs")
            self.assertEqual(kinds["sbom.cdx.json"], "metadata")
            self.assertEqual(kinds["secret-scan.json"], "metadata")

            sums = {}
            for line in (output / "SHA256SUMS").read_text().splitlines():
                digest, name = line.split("  ", 1)
                sums[name] = digest
            for entry in manifest["artifacts"]:
                path = output / entry["file"]
                actual = hashlib.sha256(path.read_bytes()).hexdigest()
                self.assertEqual(entry["sha256"], actual)
                self.assertEqual(entry["size"], path.stat().st_size)
                self.assertEqual(sums[entry["file"]], actual)
            self.assertIn("release-manifest.json", sums)

            with tarfile.open(output / "stratus-9.9.9-release.tar.gz") as archive:
                names = set(archive.getnames())
            self.assertEqual(
                names,
                {
                    "stratus-9.9.9.tgz",
                    "stratus-docs-9.9.9.tar.gz",
                    "sbom.cdx.json",
                    "secret-scan.json",
                    "release-manifest.json",
                    "SHA256SUMS",
                },
            )

    def test_release_manifest_records_pinned_release_metadata(self) -> None:
        digest = "sha256:" + "b" * 64
        commit = "c" * 40
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            chart = root / "stratus-9.9.9.tgz"
            chart.write_bytes(b"fake-chart-package")
            output = root / "dist" / "release"
            result = subprocess.run(
                [
                    sys.executable,
                    str(RELEASE_SCRIPT),
                    "--version",
                    "v9.9.9",
                    "--output",
                    str(output),
                    "--artifact",
                    str(chart),
                    "--tag",
                    "v9.9.9",
                    "--commit",
                    commit,
                    "--image",
                    f"control-plane=ghcr.io/flakolefluk/stratus/control-plane@{digest}",
                    "--chart",
                    f"ghcr.io/flakolefluk/stratus/charts/stratus@{digest}",
                    "--base-image",
                    f"rust=ghcr.io/flakolefluk/stratus/rust:1.100-bookworm@{digest}",
                ],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = json.loads((output / "release-manifest.json").read_text())
            self.assertEqual(manifest["version"], "9.9.9")
            release = manifest["release"]
            self.assertEqual(release["tag"], "v9.9.9")
            self.assertEqual(release["commit"], commit)
            self.assertEqual(
                release["images"]["control-plane"],
                {
                    "reference": f"ghcr.io/flakolefluk/stratus/control-plane@{digest}",
                    "digest": digest,
                },
            )
            self.assertEqual(
                release["chart"],
                {
                    "reference": f"ghcr.io/flakolefluk/stratus/charts/stratus@{digest}",
                    "digest": digest,
                },
            )
            self.assertEqual(
                release["base_images"]["rust"],
                {
                    "reference": f"ghcr.io/flakolefluk/stratus/rust:1.100-bookworm@{digest}",
                    "digest": digest,
                },
            )

            unpinned = subprocess.run(
                [
                    sys.executable,
                    str(RELEASE_SCRIPT),
                    "--version",
                    "9.9.9",
                    "--output",
                    str(output),
                    "--artifact",
                    str(chart),
                    "--image",
                    "control-plane=ghcr.io/flakolefluk/stratus/control-plane:latest",
                ],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(unpinned.returncode, 0)
            self.assertIn("must be pinned by digest", unpinned.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)
