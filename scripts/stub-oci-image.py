#!/usr/bin/env python3
"""Push or clean up minimal OCI images for the local release dry run.

`scripts/release-dry-run.sh` uses this helper to create throwaway registry
entries for the four runtime images and five base images without building
real images, then removes every manifest (including cosign signature and
attestation artifacts) from the throwaway repository prefix.

Usage:
    python3 scripts/stub-oci-image.py push \
        --registry http://127.0.0.1:5050 \
        --repository release-dry-run/control-plane --tag 0.1.0 \
        --build-metadata /tmp/build-control-plane.json

    python3 scripts/stub-oci-image.py cleanup \
        --registry http://127.0.0.1:5050 --prefix release-dry-run
"""

from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import sys
import urllib.error
import urllib.parse
import urllib.request


def normalize_registry(registry: str) -> str:
    registry = registry.rstrip("/")
    if "://" not in registry:
        registry = "http://" + registry
    return registry


def sha256(data: bytes) -> str:
    return "sha256:" + hashlib.sha256(data).hexdigest()


def header(headers: dict, name: str) -> str:
    lowered = name.lower()
    for key, value in headers.items():
        if key.lower() == lowered:
            return value
    return ""


def request(method: str, url: str, data: bytes | None = None, headers: dict | None = None):
    req = urllib.request.Request(url, data=data, method=method, headers=headers or {})
    try:
        with urllib.request.urlopen(req, timeout=30) as response:
            return response.status, dict(response.headers), response.read()
    except urllib.error.HTTPError as error:
        return error.code, dict(error.headers), error.read()


def put_blob(registry: str, repository: str, data: bytes) -> str:
    digest = sha256(data)
    status, headers, body = request("POST", f"{registry}/v2/{repository}/blobs/uploads/")
    if status not in (201, 202):
        raise SystemExit(
            f"error: blob upload start for {repository} returned {status}: {body.decode(errors='replace')}"
        )
    location = header(headers, "Location")
    if not location:
        raise SystemExit(f"error: registry did not return a blob upload Location for {repository}")
    if location.startswith("/"):
        url = registry + location
    elif location.startswith("http://") or location.startswith("https://"):
        url = location
    else:
        url = registry + "/" + location
    separator = "&" if "?" in url else "?"
    url = f"{url}{separator}digest={urllib.parse.quote(digest, safe=':')}"
    status, _, body = request(
        "PUT", url, data=data, headers={"Content-Type": "application/octet-stream"}
    )
    if status not in (200, 201, 202):
        raise SystemExit(
            f"error: blob upload for {repository} returned {status}: {body.decode(errors='replace')}"
        )
    return digest


def push_image(registry: str, repository: str, tag: str) -> str:
    config = json.dumps(
        {
            "architecture": "amd64",
            "os": "linux",
            "config": {"Labels": {"stratus.dev/release-dry-run": f"{repository}:{tag}"}},
            "rootfs": {"type": "layers", "diff_ids": []},
        },
        sort_keys=True,
        separators=(",", ":"),
    ).encode()
    layer = b"stratus release dry-run\n"
    config_digest = put_blob(registry, repository, config)
    layer_digest = put_blob(registry, repository, layer)
    manifest = {
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "config": {
            "mediaType": "application/vnd.oci.image.config.v1+json",
            "digest": config_digest,
            "size": len(config),
        },
        "layers": [
            {
                "mediaType": "application/vnd.oci.image.layer.v1.tar",
                "digest": layer_digest,
                "size": len(layer),
            }
        ],
        "annotations": {
            "org.opencontainers.image.title": f"{repository}:{tag}",
            "stratus.dev/release-dry-run": "true",
        },
    }
    manifest_bytes = json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode()
    digest = sha256(manifest_bytes)
    status, headers, body = request(
        "PUT",
        f"{registry}/v2/{repository}/manifests/{urllib.parse.quote(tag, safe='')}",
        data=manifest_bytes,
        headers={"Content-Type": "application/vnd.oci.image.manifest.v1+json"},
    )
    if status not in (200, 201):
        raise SystemExit(
            f"error: manifest push for {repository}:{tag} returned {status}: {body.decode(errors='replace')}"
        )
    returned = header(headers, "Docker-Content-Digest").strip()
    if returned and returned != digest:
        raise SystemExit(
            f"error: registry digest {returned} != local digest {digest} for {repository}:{tag}"
        )
    return digest


def list_catalog(registry: str) -> list[str]:
    status, _, body = request("GET", f"{registry}/v2/_catalog")
    if status == 404:
        return []
    if status != 200:
        raise SystemExit(f"error: catalog listing returned {status}: {body.decode(errors='replace')}")
    return json.loads(body or b"{}").get("repositories") or []


def list_tags(registry: str, repository: str) -> list[str]:
    status, _, body = request("GET", f"{registry}/v2/{repository}/tags/list")
    if status == 404:
        return []
    if status != 200:
        raise SystemExit(f"error: tag listing for {repository} returned {status}")
    return json.loads(body or b"{}").get("tags") or []


def manifest_digest(registry: str, repository: str, reference: str) -> tuple[str, str, str]:
    status, headers, body = request(
        "GET",
        f"{registry}/v2/{repository}/manifests/{urllib.parse.quote(reference, safe=':')}",
        headers={"Accept": "application/vnd.oci.image.manifest.v1+json, application/vnd.oci.image.index.v1+json"},
    )
    if status != 200:
        return "", "", ""
    digest = header(headers, "Docker-Content-Digest").strip() or sha256(body)
    return digest, header(headers, "Content-Type").strip(), body.decode(errors="replace")


def referrer_digests(registry: str, repository: str, digest: str) -> set[str]:
    status, headers, body = request(
        "GET",
        f"{registry}/v2/{repository}/referrers/{digest}",
        headers={"Accept": "application/vnd.oci.image.index.v1+json"},
    )
    if status != 200:
        return set()
    try:
        documents = json.loads(body or b"{}").get("manifests") or []
    except ValueError:
        return set()
    return {entry.get("digest", "") for entry in documents if entry.get("digest")}


def cleanup(registry: str, prefix: str) -> int:
    prefix = prefix.strip("/")
    deleted = 0
    for _ in range(8):
        repositories = [
            repo
            for repo in list_catalog(registry)
            if repo == prefix or repo.startswith(prefix + "/")
        ]
        if not repositories:
            break
        removed_this_pass = 0
        for repository in repositories:
            digests = set()
            for tag in list_tags(registry, repository):
                digest, content_type, body = manifest_digest(registry, repository, tag)
                if not digest:
                    continue
                digests.add(digest)
                if "index" in content_type or "manifest.list" in content_type:
                    try:
                        children = json.loads(body).get("manifests") or []
                    except ValueError:
                        children = []
                    digests.update(child.get("digest", "") for child in children if child.get("digest"))
                pending = [digest]
                while pending:
                    current = pending.pop()
                    for referrer in referrer_digests(registry, repository, current):
                        if referrer not in digests:
                            digests.add(referrer)
                            pending.append(referrer)
            for digest in sorted(digests):
                status, _, _ = request(
                    "DELETE",
                    f"{registry}/v2/{repository}/manifests/{urllib.parse.quote(digest, safe=':')}",
                )
                if status in (200, 202):
                    deleted += 1
                elif status != 404:
                    raise SystemExit(f"error: deleting {repository}@{digest} returned {status}")
            if digests:
                removed_this_pass += 1
        if removed_this_pass == 0:
            remaining = [
                repo
                for repo in list_catalog(registry)
                if repo == prefix or repo.startswith(prefix + "/")
            ]
            if remaining:
                raise SystemExit(
                    "error: could not remove throwaway repositories: " + ", ".join(remaining)
                )
            break
    remaining = [
        repo
        for repo in list_catalog(registry)
        if repo == prefix or repo.startswith(prefix + "/")
    ]
    if remaining:
        raise SystemExit("error: throwaway repositories remain: " + ", ".join(remaining))
    return deleted


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    push = subparsers.add_parser("push", help="push a minimal OCI image manifest")
    push.add_argument("--registry", required=True)
    push.add_argument("--repository", required=True)
    push.add_argument("--tag", required=True)
    push.add_argument("--build-metadata", default="", help="write buildx metadata JSON here")

    clean = subparsers.add_parser("cleanup", help="delete every manifest under a repository prefix")
    clean.add_argument("--registry", required=True)
    clean.add_argument("--prefix", required=True)

    arguments = parser.parse_args()
    registry = normalize_registry(arguments.registry)

    if arguments.command == "push":
        digest = push_image(registry, arguments.repository, arguments.tag)
        if arguments.build_metadata:
            path = pathlib.Path(arguments.build_metadata)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(json.dumps({"containerimage.digest": digest}) + "\n")
        print(digest)
        return 0

    deleted = cleanup(registry, arguments.prefix)
    print(f"deleted {deleted} manifests under {arguments.prefix}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
