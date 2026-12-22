#!/usr/bin/env python3
"""Offline checks for the local release dry-run script.

Runs scripts/release-dry-run.sh against a fake in-process OCI registry with
stubbed helm, docker, and cosign binaries. Verifies tag validation, chart
packaging/push at an explicit version, local-key signing/attestation counts,
release assembly with 24 verification calls, manifest/bundle validation, and
throwaway registry cleanup.
"""

from __future__ import annotations

import base64
import json
import os
import pathlib
import stat
import subprocess
import sys
import tempfile
import threading
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "release-dry-run.sh"
HELPER = ROOT / "scripts" / "stub-oci-image.py"
MAKEFILE = ROOT / "Makefile"
CI_LOCAL = ROOT / "scripts" / "ci-local.sh"
CI_WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"
CHART_DIGEST = "sha256:" + "c" * 64


def check(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def executable(path: pathlib.Path) -> bool:
    return bool(path.stat().st_mode & stat.S_IXUSR)


class FakeRegistry(BaseHTTPRequestHandler):
    server_version = "StratusFakeRegistry/1.0"

    def log_message(self, format, *args):
        pass

    def send_response(self, code, message=None):
        self._response_code = code
        super().send_response(code, message)

    def respond(self, code: int, body: bytes = b"", headers: dict[str, str] | None = None) -> None:
        self.send_response(code)
        for key, value in (headers or {}).items():
            self.send_header(key, value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if body:
            self.wfile.write(body)

    def body(self) -> bytes:
        length = int(self.headers.get("Content-Length") or 0)
        return self.rfile.read(length) if length else b""

    def do_POST(self):
        parsed = urlparse(self.path)
        if parsed.path.startswith("/v2/") and parsed.path.endswith("/blobs/uploads/"):
            repository = parsed.path[len("/v2/") : -len("/blobs/uploads/")]
            self.respond(
                202,
                b"",
                {"Location": f"/v2/{repository}/blobs/uploads/{uuid.uuid4().hex}"},
            )
            return
        self.respond(404)

    def do_PUT(self):
        parsed = urlparse(self.path)
        body = self.body()
        if "/blobs/uploads/" in parsed.path and parsed.path.startswith("/v2/"):
            digest = parse_qs(parsed.query).get("digest", [""])[0]
            if "sha256:" + __import__("hashlib").sha256(body).hexdigest() != digest:
                self.respond(400)
                return
            self.respond(201)
            return
        if parsed.path.startswith("/v2/") and "/manifests/" in parsed.path:
            repository, reference = parsed.path[len("/v2/") :].split("/manifests/", 1)
            digest = "sha256:" + __import__("hashlib").sha256(body).hexdigest()
            self.server.manifests[(repository, digest)] = (
                body,
                self.headers.get("Content-Type", "application/octet-stream"),
            )
            self.server.tags[(repository, reference)] = digest
            self.respond(201, b"", {"Docker-Content-Digest": digest})
            return
        self.respond(404)

    def do_GET(self):
        parsed = urlparse(self.path)
        path = parsed.path
        if path == "/v2/":
            self.respond(200, b"{}")
            return
        if path == "/v2/_catalog":
            repositories = sorted({repository for repository, _ in self.server.manifests})
            self.respond(
                200,
                json.dumps({"repositories": repositories}).encode(),
                {"Content-Type": "application/json"},
            )
            return
        if path.startswith("/v2/"):
            rest = path[len("/v2/") :]
            if rest.endswith("/tags/list"):
                repository = rest[: -len("/tags/list")]
                tags = sorted(
                    {
                        tag
                        for (repo, tag), digest in self.server.tags.items()
                        if repo == repository and (repository, digest) in self.server.manifests
                    }
                )
                if not tags:
                    self.respond(404, b'{"errors":[]}')
                    return
                self.respond(
                    200,
                    json.dumps({"name": repository, "tags": tags}).encode(),
                    {"Content-Type": "application/json"},
                )
                return
            if "/manifests/" in rest:
                repository, reference = rest.split("/manifests/", 1)
                digest = self.server.tags.get((repository, reference))
                if digest is None and reference.startswith("sha256:"):
                    digest = reference
                if not digest or (repository, digest) not in self.server.manifests:
                    self.respond(404)
                    return
                body, content_type = self.server.manifests[(repository, digest)]
                self.respond(
                    200,
                    body,
                    {
                        "Content-Type": content_type,
                        "Docker-Content-Digest": digest,
                    },
                )
                return
            if "/referrers/" in rest:
                self.respond(
                    200,
                    b'{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[]}',
                    {"Content-Type": "application/vnd.oci.image.index.v1+json"},
                )
                return
        self.respond(404)

    def do_DELETE(self):
        parsed = urlparse(self.path)
        if parsed.path.startswith("/v2/") and "/manifests/" in parsed.path:
            repository, digest = parsed.path[len("/v2/") :].split("/manifests/", 1)
            existed = (repository, digest) in self.server.manifests
            self.server.manifests.pop((repository, digest), None)
            for key in [key for key, value in self.server.tags.items() if key[0] == repository and value == digest]:
                del self.server.tags[key]
            self.respond(202 if existed else 404)
            return
        self.respond(404)


def write_stubs(bin_dir: pathlib.Path, log: pathlib.Path) -> None:
    bin_dir.mkdir()
    statement = {
        "_type": "https://in-toto.io/Statement/v0.1",
        "predicateType": "https://cyclonedx.org/bom",
        "subject": [],
        "predicate": {"bomFormat": "CycloneDX", "specVersion": "1.5"},
    }
    payload = base64.b64encode(json.dumps(statement).encode()).decode()

    helm = bin_dir / "helm"
    helm.write_text(
        f"""#!/usr/bin/env bash
printf 'helm %s\\n' "$*" >> {str(log)!r}
case "$1" in
  package)
    shift
    version=""
    destination=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --version) version="$2"; shift 2 ;;
        -d|--destination) destination="$2"; shift 2 ;;
        *) shift ;;
      esac
    done
    mkdir -p "$destination"
    printf 'fake-chart-%s' "$version" > "$destination/stratus-$version.tgz"
    ;;
  push)
    printf 'Digest: {CHART_DIGEST}\\n'
    ;;
  show)
    exit 0
    ;;
esac
exit 0
"""
    )
    helm.chmod(0o755)

    cosign = bin_dir / "cosign"
    cosign.write_text(
        f"""#!/usr/bin/env bash
printf 'cosign %s\\n' "$*" >> {str(log)!r}
case "$1" in
  generate-key-pair)
    shift
    prefix=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --output-key-prefix) prefix="$2"; shift 2 ;;
        *) shift ;;
      esac
    done
    printf 'key' > "$prefix.key"
    printf 'pub' > "$prefix.pub"
    ;;
  verify-attestation)
    printf '{{"payloadType":"application/vnd.in-toto+json","payload":"{payload}"}}\\n'
    ;;
esac
exit 0
"""
    )
    cosign.chmod(0o755)

    docker = bin_dir / "docker"
    docker.write_text(
        f"""#!/usr/bin/env python3
import sys, urllib.request
with open({str(log)!r}, "a") as handle:
    handle.write("docker " + " ".join(sys.argv[1:]) + "\\n")
source = sys.argv[-1]
host, path = source.split("/", 1)
repository, tag = path.rsplit(":", 1) if ":" in path else (path, "latest")
with urllib.request.urlopen(f"http://{{host}}/v2/{{repository}}/manifests/{{tag}}") as response:
    print(response.headers.get("Docker-Content-Digest", "").strip())
"""
    )
    docker.chmod(0o755)


def main() -> int:
    check(executable(SCRIPT), "release-dry-run.sh should be executable")
    check(executable(HELPER), "stub-oci-image.py should be executable")
    check(subprocess.run(["bash", "-n", str(SCRIPT)]).returncode == 0, "release-dry-run.sh has invalid shell syntax")
    check(subprocess.run(["bash", "-n", str(ROOT / "scripts/chart-publish.sh")]).returncode == 0, "chart-publish.sh has invalid shell syntax")
    check("release-dry-run:" in MAKEFILE.read_text(), "Makefile should expose release-dry-run")
    check("./scripts/release-dry-run.sh" in MAKEFILE.read_text(), "release-dry-run target should call the script")
    check("bash -n scripts/release-dry-run.sh" in CI_LOCAL.read_text(), "ci-local should syntax-check release-dry-run.sh")
    check("scripts/test-release-dry-run.py" in CI_LOCAL.read_text(), "ci-local should run the release dry-run test")
    check("bash -n scripts/release-dry-run.sh" in CI_WORKFLOW.read_text(), "CI should syntax-check release-dry-run.sh")
    check("scripts/test-release-dry-run.py" in CI_WORKFLOW.read_text(), "CI should run the release dry-run test")
    script = SCRIPT.read_text()
    check("verify-release-tag.py" in script, "dry run should validate the release tag first")
    check("scripts/chart-publish.sh" in script, "dry run should publish through chart-publish.sh")
    check("STRATUS_CHART_VERSION" in script, "dry run should pass an explicit X.Y.Z chart version")
    check("scripts/assemble-release.sh" in script, "dry run should assemble through assemble-release.sh")
    check("scripts/verify-release.py" in script, "dry run should validate through verify-release.py")
    check("STRATUS_COSIGN_KEY" in script, "dry run should use a local cosign key")
    check("scripts/stub-oci-image.py" in script, "dry run should push stub OCI images")
    check("STRATUS_CHART_OUTPUT" in script, "dry run should keep chart artifacts out of dist/")

    server = ThreadingHTTPServer(("127.0.0.1", 0), FakeRegistry)
    server.manifests = {}
    server.tags = {}
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = pathlib.Path(tmp)
            log = tmp_path / "calls.log"
            log.write_text("")
            bin_dir = tmp_path / "bin"
            write_stubs(bin_dir, log)
            env = {
                **os.environ,
                "PATH": f"{bin_dir}:{os.environ['PATH']}",
                "STRATUS_COSIGN": str(bin_dir / "cosign"),
                "STRATUS_RELEASE_DRY_RUN_REGISTRY": f"127.0.0.1:{server.server_address[1]}",
            }
            result = subprocess.run(
                ["bash", str(SCRIPT)],
                cwd=ROOT,
                env=env,
                text=True,
                capture_output=True,
                timeout=180,
            )
            check(
                result.returncode == 0,
                f"release dry run failed:\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}",
            )
            check("manifest, SHA256SUMS, and bundle validated" in result.stdout, "dry run should validate the release artifacts")
            check("release dry run passed for 0.4.0 (v0.4.0)" in result.stdout, "dry run should print the passed version")
            check(not server.manifests and not server.tags, "dry run should remove its throwaway registry repository")

            calls = log.read_text().splitlines()
            cosign_calls = [line for line in calls if line.startswith("cosign ")]
            check(sum(line.startswith("cosign generate-key-pair ") for line in cosign_calls) == 1, "dry run should generate one local cosign key")
            check(sum(line.startswith("cosign sign ") for line in cosign_calls) == 12, "dry run should sign 5 runtime + 6 base images and the chart")
            check(sum(line.startswith("cosign attest ") for line in cosign_calls) == 12, "dry run should attest 5 runtime + 6 base images and the chart")
            verify_calls = [line for line in cosign_calls if line.startswith("cosign verify ")]
            verify_sbom_calls = [line for line in cosign_calls if line.startswith("cosign verify-attestation ")]
            check(len(verify_calls) == 12, f"assemble-release should verify 12 signatures, got {len(verify_calls)}")
            check(len(verify_sbom_calls) == 12, f"assemble-release should verify 12 SBOM attestations, got {len(verify_sbom_calls)}")
            check(any("release-dry-run/charts/stratus@" in line for line in verify_calls), "chart digest should be verified")

            helm_calls = [line for line in calls if line.startswith("helm ")]
            check(any(line.startswith("helm package deploy/helm/stratus --version 0.4.0 ") for line in helm_calls), "chart should be packaged at the explicit release version")
            check(any("helm push " in line and "oci://127.0.0.1:" in line and "/release-dry-run/charts" in line for line in helm_calls), "chart should be pushed to the throwaway repository")
            check(any("--plain-http" in line for line in helm_calls if "helm push " in line), "local chart push should use plain HTTP")

            docker_calls = [line for line in calls if line.startswith("docker ")]
            check(len(docker_calls) == 6, f"assemble-release should resolve 6 base image digests, got {len(docker_calls)}")
            for tag in (
                "rust:1.100-trixie",
                "php:8.5-fpm-trixie",
                "php:8.5-octane-trixie",
                "php:8.6-fpm-trixie",
                "php:8.6-octane-trixie",
                "go:1.27-trixie",
            ):
                check(any(line.endswith(f"/release-dry-run/{tag}") for line in docker_calls), f"base image {tag} should be resolved from the local registry")

            log.write_text("")
            mismatch = subprocess.run(
                ["bash", str(SCRIPT)],
                cwd=ROOT,
                env={**env, "STRATUS_RELEASE_DRY_RUN_TAG": "v9.9.9"},
                text=True,
                capture_output=True,
                timeout=60,
            )
            check(mismatch.returncode != 0, "dry run should reject a tag that does not match Chart.yaml")
            check("does not match" in mismatch.stderr, "mismatched tag error should mention Chart.yaml")
            check(not server.manifests and not server.tags, "failed tag validation should not push anything")
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)

    print("release dry-run checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
