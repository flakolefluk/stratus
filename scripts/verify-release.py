#!/usr/bin/env python3
"""Verify a downloaded Stratus release bundle offline.

Validates `release-manifest.json` (release tag/commit, digest-pinned runtime
image, chart, and base-image references, artifact sizes and digests, SBOM and
secret-scan metadata), `SHA256SUMS`, and the release bundle file list. Accepts
either a release directory or a `stratus-X.Y.Z-release.tar.gz` bundle; no
network access or registry credentials are needed.

Usage:
    python3 scripts/verify-release.py dist/release
    python3 scripts/verify-release.py dist/release/stratus-0.1.0-release.tar.gz
    python3 scripts/verify-release.py --expect-tag v0.1.0 --expect-commit <40-hex> \
        stratus-0.1.0-release.tar.gz
"""

import argparse
import hashlib
import io
import json
import pathlib
import re
import sys
import tarfile

DIGEST_RE = re.compile(r"^sha256:[0-9a-f]{64}$")
HEX64_RE = re.compile(r"^[0-9a-f]{64}$")
COMMIT_RE = re.compile(r"^[0-9a-f]{40}$")
VERSION_RE = re.compile(r"^\d+\.\d+\.\d+$")
TAG_RE = re.compile(r"^v(\d+\.\d+\.\d+)$")

RUNTIME_IMAGES = ("control-plane", "operator", "gateway", "wake-proxy", "mcp")
BASE_SUFFIXES = {
    "rust": "rust:1.100-trixie",
    "php-8.5-fpm": "php:8.5-fpm-trixie",
    "php-8.5-octane": "php:8.5-octane-trixie",
    "php-8.6-fpm": "php:8.6-fpm-trixie",
    "php-8.6-octane": "php:8.6-octane-trixie",
    "go": "go:1.27-trixie",
}
MANIFEST_FILE = "release-manifest.json"
SUMS_FILE = "SHA256SUMS"
SBOM_FILE = "sbom.cdx.json"
SCAN_FILE = "secret-scan.json"


def fail(message):
    print("error: {}".format(message), file=sys.stderr)
    raise SystemExit(1)


def sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def is_int(value):
    return isinstance(value, int) and not isinstance(value, bool)


def safe_name(name, label):
    if not isinstance(name, str) or not name:
        fail("{} has an invalid file name".format(label))
    if name in (".", "..") or "/" in name or "\\" in name or "\x00" in name:
        fail("{} has an unsafe file name: {!r}".format(label, name))
    if pathlib.PurePosixPath(name).name != name:
        fail("{} has an unsafe file name: {!r}".format(label, name))
    return name


def read_bundle_bytes(data, label):
    try:
        archive = tarfile.open(fileobj=io.BytesIO(data), mode="r:gz")
    except (tarfile.TarError, OSError) as error:
        fail("could not read {}: {}".format(label, error))
    members = {}
    with archive:
        for member in archive.getmembers():
            name = safe_name(member.name, "{} member".format(label))
            if not member.isfile():
                fail("{} member {!r} is not a regular file".format(label, name))
            if name in members:
                fail("{} contains duplicate member {!r}".format(label, name))
            handle = archive.extractfile(member)
            if handle is None:
                fail("{} member {!r} could not be read".format(label, name))
            members[name] = handle.read()
    return members


def load_source(target):
    if target.is_dir():
        files = {}
        for entry in sorted(target.iterdir()):
            name = safe_name(entry.name, "release file")
            if entry.is_symlink():
                fail("release directory contains a symlink: {}".format(name))
            if entry.is_dir():
                fail("release directory contains an unexpected directory: {}".format(name))
            if not entry.is_file():
                fail("release directory contains a non-regular file: {}".format(name))
            files[name] = entry.read_bytes()
        return files, "directory"
    if target.is_file():
        try:
            data = target.read_bytes()
        except OSError as error:
            fail("could not read {}: {}".format(target, error))
        return read_bundle_bytes(data, target.name), "bundle"
    fail("release path not found: {}".format(target))


def load_json(files, name, label):
    if name not in files:
        fail("{} is missing: {}".format(label, name))
    try:
        return json.loads(files[name].decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        fail("{} {} is not valid JSON: {}".format(label, name, error))


def validate_pinned_reference(entry, label, expected_suffix=None, allow_tag=False):
    if not isinstance(entry, dict):
        fail("manifest {} must be an object".format(label))
    reference = entry.get("reference")
    digest = entry.get("digest")
    if not isinstance(digest, str) or not DIGEST_RE.match(digest):
        fail("manifest {} must be pinned to sha256:<64 hex>".format(label))
    if not isinstance(reference, str) or reference.count("@") != 1:
        fail("manifest {} reference must be <repository>@<digest>: {!r}".format(label, reference))
    local, reference_digest = reference.rsplit("@", 1)
    if reference_digest != digest:
        fail("manifest {} reference digest does not match its digest field".format(label))
    if not local or local.endswith("/"):
        fail("manifest {} reference has an empty repository: {!r}".format(label, reference))
    final_segment = local.rsplit("/", 1)[-1]
    if not allow_tag and ":" in final_segment:
        fail("manifest {} reference must be pinned by digest, not tagged: {}".format(label, reference))
    if expected_suffix is not None:
        if not (local == expected_suffix or local.endswith("/" + expected_suffix)):
            fail(
                "manifest {} reference should end with /{}: {}".format(
                    label, expected_suffix, reference
                )
            )
    return digest


def validate_manifest(manifest, files, expect_version, expect_tag, expect_commit):
    if not isinstance(manifest, dict):
        fail("release manifest must be a JSON object")
    if manifest.get("schema") != 1:
        fail("unsupported release manifest schema: {!r}".format(manifest.get("schema")))
    tool = manifest.get("tool")
    if not isinstance(tool, dict) or tool.get("name") != "scripts/release-artifacts.py":
        fail("release manifest was not produced by scripts/release-artifacts.py")
    version = manifest.get("version")
    if not isinstance(version, str) or not VERSION_RE.match(version):
        fail("release manifest version is not X.Y.Z: {!r}".format(version))
    if not isinstance(manifest.get("generated_at"), str) or not manifest["generated_at"]:
        fail("release manifest generated_at is missing")

    release = manifest.get("release")
    if not isinstance(release, dict):
        fail("release manifest is missing release metadata")
    tag = release.get("tag")
    tag_match = TAG_RE.match(tag) if isinstance(tag, str) else None
    if not tag_match:
        fail("release manifest tag is not vX.Y.Z: {!r}".format(tag))
    if tag_match.group(1) != version:
        fail("release manifest version {} does not match tag {}".format(version, tag))
    commit = release.get("commit")
    if not isinstance(commit, str) or not COMMIT_RE.match(commit):
        fail("release manifest commit is not a 40-character lowercase hex SHA")

    if expect_version and version != expect_version:
        fail("release version {} does not match expected {}".format(version, expect_version))
    if expect_tag and tag != expect_tag:
        fail("release tag {} does not match expected {}".format(tag, expect_tag))
    if expect_commit and commit != expect_commit:
        fail("release commit {} does not match expected {}".format(commit, expect_commit))

    images = release.get("images")
    if not isinstance(images, dict) or set(images) != set(RUNTIME_IMAGES):
        fail("release manifest images must be exactly: {}".format(", ".join(RUNTIME_IMAGES)))
    image_digests = {
        name: validate_pinned_reference(images[name], "release image " + name, expected_suffix=name)
        for name in RUNTIME_IMAGES
    }
    chart_digest = validate_pinned_reference(
        release.get("chart"), "release chart", expected_suffix="charts/stratus"
    )
    base_images = release.get("base_images")
    if not isinstance(base_images, dict) or set(base_images) != set(BASE_SUFFIXES):
        fail("release manifest base_images must be exactly: {}".format(", ".join(BASE_SUFFIXES)))
    base_digests = {
        name: validate_pinned_reference(
            base_images[name],
            "base image " + name,
            expected_suffix=BASE_SUFFIXES[name],
            allow_tag=True,
        )
        for name in BASE_SUFFIXES
    }

    sbom_meta = manifest.get("sbom")
    if not isinstance(sbom_meta, dict):
        fail("release manifest is missing SBOM metadata")
    if safe_name(sbom_meta.get("file"), "manifest SBOM file") != SBOM_FILE:
        fail("manifest SBOM file must be {}".format(SBOM_FILE))
    sbom_spec = sbom_meta.get("spec_version")
    if not isinstance(sbom_spec, str) or not sbom_spec:
        fail("manifest SBOM spec_version is missing")
    sbom_components = sbom_meta.get("components")
    if not is_int(sbom_components) or sbom_components <= 0:
        fail("manifest SBOM components must be a positive integer")

    scan_meta = manifest.get("secret_scan")
    if not isinstance(scan_meta, dict):
        fail("release manifest is missing secret-scan metadata")
    if safe_name(scan_meta.get("file"), "manifest secret-scan file") != SCAN_FILE:
        fail("manifest secret-scan file must be {}".format(SCAN_FILE))
    if scan_meta.get("status") != "clean":
        fail("manifest secret-scan status is not clean")
    if scan_meta.get("finding_count") != 0:
        fail("manifest secret-scan finding_count is not zero")
    scanned_files = scan_meta.get("scanned_files")
    if not is_int(scanned_files) or scanned_files < 0:
        fail("manifest secret-scan scanned_files is invalid")

    artifacts = manifest.get("artifacts")
    if not isinstance(artifacts, list) or not artifacts:
        fail("release manifest has no artifacts")
    bundle_name = "stratus-{}-release.tar.gz".format(version)
    reserved = {MANIFEST_FILE, SUMS_FILE, bundle_name}
    entries = {}
    for index, entry in enumerate(artifacts):
        if not isinstance(entry, dict):
            fail("manifest artifact {} must be an object".format(index))
        name = safe_name(entry.get("file"), "manifest artifact {}".format(index))
        if name in reserved:
            fail("manifest artifact uses reserved file name: {}".format(name))
        if name in entries:
            fail("manifest lists duplicate artifact: {}".format(name))
        kind = entry.get("kind")
        if not isinstance(kind, str) or not kind:
            fail("manifest artifact {} has no kind".format(name))
        size = entry.get("size")
        if not is_int(size) or size < 0:
            fail("manifest artifact {} has an invalid size".format(name))
        digest = entry.get("sha256")
        if not isinstance(digest, str) or not HEX64_RE.match(digest):
            fail("manifest artifact {} has an invalid sha256".format(name))
        entries[name] = (kind, size, digest)

    required_artifacts = (
        ("stratus-{}.tgz".format(version), "chart"),
        ("stratus-docs-{}.tar.gz".format(version), "docs"),
        (SBOM_FILE, "metadata"),
        (SCAN_FILE, "metadata"),
    )
    for name, kind in required_artifacts:
        if name not in entries:
            fail("manifest is missing {} artifact: {}".format(kind, name))
        if entries[name][0] != kind:
            fail("manifest artifact {} must have kind {}".format(name, kind))

    for name, (kind, size, digest) in entries.items():
        if name not in files:
            fail("manifest artifact is missing from the release: {}".format(name))
        data = files[name]
        if len(data) != size:
            fail(
                "size mismatch for {}: manifest {}, actual {}".format(name, size, len(data))
            )
        actual = sha256_bytes(data)
        if actual != digest:
            fail("sha256 mismatch for {}: manifest {}, actual {}".format(name, digest, actual))

    sbom = load_json(files, SBOM_FILE, "SBOM")
    if not isinstance(sbom, dict) or sbom.get("bomFormat") != "CycloneDX":
        fail("SBOM is not a CycloneDX document")
    if sbom.get("specVersion") != sbom_spec:
        fail("SBOM specVersion does not match release manifest")
    components = sbom.get("components")
    if not isinstance(components, list) or len(components) != sbom_components:
        fail("SBOM component count does not match release manifest")

    scan = load_json(files, SCAN_FILE, "secret scan report")
    if not isinstance(scan, dict):
        fail("secret scan report must be a JSON object")
    if scan.get("status") != "clean" or scan.get("finding_count") != 0:
        fail("secret scan report is not clean")
    if scan.get("scanned_files") != scanned_files:
        fail("secret scan scanned_files does not match release manifest")

    return {
        "version": version,
        "tag": tag,
        "commit": commit,
        "images": image_digests,
        "chart": chart_digest,
        "base_images": base_digests,
        "components": sbom_components,
        "scanned_files": scanned_files,
        "entries": entries,
        "bundle_name": bundle_name,
        "sums_files": set(entries) | {SBOM_FILE, SCAN_FILE, MANIFEST_FILE},
    }


def validate_sums(files, info):
    if SUMS_FILE not in files:
        fail("{} is missing".format(SUMS_FILE))
    try:
        text = files[SUMS_FILE].decode("utf-8")
    except UnicodeDecodeError:
        fail("{} is not valid UTF-8".format(SUMS_FILE))
    sums = {}
    for number, line in enumerate(text.splitlines(), 1):
        if "  " not in line:
            fail("{} line {} is malformed".format(SUMS_FILE, number))
        digest, name = line.split("  ", 1)
        if not HEX64_RE.match(digest):
            fail("{} line {} has an invalid sha256".format(SUMS_FILE, number))
        safe_name(name, "{} line {}".format(SUMS_FILE, number))
        if name in sums:
            fail("{} lists duplicate file: {}".format(SUMS_FILE, name))
        if name not in files:
            fail("{} references missing file: {}".format(SUMS_FILE, name))
        actual = sha256_bytes(files[name])
        if actual != digest:
            fail("{} mismatch for {}".format(SUMS_FILE, name))
        sums[name] = digest
    missing = sorted(info["sums_files"] - set(sums))
    if missing:
        fail("{} is missing entries: {}".format(SUMS_FILE, ", ".join(missing)))
    extra = sorted(set(sums) - info["sums_files"])
    if extra:
        fail("{} has unexpected entries: {}".format(SUMS_FILE, ", ".join(extra)))
    return sums


def validate_bundle(files, source_kind, info, sums):
    bundle_name = info["bundle_name"]
    bundle_expected = info["sums_files"] | {SUMS_FILE}
    if source_kind == "bundle":
        missing = sorted(bundle_expected - set(files))
        if missing:
            fail("release bundle is missing files: {}".format(", ".join(missing)))
        extra = sorted(set(files) - bundle_expected)
        if extra:
            fail("release bundle has unexpected files: {}".format(", ".join(extra)))
        return True
    allowed = bundle_expected | {bundle_name}
    extra = sorted(set(files) - allowed)
    if extra:
        fail("release directory has unexpected files: {}".format(", ".join(extra)))
    missing = sorted(info["sums_files"] - set(files))
    if missing:
        fail("release bundle is missing files: {}".format(", ".join(missing)))
    if bundle_name not in files:
        return False
    members = read_bundle_bytes(files[bundle_name], bundle_name)
    missing = sorted(bundle_expected - set(members))
    if missing:
        fail("{} is missing files: {}".format(bundle_name, ", ".join(missing)))
    extra = sorted(set(members) - bundle_expected)
    if extra:
        fail("{} has unexpected files: {}".format(bundle_name, ", ".join(extra)))
    for name in sorted(bundle_expected):
        if members[name] != files[name]:
            fail("{} member {} does not match the release directory".format(bundle_name, name))
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", help="release directory or stratus-X.Y.Z-release.tar.gz bundle")
    parser.add_argument("--expect-version", default="", help="require this X.Y.Z version")
    parser.add_argument("--expect-tag", default="", help="require this vX.Y.Z tag")
    parser.add_argument("--expect-commit", default="", help="require this 40-hex commit SHA")
    arguments = parser.parse_args()

    target = pathlib.Path(arguments.path)
    files, source_kind = load_source(target)
    manifest = load_json(files, MANIFEST_FILE, "release manifest")
    info = validate_manifest(
        manifest,
        files,
        arguments.expect_version,
        arguments.expect_tag,
        arguments.expect_commit,
    )
    if source_kind == "bundle" and target.name != info["bundle_name"]:
        fail(
            "bundle filename {} does not match release version (expected {})".format(
                target.name, info["bundle_name"]
            )
        )
    sums = validate_sums(files, info)
    bundle_checked = validate_bundle(files, source_kind, info, sums)

    if bundle_checked:
        print(
            "verified release v{}: manifest, SHA256SUMS, and bundle validated".format(
                info["version"]
            )
        )
    else:
        print(
            "verified release v{}: manifest and SHA256SUMS validated "
            "(extracted directory, no bundle)".format(info["version"])
        )
    print("  tag {} commit {}".format(info["tag"], info["commit"]))
    if bundle_checked:
        print("  bundle {} ({} files)".format(info["bundle_name"], len(info["sums_files"]) + 1))
    else:
        print("  bundle {} not present".format(info["bundle_name"]))
    print(
        "  artifacts {}; SBOM {} components; secret scan clean over {} files".format(
            len(info["entries"]) - 2, info["components"], info["scanned_files"]
        )
    )
    print("  chart {}".format(info["chart"]))
    for name in RUNTIME_IMAGES:
        print("  {} {}".format(name, info["images"][name]))
    for name in BASE_SUFFIXES:
        print("  {} {}".format(name, info["base_images"][name]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
