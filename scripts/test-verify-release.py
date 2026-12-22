#!/usr/bin/env python3
"""Offline tests for scripts/verify-release.py.

Builds synthetic release bundles in temporary directories (plus one bundle
produced by scripts/release-artifacts.py for format compatibility) and checks
that the verifier accepts valid releases and rejects tampered manifests,
checksums, artifacts, and bundle members.
"""

from __future__ import annotations

import hashlib
import io
import json
import pathlib
import subprocess
import sys
import tarfile
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "verify-release.py"
ARTIFACTS_SCRIPT = ROOT / "scripts" / "release-artifacts.py"
REGISTRY = "ghcr.io/flakolefluk/stratus"
MANIFEST = "release-manifest.json"
SUMS = "SHA256SUMS"
SBOM = "sbom.cdx.json"
SCAN = "secret-scan.json"
COMMIT = "a" * 40
RUNTIME_IMAGES = ("control-plane", "operator", "gateway", "wake-proxy", "mcp")
BASE_SUFFIXES = {
    "rust": "rust:1.100-trixie",
    "php-8.5-fpm": "php:8.5-fpm-trixie",
    "php-8.5-octane": "php:8.5-octane-trixie",
    "php-8.6-fpm": "php:8.6-fpm-trixie",
    "php-8.6-octane": "php:8.6-octane-trixie",
    "go": "go:1.27-trixie",
}


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def digest(character: str) -> str:
    return "sha256:" + character * 64


def pinned(character: str, suffix: str) -> dict:
    value = digest(character)
    return {"reference": f"{REGISTRY}/{suffix}@{value}", "digest": value}


def build_release(root: pathlib.Path, *, version: str = "0.1.0", tag: str = "v0.1.0", commit: str = COMMIT, bundle: bool = True) -> pathlib.Path:
    chart_name = f"stratus-{version}.tgz"
    docs_name = f"stratus-docs-{version}.tar.gz"
    payload = {
        chart_name: ("chart", b"fake-chart"),
        docs_name: ("docs", b"fake-docs"),
        SBOM: (
            "metadata",
            json.dumps(
                {
                    "bomFormat": "CycloneDX",
                    "specVersion": "1.5",
                    "components": [{"name": "alpha"}, {"name": "beta"}],
                }
            ).encode()
            + b"\n",
        ),
        SCAN: (
            "metadata",
            json.dumps(
                {
                    "status": "clean",
                    "scanned_files": 5,
                    "finding_count": 0,
                    "findings": [],
                }
            ).encode()
            + b"\n",
        ),
    }
    entries = [
        {"file": name, "kind": kind, "size": len(data), "sha256": sha(data)}
        for name, (kind, data) in sorted(payload.items())
    ]
    manifest = {
        "schema": 1,
        "tool": {"name": "scripts/release-artifacts.py", "version": "1.0"},
        "version": version,
        "generated_at": "2026-12-18T00:00:00Z",
        "sbom": {"file": SBOM, "components": 2, "spec_version": "1.5"},
        "secret_scan": {
            "file": SCAN,
            "status": "clean",
            "scanned_files": 5,
            "finding_count": 0,
        },
        "artifacts": entries,
        "release": {
            "tag": tag,
            "commit": commit,
            "images": {
                name: pinned(str(index + 1), name)
                for index, name in enumerate(RUNTIME_IMAGES)
            },
            "chart": pinned("5", "charts/stratus"),
            "base_images": {
                name: pinned("6789ab"[index], suffix)
                for index, (name, suffix) in enumerate(BASE_SUFFIXES.items())
            },
        },
    }
    files = {name: data for name, (kind, data) in payload.items()}
    files[MANIFEST] = (json.dumps(manifest, indent=2) + "\n").encode()
    files[SUMS] = (
        "\n".join(f"{sha(data)}  {name}" for name, data in sorted(files.items())) + "\n"
    ).encode()
    for name, data in files.items():
        (root / name).write_bytes(data)
    if bundle:
        write_bundle(root / f"stratus-{version}-release.tar.gz", files)
    return root


def write_bundle(path: pathlib.Path, files: dict[str, bytes], extra: list[tuple] | None = None) -> None:
    with tarfile.open(path, "w:gz") as archive:
        for name in sorted(files):
            data = files[name]
            info = tarfile.TarInfo(name)
            info.size = len(data)
            archive.addfile(info, io.BytesIO(data))
        for name, data, kind in extra or []:
            info = tarfile.TarInfo(name)
            info.type = kind
            if kind == tarfile.SYMTYPE:
                info.linkname = "/etc/passwd"
            else:
                info.size = len(data)
            archive.addfile(info, io.BytesIO(data))


def read_bundle(path: pathlib.Path) -> dict[str, bytes]:
    with tarfile.open(path, "r:gz") as archive:
        return {member.name: archive.extractfile(member).read() for member in archive.getmembers()}


def run_verifier(*args: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args],
        capture_output=True,
        text=True,
        timeout=60,
    )


class VerifyReleaseTests(unittest.TestCase):
    def mutate_manifest(self, root: pathlib.Path, mutate) -> None:
        manifest = json.loads((root / MANIFEST).read_text())
        mutate(manifest)
        (root / MANIFEST).write_text(json.dumps(manifest, indent=2) + "\n")
        files = {
            path.name: path.read_bytes()
            for path in root.iterdir()
            if path.is_file() and path.name not in (SUMS,) and not path.name.endswith(".tar.gz")
        }
        (root / SUMS).write_text(
            "\n".join(f"{sha(data)}  {name}" for name, data in sorted(files.items())) + "\n"
        )

    def test_valid_directory_and_bundle(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = build_release(pathlib.Path(raw))
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(
                "verified release v0.1.0: manifest, SHA256SUMS, and bundle validated",
                result.stdout,
            )
            self.assertIn("tag v0.1.0 commit " + COMMIT, result.stdout)
            self.assertIn("bundle stratus-0.1.0-release.tar.gz (6 files)", result.stdout)
            self.assertIn("SBOM 2 components; secret scan clean over 5 files", result.stdout)
            self.assertIn("chart " + digest("5"), result.stdout)
            self.assertIn("control-plane " + digest("1"), result.stdout)

            bundle = root / "stratus-0.1.0-release.tar.gz"
            result = run_verifier(
                "--expect-version",
                "0.1.0",
                "--expect-tag",
                "v0.1.0",
                "--expect-commit",
                COMMIT,
                str(bundle),
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("manifest, SHA256SUMS, and bundle validated", result.stdout)

            bundle.unlink()
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("manifest and SHA256SUMS validated", result.stdout)
            self.assertIn("bundle stratus-0.1.0-release.tar.gz not present", result.stdout)

    def test_expect_mismatches(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = build_release(pathlib.Path(raw))
            for flag, value in (
                ("--expect-version", "0.2.0"),
                ("--expect-tag", "v0.2.0"),
                ("--expect-commit", "b" * 40),
            ):
                result = run_verifier(flag, value, str(root))
                self.assertEqual(result.returncode, 1, flag)
                self.assertIn("does not match expected", result.stderr)

    def test_tampered_artifact_and_sums(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = build_release(pathlib.Path(raw))
            chart = root / "stratus-0.1.0.tgz"
            original = chart.read_bytes()
            chart.write_bytes(b"fake-charX")
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 1)
            self.assertIn("sha256 mismatch for stratus-0.1.0.tgz", result.stderr)
            chart.write_bytes(original)

            sums = root / SUMS
            original_sums = sums.read_text()
            lines = original_sums.splitlines()
            sums.write_text("\n".join(lines[1:]) + "\n")
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 1)
            self.assertIn("SHA256SUMS is missing entries", result.stderr)

            chart_digest = sha(original)
            sums.write_text(original_sums.replace(chart_digest, "0" * 64))
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 1)
            self.assertIn("SHA256SUMS mismatch for stratus-0.1.0.tgz", result.stderr)

            sums.write_text(original_sums)
            (root / "extra.txt").write_text("x")
            sums.write_text(original_sums + f"{sha(b'x')}  extra.txt\n")
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 1)
            self.assertIn("SHA256SUMS has unexpected entries: extra.txt", result.stderr)

            sums.unlink()
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 1)
            self.assertIn("SHA256SUMS is missing", result.stderr)

    def test_bad_directory_contents(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = build_release(pathlib.Path(raw))
            (root / "stray.txt").write_text("not part of the release")
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 1)
            self.assertIn("unexpected files: stray.txt", result.stderr)

        with tempfile.TemporaryDirectory() as raw:
            root = build_release(pathlib.Path(raw))
            (root / MANIFEST).unlink()
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 1)
            self.assertIn("release manifest is missing", result.stderr)

        result = run_verifier("/nonexistent/release")
        self.assertEqual(result.returncode, 1)
        self.assertIn("release path not found", result.stderr)

    def test_manifest_semantics(self) -> None:
        cases = [
            (
                "short commit",
                lambda m: m["release"].__setitem__("commit", "abc"),
                "40-character lowercase hex",
            ),
            (
                "non-semver tag",
                lambda m: m["release"].__setitem__("tag", "0.1.0"),
                "not vX.Y.Z",
            ),
            (
                "tag/version mismatch",
                lambda m: m["release"].__setitem__("tag", "v0.2.0"),
                "does not match tag",
            ),
            (
                "unpinned image reference",
                lambda m: m["release"]["images"]["control-plane"].__setitem__(
                    "reference", f"{REGISTRY}/control-plane:latest"
                ),
                "must be <repository>@<digest>",
            ),
            (
                "tagged image reference",
                lambda m: m["release"]["images"]["operator"].__setitem__(
                    "reference",
                    f"{REGISTRY}/operator:0.1.0@{m['release']['images']['operator']['digest']}",
                ),
                "pinned by digest, not tagged",
            ),
            (
                "reference digest mismatch",
                lambda m: m["release"]["images"]["gateway"].__setitem__(
                    "digest", digest("f")
                ),
                "reference digest does not match",
            ),
            (
                "missing runtime image",
                lambda m: m["release"]["images"].pop("wake-proxy"),
                "images must be exactly",
            ),
            (
                "wrong chart repository",
                lambda m: m["release"]["chart"].__setitem__(
                    "reference",
                    f"{REGISTRY}/stratus@{m['release']['chart']['digest']}",
                ),
                "should end with /charts/stratus",
            ),
            (
                "wrong base image tag",
                lambda m: m["release"]["base_images"]["php-8.5-fpm"].__setitem__(
                    "reference",
                    f"{REGISTRY}/php:8.5-trixie@{m['release']['base_images']['php-8.5-fpm']['digest']}",
                ),
                "should end with /php:8.5-fpm-trixie",
            ),
            (
                "dirty secret scan",
                lambda m: m["secret_scan"].__setitem__("status", "findings"),
                "secret-scan status is not clean",
            ),
            (
                "scan findings",
                lambda m: m["secret_scan"].__setitem__("finding_count", 1),
                "finding_count is not zero",
            ),
            (
                "sbom component count",
                lambda m: m["sbom"].__setitem__("components", 99),
                "SBOM component count does not match",
            ),
            (
                "scan file count",
                lambda m: m["secret_scan"].__setitem__("scanned_files", 99),
                "scanned_files does not match",
            ),
            (
                "unsupported schema",
                lambda m: m.__setitem__("schema", 2),
                "unsupported release manifest schema",
            ),
            (
                "wrong tool",
                lambda m: m["tool"].__setitem__("name", "other"),
                "not produced by scripts/release-artifacts.py",
            ),
            (
                "missing chart artifact",
                lambda m: m.__setitem__(
                    "artifacts",
                    [entry for entry in m["artifacts"] if entry["kind"] != "chart"],
                ),
                "missing chart artifact",
            ),
            (
                "reserved artifact name",
                lambda m: m["artifacts"].append(
                    {
                        "file": MANIFEST,
                        "kind": "metadata",
                        "size": 1,
                        "sha256": sha(b"x"),
                    }
                ),
                "reserved file name",
            ),
            (
                "duplicate artifact",
                lambda m: m["artifacts"].append(dict(m["artifacts"][0])),
                "duplicate artifact",
            ),
            (
                "artifact size",
                lambda m: m["artifacts"][0].__setitem__("size", 999),
                "size mismatch",
            ),
        ]
        for name, mutate, message in cases:
            with self.subTest(case=name):
                with tempfile.TemporaryDirectory() as raw:
                    root = build_release(pathlib.Path(raw))
                    self.mutate_manifest(root, mutate)
                    result = run_verifier(str(root))
                    self.assertEqual(result.returncode, 1, result.stdout)
                    self.assertIn(message, result.stderr)

    def test_sbom_and_scan_content(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = build_release(pathlib.Path(raw))
            data = (root / SBOM).read_text().replace('"1.5"', '"1.6"').encode()
            (root / SBOM).write_bytes(data)
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 1)
            self.assertIn("sha256 mismatch for sbom.cdx.json", result.stderr)

    def test_bundle_integrity(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = build_release(pathlib.Path(raw), bundle=False)
            bundle = root / "stratus-0.1.0-release.tar.gz"
            files = {
                path.name: path.read_bytes()
                for path in root.iterdir()
                if path.is_file()
            }

            write_bundle(bundle, files, extra=[("../escape", b"evil", tarfile.REGTYPE)])
            result = run_verifier(str(bundle))
            self.assertEqual(result.returncode, 1)
            self.assertIn("unsafe file name", result.stderr)

            write_bundle(bundle, files, extra=[("/absolute", b"evil", tarfile.REGTYPE)])
            result = run_verifier(str(bundle))
            self.assertEqual(result.returncode, 1)
            self.assertIn("unsafe file name", result.stderr)

            write_bundle(bundle, files, extra=[("link", b"", tarfile.SYMTYPE)])
            result = run_verifier(str(bundle))
            self.assertEqual(result.returncode, 1)
            self.assertIn("is not a regular file", result.stderr)

            write_bundle(bundle, files, extra=[("extra.txt", b"x", tarfile.REGTYPE)])
            result = run_verifier(str(bundle))
            self.assertEqual(result.returncode, 1)
            self.assertIn("release bundle has unexpected files: extra.txt", result.stderr)

            missing = {name: data for name, data in files.items() if name != SBOM}
            write_bundle(bundle, missing)
            result = run_verifier(str(bundle))
            self.assertEqual(result.returncode, 1)
            self.assertIn("manifest artifact is missing from the release: sbom.cdx.json", result.stderr)

            tampered = dict(files)
            tampered["stratus-0.1.0.tgz"] = b"tampered!!"
            write_bundle(bundle, tampered)
            result = run_verifier(str(bundle))
            self.assertEqual(result.returncode, 1)
            self.assertIn("sha256 mismatch for stratus-0.1.0.tgz", result.stderr)

            write_bundle(bundle, files)
            renamed = root / "renamed.tar.gz"
            bundle.rename(renamed)
            result = run_verifier(str(renamed))
            self.assertEqual(result.returncode, 1)
            self.assertIn("bundle filename renamed.tar.gz", result.stderr)
            renamed.unlink()

            bad = root / "stratus-0.1.0-release.tar.gz"
            bad.write_bytes(b"not a gzip archive")
            result = run_verifier(str(bad))
            self.assertEqual(result.returncode, 1)
            self.assertIn("could not read", result.stderr)

    def test_stale_directory_bundle(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = build_release(pathlib.Path(raw))
            bundle = root / "stratus-0.1.0-release.tar.gz"
            files = read_bundle(bundle)
            files.pop(SCAN)
            write_bundle(bundle, files)
            result = run_verifier(str(root))
            self.assertEqual(result.returncode, 1)
            self.assertIn("stratus-0.1.0-release.tar.gz is missing files: secret-scan.json", result.stderr)

    def test_real_release_artifacts_output(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            base = pathlib.Path(raw)
            artifacts = base / "artifacts"
            artifacts.mkdir()
            (artifacts / "stratus-0.1.0.tgz").write_bytes(b"chart-package")
            (artifacts / "stratus-docs-0.1.0.tar.gz").write_bytes(b"docs-package")
            output = base / "release"
            command = [
                sys.executable,
                str(ARTIFACTS_SCRIPT),
                "--version",
                "0.1.0",
                "--output",
                str(output),
                "--artifact",
                str(artifacts / "stratus-0.1.0.tgz"),
                "--artifact",
                str(artifacts / "stratus-docs-0.1.0.tar.gz"),
                "--tag",
                "v0.1.0",
                "--commit",
                "b" * 40,
                "--chart",
                f"{REGISTRY}/charts/stratus@{digest('5')}",
            ]
            for index, name in enumerate(RUNTIME_IMAGES):
                command += ["--image", f"{name}={REGISTRY}/{name}@{digest(str(index + 1))}"]
            for index, (name, suffix) in enumerate(BASE_SUFFIXES.items()):
                command += [
                    "--base-image",
                    f"{name}={REGISTRY}/{suffix}@{digest('6789ab'[index])}",
                ]
            built = subprocess.run(
                command, cwd=ROOT, capture_output=True, text=True, timeout=120
            )
            self.assertEqual(built.returncode, 0, built.stderr)

            bundle = output / "stratus-0.1.0-release.tar.gz"
            for target in (output, bundle):
                result = run_verifier(
                    "--expect-version",
                    "0.1.0",
                    "--expect-tag",
                    "v0.1.0",
                    "--expect-commit",
                    "b" * 40,
                    str(target),
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("manifest, SHA256SUMS, and bundle validated", result.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
