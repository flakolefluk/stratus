#!/usr/bin/env python3
"""Build Terraform registry release artifacts for the Stratus provider.

Produces, for each target platform:

- `terraform-provider-stratus_<version>_<os>_<arch>.zip` with the binary at the
  archive root, named `terraform-provider-stratus_v<version>`
- `terraform-provider-stratus_<version>_SHA256SUMS`
- `terraform-provider-stratus_<version>_manifest.json` for the Terraform
  Registry, with `h1:` hashes computed the way `dirhash.HashZip` does it

Usage:
    python3 scripts/provider-release.py --version 0.1.0
    python3 scripts/provider-release.py --version 0.1.0 --platforms darwin_arm64
"""

import argparse
import base64
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
PACKAGE = ROOT / "packages" / "terraform-provider"
NAME = "terraform-provider-stratus"
DEFAULT_PLATFORMS = ["darwin_arm64", "darwin_amd64", "linux_arm64", "linux_amd64"]


def binary_name(version: str) -> str:
    return "{}_v{}".format(NAME, version)


def build(version: str, platform: str, workdir: pathlib.Path) -> pathlib.Path:
    goos, goarch = platform.split("_", 1)
    output = workdir / binary_name(version)
    env = dict(os.environ, CGO_ENABLED="0", GOOS=goos, GOARCH=goarch)
    subprocess.run(
        [
            "go",
            "build",
            "-trimpath",
            "-ldflags",
            "-s -w -X main.version={}".format(version),
            "-o",
            str(output),
            ".",
        ],
        cwd=PACKAGE,
        env=env,
        check=True,
    )
    return output


def package(version: str, platform: str, binary: pathlib.Path, output: pathlib.Path) -> pathlib.Path:
    archive = output / "{}_{}_{}.zip".format(NAME, version, platform)
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as bundle:
        bundle.write(binary, binary_name(version))
    return archive


def dirhash(archive: pathlib.Path) -> str:
    """Hash like golang.org/x/mod/sumdb/dirhash.HashZip (the `h1:` format)."""
    digest = hashlib.sha256()
    with zipfile.ZipFile(archive) as bundle:
        for name in sorted(bundle.namelist()):
            file_hash = hashlib.sha256(bundle.read(name)).hexdigest()
            digest.update("{:s}  {:s}\n".format(file_hash, name).encode())
    return "h1:" + base64.b64encode(digest.digest()).decode()


def sha256(archive: pathlib.Path) -> str:
    digest = hashlib.sha256()
    digest.update(archive.read_bytes())
    return digest.hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True, help="semantic version without the v prefix")
    parser.add_argument(
        "--platforms",
        default=",".join(DEFAULT_PLATFORMS),
        help="comma-separated <os>_<arch> targets (default: all)",
    )
    parser.add_argument("--output", default="dist/provider", help="output directory")
    arguments = parser.parse_args()

    version = arguments.version.lstrip("v")
    platforms = [platform.strip() for platform in arguments.platforms.split(",") if platform.strip()]
    output = pathlib.Path(arguments.output)
    if not output.is_absolute():
        output = pathlib.Path.cwd() / output
    output.mkdir(parents=True, exist_ok=True)
    workdir = output / "build"
    workdir.mkdir(exist_ok=True)

    checksums = []
    archives = {}
    for platform in platforms:
        binary = build(version, platform, workdir)
        final = package(version, platform, binary, output)
        checksums.append("{}  {}".format(sha256(final), final.name))
        archives[platform] = {
            "url": final.name,
            "hashes": [dirhash(final)],
        }
        print("built {}".format(final.name))

    sums = output / "{}_{}_SHA256SUMS".format(NAME, version)
    sums.write_text("\n".join(checksums) + "\n")

    manifest = {
        "version": 1,
        "metadata": {"protocol_versions": ["6.0"]},
        "archives": archives,
    }
    manifest_path = output / "{}_{}_manifest.json".format(NAME, version)
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")

    # The build directory holds per-platform binaries and is not published.
    for leftover in workdir.iterdir():
        leftover.unlink()
    workdir.rmdir()

    print("wrote {} and {}".format(sums.name, manifest_path.name))
    return 0


if __name__ == "__main__":
    sys.exit(main())
