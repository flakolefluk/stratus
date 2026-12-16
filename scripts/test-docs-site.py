#!/usr/bin/env python3
"""Offline tests for scripts/docs-site.py.

Builds temporary documentation trees only; run from the repository root or via
make ci / make docs-check.
"""

from __future__ import annotations

import json
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "docs-site.py"


def write_fixture(root: Path, version: str = "0.1.0") -> None:
    (root / "docs" / "adr").mkdir(parents=True, exist_ok=True)
    (root / "docs" / "01-intro.md").write_text(
        "# Introduction\n\n"
        "See [the guide](02-guide.md#setup) and [the decision](adr/0001-choice.md).\n\n"
        "## Source map\n\n"
        "| Column | Meaning |\n| --- | --- |\n| `a` | **bold** |\n\n"
        "```sh\necho [not a link](missing.md)\n```\n\n"
        "- first\n  - nested [top](../README.md)\n- second\n\n"
        "> quoted paragraph\n"
    )
    (root / "docs" / "02-guide.md").write_text(
        "# Guide\n\n## Setup\n\nRun `make test` and read [intro](01-intro.md).\n"
    )
    (root / "docs" / "adr" / "0001-choice.md").write_text(
        "# ADR 0001: Choice\n\nBack to [guide](../01-intro.md).\n"
    )
    (root / "README.md").write_text(
        "# Project\n\nRead [the intro](docs/01-intro.md) and [the change log](CHANGELOG.md).\n"
    )
    (root / "CHANGELOG.md").write_text(
        "# Changelog\n\n## 2026-12-15\n\n- Shipped the docs site.\n"
    )


def run_site(*arguments: str, cwd: Path | None = None) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(SCRIPT), *arguments],
        cwd=str(cwd or ROOT),
        capture_output=True,
        text=True,
    )


class DocsSiteTests(unittest.TestCase):
    def test_build_renders_pages_nav_and_changelog(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw) / "repo"
            write_fixture(root)
            output = Path(raw) / "docs-out"
            result = run_site(
                "--root",
                str(root),
                "--version",
                "0.1.0",
                "--output",
                str(output),
                "--commit",
                "abc123",
                "--date",
                "2026-12-15",
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            site = output / "0.1.0"
            for name in ("index.html", "01-intro.html", "02-guide.html", "readme.html", "changelog.html", "adr/0001-choice.html"):
                self.assertTrue((site / name).is_file(), name)

            intro = (site / "01-intro.html").read_text()
            self.assertIn('href="02-guide.html#setup"', intro)
            self.assertIn('href="adr/0001-choice.html"', intro)
            self.assertIn('id="source-map"', intro)
            self.assertIn("<table>", intro)
            self.assertIn('<code class="language-sh">', intro)
            self.assertIn("not a link", intro)
            self.assertNotIn('href="missing.md"', intro)
            self.assertIn("<ul>", intro)
            self.assertIn("<blockquote>", intro)

            adr = (site / "adr" / "0001-choice.html").read_text()
            self.assertIn('href="../01-intro.html"', adr)
            self.assertIn('href="../changelog.html"', adr)
            self.assertIn('href="../index.html"', adr)

            changelog = (site / "changelog.html").read_text()
            self.assertIn("Release v0.1.0", changelog)
            self.assertIn("Shipped the docs site.", changelog)
            self.assertIn("per-release changelog", changelog)

            versions = json.loads((output / "versions.json").read_text())
            self.assertEqual(versions["latest"], "0.1.0")
            self.assertEqual(versions["versions"][0]["path"], "0.1.0/")
            self.assertEqual(versions["versions"][0]["pages"], 5)
            manifest = json.loads((site / "site-manifest.json").read_text())
            self.assertEqual(manifest["pages"], 5)
            self.assertEqual(manifest["missing_links"], [])
            self.assertEqual(manifest["commit"], "abc123")

    def test_builds_and_archive_are_deterministic(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            base = Path(raw)
            root = base / "repo"
            write_fixture(root)
            first = base / "one"
            second = base / "two"
            for output, archive in ((first, base / "one.tar.gz"), (second, base / "two.tar.gz")):
                result = run_site(
                    "--root",
                    str(root),
                    "--version",
                    "0.2.0",
                    "--output",
                    str(output),
                    "--archive",
                    str(archive),
                    "--commit",
                    "deadbeef",
                    "--date",
                    "2026-12-15",
                )
                self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual((base / "one.tar.gz").read_bytes(), (base / "two.tar.gz").read_bytes())
            with tarfile.open(base / "one.tar.gz") as archive:
                names = sorted(archive.getnames())
                self.assertIn("versions.json", names)
                self.assertIn("index.html", names)
                self.assertIn("0.2.0/index.html", names)
                self.assertIn("0.2.0/changelog.html", names)
                self.assertIn("0.2.0/site-manifest.json", names)
                for member in archive.getmembers():
                    self.assertEqual(member.mtime, 0)
                    self.assertEqual(member.uid, 0)
                    self.assertEqual(member.gid, 0)

    def test_check_reports_broken_links_and_passes_clean_tree(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw) / "repo"
            write_fixture(root)
            result = run_site("--root", str(root), "--version", "0.1.0", "--check")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("deterministic", result.stdout)
            self.assertIn("5 pages", result.stdout)

            (root / "docs" / "02-guide.md").write_text(
                "# Guide\n\nBroken [missing](99-nope.md).\n"
            )
            broken = run_site("--root", str(root), "--version", "0.1.0", "--check")
            self.assertNotEqual(broken.returncode, 0)
            self.assertIn("unresolved documentation link 99-nope.md", broken.stderr)

    def test_broken_anchor_fails_check(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw) / "repo"
            write_fixture(root)
            (root / "docs" / "02-guide.md").write_text(
                "# Guide\n\nBroken [anchor](01-intro.md#not-a-heading).\n"
            )
            result = run_site("--root", str(root), "--version", "0.1.0", "--check")
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("broken anchor", result.stderr)

    def test_versions_index_merges_releases(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw) / "repo"
            write_fixture(root)
            output = Path(raw) / "docs-out"
            for version in ("0.1.0", "0.2.0", "0.1.0"):
                result = run_site(
                    "--root",
                    str(root),
                    "--version",
                    version,
                    "--output",
                    str(output),
                    "--commit",
                    "abc123",
                    "--date",
                    "2026-12-15",
                )
                self.assertEqual(result.returncode, 0, result.stderr)
            versions = json.loads((output / "versions.json").read_text())
            self.assertEqual(versions["latest"], "0.2.0")
            self.assertEqual([item["version"] for item in versions["versions"]], ["0.2.0", "0.1.0"])
            index = (output / "index.html").read_text()
            self.assertIn('href="0.2.0/index.html"', index)
            self.assertIn('href="0.1.0/changelog.html"', index)


if __name__ == "__main__":
    unittest.main(verbosity=2)
