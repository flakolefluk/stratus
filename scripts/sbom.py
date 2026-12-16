#!/usr/bin/env python3
"""Generate a CycloneDX 1.5 SBOM from every Cargo.lock and go.sum in the repo.

Each Rust workspace (the root, every app, service, and the shared crates) has
its own lockfile, so the SBOM merges them and de-duplicates exact
name/version pairs. Go modules come from the provider's `go.sum` (the h1 hash
is a base64 SHA-256 of the module zip, converted to hex for CycloneDX). The
output is a standard CycloneDX JSON document that scanners and registry
attestations can consume.

Usage:
    python3 scripts/sbom.py [--output dist/sbom.cdx.json] [--check]
"""

import argparse
import base64
import json
import pathlib
import sys
from datetime import datetime, timezone

ROOT = pathlib.Path(__file__).resolve().parent.parent
SKIP_DIRS = {"target", "node_modules", ".git", "dist", "public"}
LOCK_NAMES = {"Cargo.lock"}


def lockfiles() -> list[pathlib.Path]:
    found = []
    for path in ROOT.rglob("Cargo.lock"):
        if path.name not in LOCK_NAMES:
            continue
        if any(part in SKIP_DIRS for part in path.relative_to(ROOT).parts):
            continue
        found.append(path)
    return sorted(found)


def parse_lock(path: pathlib.Path) -> list[dict]:
    """Parse [[package]] blocks without a TOML dependency (Python 3.9 safe)."""
    packages = []
    current = None
    for raw in path.read_text().splitlines():
        line = raw.strip()
        if line == "[[package]]":
            if current:
                packages.append(current)
            current = {}
            continue
        if current is None or not line or line.startswith("#"):
            continue
        if line.startswith("[") and line != "[[package]]":
            # A new table (for example [metadata]) ends the package list.
            if current:
                packages.append(current)
                current = None
            continue
        if " = " not in line:
            continue
        key, value = line.split(" = ", 1)
        if key in {"name", "version", "source", "checksum"} and value.startswith('"') and value.endswith('"'):
            current[key] = value[1:-1]
    if current:
        packages.append(current)
    return [package for package in packages if package.get("name") and package.get("version")]


def component(package: dict, lockfile: pathlib.Path) -> dict:
    name = package["name"]
    version = package["version"]
    purl = "pkg:cargo/{}@{}".format(name, version)
    entry = {
        "type": "library",
        "bom-ref": purl,
        "name": name,
        "version": version,
        "purl": purl,
        "properties": [
            {"name": "stratus:lockfile", "value": str(lockfile.relative_to(ROOT))},
        ],
    }
    source = package.get("source")
    if source:
        entry["properties"].append({"name": "stratus:source", "value": source})
    checksum = package.get("checksum")
    if checksum:
        entry["hashes"] = [{"alg": "SHA-256", "content": checksum}]
    return entry


def go_components() -> dict:
    """Parse every go.sum into {purl: component}."""
    found = {}
    for path in sorted(ROOT.rglob("go.sum")):
        if any(part in SKIP_DIRS for part in path.relative_to(ROOT).parts):
            continue
        for raw in path.read_text().splitlines():
            parts = raw.split()
            if len(parts) != 3:
                continue
            module, version, digest = parts
            if version.endswith("/go.mod") or not digest.startswith("h1:"):
                continue
            purl = "pkg:golang/{}@{}".format(module, version)
            if purl in found:
                continue
            entry = {
                "type": "library",
                "bom-ref": purl,
                "name": module,
                "version": version,
                "purl": purl,
                "properties": [
                    {"name": "stratus:lockfile", "value": str(path.relative_to(ROOT))},
                ],
            }
            try:
                entry["hashes"] = [
                    {"alg": "SHA-256", "content": base64.b64decode(digest[3:]).hex()},
                ]
            except (ValueError, base64.binascii.Error):
                pass
            found[purl] = entry
    return found


def build() -> dict:
    components = {}
    files = lockfiles()
    if not files:
        raise SystemExit("no Cargo.lock files found")
    for path in files:
        for package in parse_lock(path):
            key = (package["name"], package["version"])
            if key not in components:
                components[key] = component(package, path)
            else:
                lock = str(path.relative_to(ROOT))
                existing = components[key]["properties"][0]["value"].split(", ")
                if lock not in existing:
                    existing.append(lock)
                    components[key]["properties"][0]["value"] = ", ".join(existing)

    go = go_components()
    ordered = [components[key] for key in sorted(components)]
    ordered.extend(go[purl] for purl in sorted(go))
    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "timestamp": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "tools": [
                {"vendor": "Stratus", "name": "scripts/sbom.py", "version": "1.0"},
            ],
            "component": {
                "type": "application",
                "name": "stratus",
                "version": "0.1.0",
            },
        },
        "components": ordered,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", default="dist/sbom.cdx.json")
    parser.add_argument("--check", action="store_true", help="validate the generated document")
    arguments = parser.parse_args()

    document = build()
    output = pathlib.Path(arguments.output)
    if not output.is_absolute():
        output = ROOT / output
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(document, indent=2) + "\n")

    components = document["components"]
    locks = len(lockfiles())
    go_modules = len(go_components())
    try:
        shown = output.relative_to(ROOT).as_posix()
    except ValueError:
        shown = str(output)
    print(
        "wrote {} ({} components: {} from {} Cargo.lock files, {} Go modules)".format(
            shown, len(components), len(components) - go_modules, locks, go_modules
        )
    )

    if arguments.check:
        if not components:
            print("SBOM has no components", file=sys.stderr)
            return 1
        if any(not component.get("purl") for component in components):
            print("SBOM component without a purl", file=sys.stderr)
            return 1
        refs = [component["bom-ref"] for component in components]
        if len(refs) != len(set(refs)):
            print("SBOM has duplicate bom-refs", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
