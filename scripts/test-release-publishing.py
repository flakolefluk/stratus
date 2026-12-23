#!/usr/bin/env python3
"""Offline checks for release publishing and keyless cosign signing.

Verifies the Images workflow wires keyless signing and chart OCI publishing for
every published image/chart, and exercises the cosign/chart-sign scripts with
stub binaries so argument shapes and identity verification are deterministic.
"""

import base64
import json
import os
import pathlib
import stat
import subprocess
import sys
import tempfile
import textwrap

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "images.yml"
RELEASE_WORKFLOW = ROOT / ".github" / "workflows" / "release.yml"
COSIGN_RELEASE = ROOT / "scripts" / "cosign-release.sh"
RESOLVE_DIGEST = ROOT / "scripts" / "resolve-image-digest.sh"
CHART_SIGN = ROOT / "scripts" / "chart-sign.sh"
CHART_PUBLISH = ROOT / "scripts" / "chart-publish.sh"
ASSEMBLE_RELEASE = ROOT / "scripts" / "assemble-release.sh"
VERIFY_RELEASE_TAG = ROOT / "scripts" / "verify-release-tag.py"
VERIFY_RELEASE = ROOT / "scripts" / "verify-release.py"
RUNTIME_SPECS = ROOT / "packages" / "runtime-specs"
CI_LOCAL = ROOT / "scripts" / "ci-local.sh"
CI_WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"
PROVIDER_WORKFLOW = ROOT / ".github" / "workflows" / "provider-release.yml"
GHCR_CLEANUP_WORKFLOW = ROOT / ".github" / "workflows" / "ghcr-cleanup.yml"
CHECK_ACTION_PINS = ROOT / "scripts" / "check-action-pins.py"
DIGEST = "sha256:" + "a" * 64

CHECKOUT = "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7"
UPLOAD_ARTIFACT = "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7"
DOWNLOAD_ARTIFACT = "actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333 # v8"
RUST_TOOLCHAIN = "dtolnay/rust-toolchain@be52e43a62bf64eb2a436df752ae83cd2f34e88b # 1.100"
SETUP_HELM = "azure/setup-helm@2f5e7bc67f1f9972ab16657bb795f36d8f04de0e # v5"
SETUP_GO = "actions/setup-go@d8cbb8045d7f43706b9177cceb36c1f91a6644d5 # v7"
SETUP_QEMU = "docker/setup-qemu-action@99012661954931238ded8c8b007157a8430204e1 # v4"
SETUP_BUILDX = "docker/setup-buildx-action@f87e5991a6d7451dcb8d9637bfbc97413f497069 # v4"
COSIGN_INSTALLER = "sigstore/cosign-installer@881c63bd87e38389154debd8331404ce7ca8a3ab # v4.1.4"
DOCKER_LOGIN = "docker/login-action@8aa5831fb8d48d8f76594c7ddde61ae58019f550 # v4"
TRIVY_ACTION = "aquasecurity/trivy-action@ed142fd0673e97e23eac54620cfb913e5ce36c25 # v0.36.0"


def check(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def executable(path: pathlib.Path) -> bool:
    return bool(path.stat().st_mode & stat.S_IXUSR)


def write_stub(path: pathlib.Path, name: str, log: pathlib.Path) -> None:
    statement = {
        "_type": "https://in-toto.io/Statement/v0.1",
        "predicateType": "https://cyclonedx.org/bom",
        "subject": [],
        "predicate": {"bomFormat": "CycloneDX", "specVersion": "1.5"},
    }
    payload = base64.b64encode(json.dumps(statement).encode()).decode()
    script = f"""#!/usr/bin/env bash
printf '%s\\n' "$0 $*" >> {str(log)!r}
if [ "$1" = "verify-attestation" ]; then
  printf '{{"payloadType":"application/vnd.in-toto+json","payload":"{payload}"}}\\n'
  exit 0
fi
if [ "$1" = "sign" ]; then
  exit 0
fi
if [ "$1" = "verify" ] || [ "$1" = "attest" ]; then
  exit 0
fi
exit 0
"""
    path.write_text(script)
    path.chmod(0o755)


def run_script(script: pathlib.Path, args: list[str], env: dict[str, str]) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["bash", str(script), *args],
        cwd=ROOT,
        env={**os.environ, **env},
        text=True,
        capture_output=True,
    )


def extract_changes_script(workflow_text: str) -> str:
    start_marker = "python3 - <<'PY' >> \"$GITHUB_OUTPUT\"\n"
    start = workflow_text.index(start_marker) + len(start_marker)
    end_marker = "\n          PY\n"
    end = workflow_text.index(end_marker, start)
    return textwrap.dedent(workflow_text[start:end])


def run_changes(script: str, cwd: pathlib.Path, env_extra: dict[str, str]) -> subprocess.CompletedProcess:
    env = {
        **os.environ,
        "EVENT_NAME": "workflow_dispatch",
        "BEFORE_SHA": "",
        "HEAD_SHA": "",
        "INPUT_IMAGES": "",
        "INPUT_FORCE_ALL": "",
    }
    env.update(env_extra)
    return subprocess.run(
        [sys.executable, "-c", script],
        cwd=cwd,
        env=env,
        text=True,
        capture_output=True,
    )


def changes_outputs(result: subprocess.CompletedProcess) -> dict[str, object]:
    values: dict[str, object] = {}
    for line in result.stdout.strip().splitlines():
        key, _, value = line.partition("=")
        values[key] = json.loads(value)
    return values


def main() -> int:
    workflow = WORKFLOW.read_text()
    release = RELEASE_WORKFLOW.read_text()
    chart_publish = CHART_PUBLISH.read_text()
    assemble_release = ASSEMBLE_RELEASE.read_text()
    ci_local = CI_LOCAL.read_text()
    ci_workflow = CI_WORKFLOW.read_text()
    provider_workflow = PROVIDER_WORKFLOW.read_text()
    cleanup_workflow = GHCR_CLEANUP_WORKFLOW.read_text()
    scripts = [COSIGN_RELEASE, RESOLVE_DIGEST, CHART_SIGN, CHART_PUBLISH]

    check(executable(COSIGN_RELEASE), "cosign-release.sh should be executable")
    check(executable(RESOLVE_DIGEST), "resolve-image-digest.sh should be executable")
    check(executable(CHART_SIGN), "chart-sign.sh should be executable")
    check(executable(VERIFY_RELEASE_TAG), "verify-release-tag.py should be executable")
    check(executable(VERIFY_RELEASE), "verify-release.py should be executable")
    check(executable(CHECK_ACTION_PINS), "check-action-pins.py should be executable")
    check("id-token: write" in workflow, "Images workflow needs id-token: write for keyless signing")
    check("packages: write" in workflow, "Images workflow needs packages: write")
    check(workflow.count(COSIGN_INSTALLER) == 5, "cosign should be installed in the 5 publishing jobs")
    check(workflow.count('scripts/cosign-release.sh sign "') == 5, "every publishing job should sign keyless")
    check(workflow.count('scripts/cosign-release.sh verify "') == 5, "every publishing job should verify the signature")
    check(workflow.count('scripts/cosign-release.sh attest-sbom "') == 5, "every publishing job should attest its CycloneDX SBOM")
    check(workflow.count('scripts/cosign-release.sh verify-sbom "') == 5, "every publishing job should verify the SBOM attestation")
    check(workflow.count("dist/sbom.cdx.json") >= 5, "every publishing job should attest the generated SBOM file")
    check(workflow.count("imagetools create") == 4, "image jobs should merge per-arch digests into multi-arch manifests")
    check(workflow.count("push-by-digest=true") == 4, "native arch builds should push by digest before merging")
    check(workflow.count("--cache-from") == 4 and workflow.count("--cache-to") == 4, "native arch builds should use registry cache")
    check("buildcache-${{ matrix.arch }}" in workflow and "buildcache-${{ matrix.tag }}-${{ matrix.arch }}" in workflow, "cache refs should be scoped per image and arch")
    check("ubuntu-24.04-arm" in workflow and SETUP_QEMU not in workflow, "Images should build arm64 natively on ubuntu-24.04-arm")
    check("containerimage.digest" in workflow, "image jobs should sign the merged manifest digest")
    check(workflow.count("scripts/resolve-image-digest.sh") == 4, "every merge step should resolve its digest with retry/validation")
    check("imagetools inspect --format" not in workflow, "merge steps should not read the pushed digest directly without retry")
    check("dist/build-${{ matrix.name }}.json" in workflow, "first-party builds should record buildx metadata")
    check("dist/build-rust-base.json" in workflow, "rust base build should record buildx metadata")
    check("dist/build-php-${{ matrix.tag }}.json" in workflow, "php base builds should record buildx metadata")
    check("dist/build-go-${{ matrix.tag }}.json" in workflow, "go base builds should record buildx metadata")
    check("scripts/chart-publish.sh" in workflow, "Images workflow should publish the chart")
    check("dist/chart-digest.txt" in workflow, "chart job should sign the digest written by chart-publish")
    check("ghcr.io/flakolefluk/stratus/charts/stratus@" in workflow, "chart job should sign the OCI chart digest")
    check("STRATUS_COSIGN_IDENTITY_REGEXP" in workflow, "workflow should pin the expected OIDC identity regexp")
    check("helm registry login ghcr.io" in workflow, "chart job should log in to GHCR with GITHUB_TOKEN")
    check(workflow.count(DOCKER_LOGIN) == 9, "build and publishing jobs should write GHCR docker auth")
    check(workflow.count("cancel-in-progress: false") == 9, "build/publish jobs should serialize per image and arch without canceling in-flight runs")
    check('-t "$image:main"' in workflow, "main branch builds should publish the moving main dev tag")
    check('-t "$image:sha-${GITHUB_SHA}"' in workflow, "runtime images should publish immutable full-SHA tags")
    check('-t "$image:${{ steps.version.outputs.version }}"' not in workflow, "runtime images must not publish mutable version tags from main")
    check("STRATUS_CHART_VERSION" in workflow, "chart job should publish a unique dev prerelease version")
    check("${base}-dev.g${GITHUB_SHA}" in workflow, "chart dev version should include the commit SHA")
    check('helm package "$CHART" --version "$VERSION"' in chart_publish, "chart-publish should honor the version override")
    check("group: image-${{ matrix.name }}-publish" in workflow, "first-party images should serialize per image across refs")
    check("group: image-${{ matrix.name }}-${{ matrix.arch }}-build" in workflow, "native builds should serialize per image/arch")
    check("group: image-rust-base-publish" in workflow, "rust base image should serialize")
    check("group: image-php-${{ matrix.tag }}-publish" in workflow, "php base images should serialize per tag")
    check("group: image-go-${{ matrix.tag }}-publish" in workflow, "go base images should serialize per tag")
    check("group: chart-publish" in workflow, "chart publishing should serialize")
    check("group: ci-${{ github.ref }}" in ci_workflow, "CI should cancel superseded runs on the same ref")
    check("cancel-in-progress: true" in ci_workflow, "CI should cancel previous in-flight run")
    check('"deploy/helm/**"' in workflow, "chart changes should trigger the Images workflow")
    check("chart=" in workflow, "changes job should expose a chart output")
    check("chart-digest.txt" in chart_publish, "chart-publish should persist the pushed digest")
    check("Digest: " in chart_publish, "chart-publish should parse helm push's digest line")
    check("scripts/test-release-publishing.py" in ci_local, "ci-local should run the release publishing test")
    check("test-release-publishing.py" in ci_workflow, "CI should run the release publishing test")

    # Runtime specs document the release-manifest digest pin keys used by the
    # control plane (rust / php-<version>-<server>) and the manifest env var.
    rust_spec = (RUNTIME_SPECS / "laravel-rust.yaml").read_text()
    php_spec = (RUNTIME_SPECS / "php-laravel.yaml").read_text()
    check("base_image_manifest_key: rust" in rust_spec, "Rust runtime spec base image manifest key")
    check("STRATUS_BASE_IMAGE_MANIFEST" in rust_spec, "Rust runtime spec documents the manifest env var")
    check(
        'base_image_manifest_key: "php-{php_version}-{server}"' in php_spec,
        "PHP runtime spec base image manifest key",
    )
    check("STRATUS_BASE_IMAGE_MANIFEST" in php_spec, "PHP runtime spec documents the manifest env var")

    # Images workflow_dispatch selection: explicit selectors, all, force_all,
    # changed-commit detection, and invalid selector rejection.
    changes_script = extract_changes_script(workflow)
    check("INPUT_IMAGES: ${{ inputs.images }}" in workflow, "Images changes job should receive the images dispatch input")
    check("INPUT_FORCE_ALL: ${{ inputs.force_all }}" in workflow, "Images changes job should receive the force_all dispatch input")
    check("type: boolean" in workflow and "default: false" in workflow, "force_all should be an opt-in boolean input")
    check("php:8.5-fpm" in workflow and "php:8.6-octane" in workflow, "dispatch selector help/validation should document PHP tags")
    check("go-base" in workflow and "go:1.27" in workflow, "dispatch selector help/validation should document Go base")

    with tempfile.TemporaryDirectory() as tmp:
        repo = pathlib.Path(tmp)

        def git(*args: str) -> None:
            subprocess.run(["git", *args], cwd=repo, check=True, text=True, capture_output=True)

        git("init", "-q")
        (repo / "README.md").write_text("root\n")
        git("add", ".")
        git("-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "root")
        root_sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip()

        # Explicit selection (spacing/commas, chart, single php tag).
        result = run_changes(
            changes_script, repo, {"EVENT_NAME": "workflow_dispatch", "INPUT_IMAGES": "gateway, php:8.6-octane, chart"}
        )
        check(result.returncode == 0, f"explicit selector should succeed: {result.stderr}")
        out = changes_outputs(result)
        check([e["name"] for e in out["first_party"]["include"]] == ["gateway"], f"unexpected first-party selection: {out}")
        check(out["has_first_party"] is True, "has_first_party should be true")
        check(
            [(e["name"], e["arch"], e["runner"]) for e in out["first_party_builds"]["include"]]
            == [("gateway", "amd64", "ubuntu-24.04"), ("gateway", "arm64", "ubuntu-24.04-arm")],
            "explicit selection should expand native build matrix per arch",
        )
        check(
            [(e["tag"], e["arch"]) for e in out["php_base_builds"]["include"]]
            == [("8.6-octane-trixie", "amd64"), ("8.6-octane-trixie", "arm64")],
            "php selection should expand native build matrix per arch",
        )
        check(out["rust_base"] is False, "rust_base should be false when not selected")
        check(out["has_go_base"] is False and out["go_base"]["include"] == [], "go_base should be false when not selected")
        check(out["has_php_base"] is True, "single php tag should set has_php_base")
        check([e["tag"] for e in out["php_base"]["include"]] == ["8.6-octane-trixie"], f"unexpected php selection: {out}")
        check(out["chart"] is True, "chart should be selected explicitly")

        # "all" selects every target and PHP base tag exactly once.
        result = run_changes(changes_script, repo, {"EVENT_NAME": "workflow_dispatch", "INPUT_IMAGES": "all"})
        check(result.returncode == 0, f"all selector should succeed: {result.stderr}")
        out = changes_outputs(result)
        check(
            [e["name"] for e in out["first_party"]["include"]]
            == ["control-plane", "operator", "gateway", "wake-proxy", "mcp"],
            "all should include every runtime image",
        )
        check(out["rust_base"] is True, "all should include rust base")
        check(len(out["first_party_builds"]["include"]) == 10, "all should expand five images x two arches")
        check(len(out["php_base_builds"]["include"]) == 8, "all should expand four PHP tags x two arches")
        check(
            [e["tag"] for e in out["go_base"]["include"]] == ["1.27-trixie"],
            "all should include the Go base image",
        )
        check(len(out["go_base_builds"]["include"]) == 2, "all should expand the Go base x two arches")
        check(out["has_go_base"] is True, "all should set has_go_base")
        check(
            [e["tag"] for e in out["php_base"]["include"]]
            == ["8.5-fpm-trixie", "8.6-fpm-trixie", "8.5-octane-trixie", "8.6-octane-trixie"],
            "all should include every PHP base image",
        )
        check(out["chart"] is True, "all should include the chart")

        # php-base alone selects all four PHP tags; rust-base selects rust only.
        result = run_changes(changes_script, repo, {"EVENT_NAME": "workflow_dispatch", "INPUT_IMAGES": "php-base,rust-base"})
        check(result.returncode == 0, f"php-base selector should succeed: {result.stderr}")
        out = changes_outputs(result)
        check(out["first_party"]["include"] == [], "php-base should not build runtime images")
        check(len(out["php_base"]["include"]) == 4, "php-base should build all four PHP tags")
        check(out["rust_base"] is True and out["chart"] is False, "php-base/rust-base flags mismatch")
        check(out["has_go_base"] is False and out["go_base"]["include"] == [], "php-base should not select go-base")

        # go-base selects the single Go tag; go:1.27 is the equivalent tag selector.
        for selector in ("go-base", "go:1.27"):
            result = run_changes(changes_script, repo, {"EVENT_NAME": "workflow_dispatch", "INPUT_IMAGES": selector})
            check(result.returncode == 0, f"{selector} selector should succeed: {result.stderr}")
            out = changes_outputs(result)
            check(out["first_party"]["include"] == [], f"{selector} should not build runtime images")
            check(
                [e["tag"] for e in out["go_base"]["include"]] == ["1.27-trixie"]
                and out["has_go_base"] is True,
                f"{selector} should select the Go base image",
            )
            check(
                out["rust_base"] is False and out["php_base"]["include"] == [] and out["chart"] is False,
                f"{selector} should only select the Go base image",
            )

        # force_all opts into the old dispatch behavior.
        result = run_changes(changes_script, repo, {"EVENT_NAME": "workflow_dispatch", "INPUT_FORCE_ALL": "true"})
        check(result.returncode == 0, f"force_all should succeed: {result.stderr}")
        out = changes_outputs(result)
        check(
            len(out["first_party"]["include"]) == 5
            and out["rust_base"]
            and len(out["php_base"]["include"]) == 4
            and len(out["go_base"]["include"]) == 1
            and out["chart"],
            "force_all should select everything",
        )

        # Unknown selectors fail closed with the valid list.
        result = run_changes(
            changes_script, repo, {"EVENT_NAME": "workflow_dispatch", "INPUT_IMAGES": "gateway,php:9.9-fpm"}
        )
        check(result.returncode != 0, "unknown selector should fail")
        check(
            "Unknown image selector" in result.stderr and "php:9.9-fpm" in result.stderr,
            f"unknown selector error should name the token: {result.stderr}",
        )

        # Default dispatch diffs HEAD^..HEAD (ignoring markdown), like a push.
        (repo / "apps" / "control-plane").mkdir(parents=True)
        (repo / "apps" / "control-plane" / "main.rs").write_text("fn main() {}\n")
        (repo / "deploy" / "helm" / "stratus").mkdir(parents=True)
        (repo / "deploy" / "helm" / "stratus" / "values.yaml").write_text("replicas: 1\n")
        (repo / "NOTES.md").write_text("docs only\n")
        git("add", ".")
        git("-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "control plane and chart")
        head_sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip()
        result = run_changes(changes_script, repo, {"EVENT_NAME": "workflow_dispatch", "HEAD_SHA": head_sha})
        check(result.returncode == 0, f"default dispatch change detection failed: {result.stderr}")
        out = changes_outputs(result)
        check(
            [e["name"] for e in out["first_party"]["include"]] == ["control-plane"],
            "default dispatch should only select control-plane",
        )
        check(
            out["rust_base"] is False
            and out["php_base"]["include"] == []
            and out["go_base"]["include"] == []
            and out["chart"] is True,
            "default dispatch should select only changed targets",
        )

        # Push path still uses the before..head diff.
        result = run_changes(changes_script, repo, {"EVENT_NAME": "push", "BEFORE_SHA": root_sha, "HEAD_SHA": head_sha})
        check(result.returncode == 0, f"push change detection failed: {result.stderr}")
        out = changes_outputs(result)
        check(
            [e["name"] for e in out["first_party"]["include"]] == ["control-plane"] and out["chart"] is True,
            "push detection should match the dispatch diff",
        )

        # Octane Dockerfile changes only the two Octane PHP tags.
        (repo / "deploy" / "images" / "php").mkdir(parents=True)
        (repo / "deploy" / "images" / "php" / "Dockerfile.octane").write_text("FROM scratch\n")
        git("add", ".")
        git("-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "octane")
        octane_sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip()
        result = run_changes(changes_script, repo, {"EVENT_NAME": "workflow_dispatch", "HEAD_SHA": octane_sha})
        check(result.returncode == 0, f"octane change detection failed: {result.stderr}")
        out = changes_outputs(result)
        check(
            [e["tag"] for e in out["php_base"]["include"]] == ["8.5-octane-trixie", "8.6-octane-trixie"],
            f"octane change should select only octane tags: {out}",
        )
        check(
            out["first_party"]["include"] == [] and out["chart"] is False and out["go_base"]["include"] == [],
            "octane change should not select runtime images, Go base, or chart",
        )

        # Go Dockerfile changes only the Go base image.
        (repo / "deploy" / "images" / "go").mkdir(parents=True)
        (repo / "deploy" / "images" / "go" / "Dockerfile").write_text("FROM scratch\n")
        git("add", ".")
        git("-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "go base")
        go_sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip()
        result = run_changes(changes_script, repo, {"EVENT_NAME": "workflow_dispatch", "HEAD_SHA": go_sha})
        check(result.returncode == 0, f"go change detection failed: {result.stderr}")
        out = changes_outputs(result)
        check(
            [e["tag"] for e in out["go_base"]["include"]] == ["1.27-trixie"]
            and out["has_go_base"] is True,
            f"go change should select the Go base image: {out}",
        )
        check(
            out["first_party"]["include"] == []
            and out["rust_base"] is False
            and out["php_base"]["include"] == []
            and out["chart"] is False,
            "go change should not select runtime images or chart",
        )

        # Dispatch on a root commit (no HEAD^) falls back to all targets.
        root_repo = repo / "root-only"
        root_repo.mkdir()
        subprocess.run(["git", "init", "-q"], cwd=root_repo, check=True)
        (root_repo / "README.md").write_text("root\n")
        subprocess.run(["git", "add", "."], cwd=root_repo, check=True)
        subprocess.run(
            ["git", "-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "root"],
            cwd=root_repo,
            check=True,
        )
        root_only_sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root_repo, text=True).strip()
        result = run_changes(changes_script, root_repo, {"EVENT_NAME": "workflow_dispatch", "HEAD_SHA": root_only_sha})
        check(result.returncode == 0, f"root commit dispatch failed: {result.stderr}")
        out = changes_outputs(result)
        check(
            len(out["first_party"]["include"]) == 5
            and out["rust_base"]
            and len(out["php_base"]["include"]) == 4
            and len(out["go_base"]["include"]) == 1
            and out["chart"],
            "root commit dispatch should fall back to all targets",
        )

    check(RELEASE_WORKFLOW.is_file(), "release.yml should exist")
    check('      - "v*"' in release, "release workflow should trigger on v* tags")
    check("verify-release-tag.py" in release, "release workflow should validate the tag against Chart.yaml")
    check("id-token: write" in release, "release workflow needs id-token: write for keyless signing")
    check("packages: write" in release, "release workflow needs packages: write")
    check("contents: write" in release, "release workflow needs contents: write for GitHub Releases")
    check(release.count(COSIGN_INSTALLER) == 3, "release workflow should install cosign in build and publish jobs")
    check(SETUP_QEMU not in release and "ubuntu-24.04-arm" in release, "release images should build arm64 natively")
    check("needs: [validate, images, chart]" in release, "release publish should wait for validate, images, and chart")
    for name, dockerfile in (
        ("control-plane", "apps/control-plane/Dockerfile"),
        ("operator", "services/operator/Dockerfile"),
        ("gateway", "services/gateway/Dockerfile"),
        ("wake-proxy", "services/wake-proxy/Dockerfile"),
        ("mcp", "apps/mcp/Dockerfile"),
    ):
        check(f"- name: {name}" in release, f"release matrix should build {name}")
        check(dockerfile in release, f"release matrix should reference {dockerfile}")
    check('-t "$image:$version"' in release, "release images should publish the immutable X.Y.Z tag")
    check('-t "$image:sha-${GITHUB_SHA}"' in release, "release images should also publish sha-<full SHA>")
    check('-t "$image:main"' not in release, "release workflow must not publish the main dev tag")
    check("STRATUS_CHART_VERSION: ${{ needs.validate.outputs.version }}" in release, "release chart should publish the X.Y.Z version")
    check("group: image-${{ matrix.name }}-publish" in release, "release images should serialize with main publishing")
    check("group: chart-publish" in release, "release chart should serialize with main chart publishing")
    check("workflows/release\\.yml@${{ github.ref }}" in release, "release artifacts should verify the tag workflow identity")
    check("workflows/images\\.yml@refs/heads/main" in release, "release should verify main-published base images with the main identity")
    check(executable(ASSEMBLE_RELEASE), "assemble-release.sh should be executable")
    check("bash scripts/assemble-release.sh" in release, "release should call assemble-release.sh")
    check("scripts/release-artifacts.py" in assemble_release, "assemble-release should package with release-artifacts.py")
    check("--tag \"$TAG\"" in assemble_release, "release manifest should record the tag")
    check("--commit \"$COMMIT\"" in assemble_release, "release manifest should record the commit")
    check("--chart \"$chart_reference\"" in assemble_release, "release manifest should record the chart digest")
    check("--image " in assemble_release and "\"${name}=${reference}\"" in assemble_release, "release manifest should record image digests")
    check("--base-image " in assemble_release, "release manifest should record base-image digests")
    for base in (
        "rust:1.100-trixie",
        "php:8.5-fpm-trixie",
        "php:8.5-octane-trixie",
        "php:8.6-fpm-trixie",
        "php:8.6-octane-trixie",
        "go:1.27-trixie",
    ):
        check(base in assemble_release, f"release should resolve base image {base}")
    check("gh release create \"$GITHUB_REF_NAME\" dist/release/*" in release, "release workflow should publish the GitHub Release")
    check("--verify-tag" in release, "release should verify the tag exists")
    publish_job = release[release.index("  publish:") :]
    check("scripts/verify-release.py dist/release" in publish_job, "release publish job should validate the assembled bundle with verify-release.py")
    check('--expect-version "$RELEASE_VERSION"' in publish_job, "release publish should pin the expected version")
    check('--expect-tag "$RELEASE_TAG"' in publish_job, "release publish should pin the expected tag")
    check('--expect-commit "$GITHUB_SHA"' in publish_job, "release publish should pin the expected commit")
    check(
        publish_job.index("scripts/verify-release.py") < publish_job.index('gh release create "$GITHUB_REF_NAME"'),
        "release should verify the assembled bundle before creating the GitHub Release",
    )
    check(DOWNLOAD_ARTIFACT in release, "release publish should download build artifacts")

    # Workflow snapshot: every external action is pinned to a commit SHA with
    # its human-readable version comment; bump these together with the pin.
    check(workflow.count(CHECKOUT) == 10, "Images should use the pinned checkout action")
    check(workflow.count(UPLOAD_ARTIFACT) == 9, "Images should use the pinned upload-artifact action")
    check(workflow.count(SETUP_QEMU) == 0, "Images should not use QEMU")
    check(workflow.count(SETUP_BUILDX) == 8, "Images should use the pinned Buildx action")
    check(workflow.count(SETUP_HELM) == 1, "Images should use the pinned Helm action")
    check(workflow.count(TRIVY_ACTION) == 4, "Images should scan images with the pinned Trivy action")
    check(release.count(CHECKOUT) == 5, "Release should use the pinned checkout action")
    check(release.count(UPLOAD_ARTIFACT) == 5, "Release should use the pinned upload-artifact action")
    check(release.count(SETUP_BUILDX) == 3, "Release should use the pinned Buildx action")
    check(release.count(SETUP_HELM) == 1, "Release should use the pinned Helm action")
    check(release.count(TRIVY_ACTION) == 1, "Release should scan images with the pinned Trivy action")
    check(provider_workflow.count(CHECKOUT) == 1, "Provider release should use the pinned checkout action")
    check(provider_workflow.count(SETUP_GO) == 1, "Provider release should use the pinned setup-go action")
    check(cleanup_workflow.count(CHECKOUT) == 1, "GHCR cleanup should use the pinned checkout action")
    check("workflow_dispatch:" in cleanup_workflow, "GHCR cleanup should be manually dispatched")
    check(ci_workflow.count(CHECKOUT) == 8, "CI should use the pinned checkout action")
    check(ci_workflow.count(RUST_TOOLCHAIN) == 3, "CI should use the pinned Rust toolchain action")
    check(ci_workflow.count(UPLOAD_ARTIFACT) == 2, "CI should use the pinned upload-artifact action")
    check(ci_workflow.count(SETUP_HELM) == 1, "CI should use the pinned Helm action")
    check(ci_workflow.count(SETUP_GO) == 1, "CI should use the pinned setup-go action")
    check(ci_workflow.count(TRIVY_ACTION) == 1, "CI should scan dependencies with the pinned Trivy action")
    check(
        "python3 scripts/check-action-pins.py" in ci_local,
        "ci-local should check that GitHub Actions are pinned to commit SHAs",
    )
    check(
        "python3 scripts/check-action-pins.py" in ci_workflow,
        "CI should check that GitHub Actions are pinned to commit SHAs",
    )
    pins_result = subprocess.run(
        [sys.executable, str(CHECK_ACTION_PINS)],
        cwd=ROOT,
        text=True,
        capture_output=True,
    )
    check(pins_result.returncode == 0, f"repository Actions pins failed: {pins_result.stderr}")
    check("action pins ok:" in pins_result.stdout, "pin checker should report success")

    with tempfile.TemporaryDirectory() as tmp:
        pins_root = pathlib.Path(tmp)
        wf_dir = pins_root / ".github" / "workflows"
        wf_dir.mkdir(parents=True)
        good = wf_dir / "good.yml"
        good.write_text(
            "jobs:\n"
            "  test:\n"
            "    steps:\n"
            f"      - uses: {CHECKOUT}\n"
            "      - uses: ./.github/actions/local\n"
        )
        good_run = subprocess.run(
            [sys.executable, str(CHECK_ACTION_PINS), "--root", str(pins_root)],
            text=True,
            capture_output=True,
        )
        check(good_run.returncode == 0, f"pinned fixture should pass: {good_run.stderr}")
        check("1 references" in good_run.stdout, "local action should not count as a remote reference")

        for name, contents, expected in (
            ("tag", "      - uses: actions/checkout@v7\n", "full 40-char"),
            ("short", "      - uses: actions/checkout@3d3c42e\n", "full 40-char"),
            ("nocomment", f"      - uses: {CHECKOUT.split(' # ')[0]}\n", "version comment"),
        ):
            bad = pins_root / ".github" / "workflows" / f"{name}.yml"
            bad.write_text("jobs:\n  test:\n    steps:\n" + contents)
            bad_run = subprocess.run(
                [sys.executable, str(CHECK_ACTION_PINS), "--root", str(pins_root)],
                text=True,
                capture_output=True,
            )
            check(bad_run.returncode != 0, f"pin fixture {name} should fail")
            check(expected in bad_run.stderr, f"pin fixture {name} should explain the failure")
            bad.unlink()

        conflict = wf_dir / "conflict.yml"
        conflict.write_text(
            "jobs:\n"
            "  test:\n"
            "    steps:\n"
            f"      - uses: actions/checkout@{'b' * 40} # v7\n"
        )
        conflict_run = subprocess.run(
            [sys.executable, str(CHECK_ACTION_PINS), "--root", str(pins_root)],
            text=True,
            capture_output=True,
        )
        check(conflict_run.returncode != 0, "inconsistent action pins should fail")
        check("pinned to" in conflict_run.stderr, "inconsistent pins should name both pins")
        conflict.unlink()

    tag_result = subprocess.run(
        [sys.executable, str(VERIFY_RELEASE_TAG), "--tag", "v0.5.0", "--chart", str(ROOT / "deploy/helm/stratus/Chart.yaml")],
        cwd=ROOT,
        text=True,
        capture_output=True,
    )
    check(tag_result.returncode == 0, f"verify-release-tag should accept v0.5.0: {tag_result.stderr}")
    check(tag_result.stdout.strip() == "0.5.0", f"unexpected release version output: {tag_result.stdout!r}")
    with tempfile.TemporaryDirectory() as tmp:
        chart = pathlib.Path(tmp) / "Chart.yaml"
        chart.write_text('apiVersion: v2\nversion: 0.2.0\n')
        mismatch = subprocess.run(
            [sys.executable, str(VERIFY_RELEASE_TAG), "--tag", "v0.5.0", "--chart", str(chart)],
            cwd=ROOT,
            text=True,
            capture_output=True,
        )
        check(mismatch.returncode != 0, "verify-release-tag should reject a tag that does not match Chart.yaml")
        check("does not match" in mismatch.stderr, "mismatch error should explain the Chart.yaml version")
        invalid = subprocess.run(
            [sys.executable, str(VERIFY_RELEASE_TAG), "--tag", "v0.1", "--chart", str(chart)],
            cwd=ROOT,
            text=True,
            capture_output=True,
        )
        check(invalid.returncode != 0, "verify-release-tag should reject a non-semver tag")

    for script in scripts + [ASSEMBLE_RELEASE]:
        check(subprocess.run(["bash", "-n", str(script)]).returncode == 0, f"{script.name} has invalid shell syntax")

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = pathlib.Path(tmp)
        attempts = tmp_path / "attempts"
        docker_stub = tmp_path / "docker-retry"
        docker_stub.write_text(
            "#!/usr/bin/env bash\n"
            f"count=$(cat {str(attempts)!r} 2>/dev/null || echo 0)\n"
            "count=$((count + 1))\n"
            f"printf '%s' \"$count\" > {str(attempts)!r}\n"
            "if [ \"$count\" -lt 3 ]; then\n"
            "  echo 'not found' >&2\n"
            "  exit 1\n"
            "fi\n"
            "printf '%s\\n' '" + DIGEST + "'\n"
        )
        docker_stub.chmod(0o755)
        result = subprocess.run(
            [str(RESOLVE_DIGEST), "ghcr.io/flakolefluk/stratus/operator:sha-test"],
            env={
                **os.environ,
                "STRATUS_DOCKER": str(docker_stub),
                "STRATUS_DIGEST_ATTEMPTS": "5",
                "STRATUS_DIGEST_DELAY_SECONDS": "0",
            },
            text=True,
            capture_output=True,
        )
        check(result.returncode == 0, f"resolve-image-digest should retry: {result.stderr}")
        check(result.stdout.strip() == DIGEST, f"unexpected resolved digest: {result.stdout!r}")
        check(attempts.read_text().strip() == "3", "resolve-image-digest should stop after success")
        check("attempt 1/5" in result.stderr and "attempt 2/5" in result.stderr, "retry attempts should be logged")

        bad_stub = tmp_path / "docker-bad"
        bad_stub.write_text("#!/usr/bin/env bash\nprintf '%s\\n' 'sha256:not-a-digest'\n")
        bad_stub.chmod(0o755)
        result = subprocess.run(
            [str(RESOLVE_DIGEST), "ghcr.io/flakolefluk/stratus/operator:sha-test"],
            env={
                **os.environ,
                "STRATUS_DOCKER": str(bad_stub),
                "STRATUS_DIGEST_ATTEMPTS": "2",
                "STRATUS_DIGEST_DELAY_SECONDS": "0",
            },
            text=True,
            capture_output=True,
        )
        check(result.returncode != 0, "resolve-image-digest should reject an invalid digest")
        check(result.stdout.strip() == "", "invalid digest should not be printed")
        check("could not resolve a sha256 digest" in result.stderr, "failure should explain the missing digest")

        result = subprocess.run([str(RESOLVE_DIGEST)], text=True, capture_output=True)
        check(result.returncode == 2, "resolve-image-digest without a reference should fail with usage")

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = pathlib.Path(tmp)
        log = tmp_path / "cosign.log"
        stub = tmp_path / "cosign"
        write_stub(stub, "cosign", log)
        base_env = {"STRATUS_COSIGN": str(stub)}

        result = run_script(COSIGN_RELEASE, [], base_env)
        check(result.returncode == 2, "cosign-release without arguments should fail with usage")
        result = run_script(COSIGN_RELEASE, ["bogus", f"ghcr.io/flakolefluk/stratus/control-plane@{DIGEST}"], base_env)
        check(result.returncode == 2, "unknown cosign-release action should fail")
        result = run_script(COSIGN_RELEASE, ["attest-sbom", f"ghcr.io/flakolefluk/stratus/control-plane@{DIGEST}"], base_env)
        check(result.returncode == 2, "attest-sbom without a predicate file should fail")

        log.write_text("")
        reference = f"ghcr.io/flakolefluk/stratus/control-plane@{DIGEST}"
        result = run_script(COSIGN_RELEASE, ["sign", reference], base_env)
        check(result.returncode == 0, f"keyless sign failed: {result.stderr}")
        result = run_script(COSIGN_RELEASE, ["verify", reference], base_env)
        check(result.returncode == 0, f"keyless verify failed: {result.stderr}")
        calls = log.read_text().splitlines()
        check(len(calls) == 2, "expected one sign and one verify call")
        check(calls[0] == f"{stub} sign --yes {reference}", f"unexpected sign args: {calls[0]}")
        expected_verify = (
            f"{stub} verify {reference} "
            r"--certificate-identity-regexp ^https://github\.com/flakolefluk/stratus/\.github/workflows/images\.yml@refs/heads/main$ "
            "--certificate-oidc-issuer https://token.actions.githubusercontent.com"
        )
        check(calls[1] == expected_verify, f"unexpected verify args: {calls[1]}")

        predicate_path = str(tmp_path / "sbom.cdx.json")
        log.write_text("")
        result = run_script(COSIGN_RELEASE, ["attest-sbom", reference, predicate_path], base_env)
        check(result.returncode == 0, f"keyless attest failed: {result.stderr}")
        calls = log.read_text().splitlines()
        check(
            calls == [f"{stub} attest --yes --type cyclonedx --predicate {predicate_path} {reference}"],
            f"unexpected keyless attest args: {calls}",
        )

        log.write_text("")
        result = run_script(COSIGN_RELEASE, ["verify-sbom", reference], base_env)
        check(result.returncode == 0, f"keyless verify-sbom failed: {result.stderr}")
        calls = log.read_text().splitlines()
        expected_verify_sbom = (
            f"{stub} verify-attestation --type cyclonedx "
            r"--certificate-identity-regexp ^https://github\.com/flakolefluk/stratus/\.github/workflows/images\.yml@refs/heads/main$ "
            "--certificate-oidc-issuer https://token.actions.githubusercontent.com "
            f"{reference}"
        )
        check(calls == [expected_verify_sbom], f"unexpected keyless verify-sbom args: {calls}")

        log.write_text("")
        env = {
            **base_env,
            "STRATUS_COSIGN_IDENTITY_REGEXP": "^https://github\\.com/example/fork/\\.github/workflows/images\\.yml@refs/heads/main$",
            "STRATUS_COSIGN_OIDC_ISSUER": "https://issuer.example.test",
        }
        result = run_script(COSIGN_RELEASE, ["verify", reference], env)
        check(result.returncode == 0, "keyless verify with override failed")
        calls = log.read_text().splitlines()
        check("--certificate-identity-regexp ^https://github\\.com/example/fork/" in calls[0], "identity override not used")
        check("--certificate-oidc-issuer https://issuer.example.test" in calls[0], "issuer override not used")

        log.write_text("")
        local_reference = f"127.0.0.1:5050/stratus/rust@{DIGEST}"
        result = run_script(COSIGN_RELEASE, ["sign", local_reference], base_env)
        check(result.returncode == 0, "local registry sign failed")
        calls = log.read_text().splitlines()
        check("--allow-insecure-registry" in calls[0], "localhost registry should allow insecure connections")

        key = tmp_path / "cosign.key"
        public = tmp_path / "cosign.pub"
        key.write_text("key")
        public.write_text("pub")
        log.write_text("")
        env = {
            **base_env,
            "STRATUS_COSIGN_KEY": str(key),
            "STRATUS_COSIGN_PASSWORD": "pw",
        }
        result = run_script(COSIGN_RELEASE, ["sign", local_reference], env)
        check(result.returncode == 0, f"key sign failed: {result.stderr}")
        result = run_script(COSIGN_RELEASE, ["verify", local_reference], env)
        check(result.returncode == 0, f"key verify failed: {result.stderr}")
        calls = log.read_text().splitlines()
        check(f"{stub} sign --key {key} --yes --tlog-upload=false --allow-insecure-registry {local_reference}" == calls[0], f"unexpected key sign args: {calls[0]}")
        check(calls[1] == f"{stub} verify --key {public} --insecure-ignore-tlog=true --allow-insecure-registry {local_reference}", f"unexpected key verify args: {calls[1]}")

        log.write_text("")
        result = run_script(COSIGN_RELEASE, ["attest-sbom", local_reference, predicate_path], env)
        check(result.returncode == 0, f"key attest failed: {result.stderr}")
        calls = log.read_text().splitlines()
        check(
            calls == [f"{stub} attest --key {key} --yes --tlog-upload=false --allow-insecure-registry --type cyclonedx --predicate {predicate_path} {local_reference}"],
            f"unexpected key attest args: {calls}",
        )

        log.write_text("")
        result = run_script(COSIGN_RELEASE, ["verify-sbom", local_reference], env)
        check(result.returncode == 0, f"key verify-sbom failed: {result.stderr}")
        calls = log.read_text().splitlines()
        check(
            calls == [f"{stub} verify-attestation --key {public} --insecure-ignore-tlog=true --allow-insecure-registry --type cyclonedx {local_reference}"],
            f"unexpected key verify-sbom args: {calls}",
        )

        bad_stub = tmp_path / "cosign-bad"
        bad_stub.write_text(
            "#!/usr/bin/env bash\n"
            "printf '%s\\n' '{\"payloadType\":\"application/vnd.in-toto+json\",\"payload\":\"e30=\"}'\n"
            "exit 0\n"
        )
        bad_stub.chmod(0o755)
        result = run_script(COSIGN_RELEASE, ["verify-sbom", local_reference], {**base_env, "STRATUS_COSIGN": str(bad_stub)})
        check(result.returncode != 0, "verify-sbom should reject an attestation without a CycloneDX SBOM")

        # chart-sign.sh keyless delegates to cosign-release.sh.
        log.write_text("")
        env = {
            **base_env,
            "STRATUS_COSIGN_KEYLESS": "1",
            "STRATUS_CHART_REGISTRY": "127.0.0.1:5050/stratus",
        }
        result = run_script(CHART_SIGN, [], env)
        check(result.returncode == 0, f"chart-sign keyless failed: {result.stderr}")
        calls = log.read_text().splitlines()
        check(len(calls) == 2, "chart-sign keyless should sign and verify")
        check("--certificate-identity-regexp" in calls[1], "chart keyless verify should pin identity")
        check("--allow-insecure-registry" in calls[0], "local chart registry should allow insecure connections")

        # chart-sign.sh key mode keeps offline local key behavior.
        log.write_text("")
        env = {
            **base_env,
            "STRATUS_CHART_REGISTRY": "127.0.0.1:5050/stratus",
            "STRATUS_COSIGN_KEY": str(key),
            "STRATUS_COSIGN_PUB": str(public),
            "STRATUS_COSIGN_PASSWORD": "pw",
        }
        result = run_script(CHART_SIGN, [], env)
        check(result.returncode == 0, f"chart-sign key failed: {result.stderr}")
        calls = log.read_text().splitlines()
        check(f"{stub} sign --key {key} --yes --tlog-upload=false --allow-insecure-registry 127.0.0.1:5050/stratus/stratus:0.5.0" == calls[0], f"unexpected chart key sign args: {calls[0]}")
        check(f"{stub} verify --key {public} --insecure-ignore-tlog=true --allow-insecure-registry 127.0.0.1:5050/stratus/stratus:0.5.0" == calls[1], f"unexpected chart key verify args: {calls[1]}")

        # assemble-release.sh verifies release images/chart with the release
        # identity, verifies main-published base images with the main identity,
        # and writes the release manifest with pinned digests.
        asm_log = tmp_path / "assemble.log"
        asm_dir = tmp_path / "assemble"
        artifacts = asm_dir / "artifacts"
        (artifacts / "release-chart").mkdir(parents=True)
        image_digests = {
            "control-plane": "sha256:" + "1" * 64,
            "operator": "sha256:" + "2" * 64,
            "gateway": "sha256:" + "3" * 64,
            "wake-proxy": "sha256:" + "4" * 64,
            "mcp": "sha256:" + "a" * 64,
        }
        base_images = {
            "rust": ("rust:1.100-trixie", "sha256:" + "5" * 64),
            "php-8.5-fpm": ("php:8.5-fpm-trixie", "sha256:" + "6" * 64),
            "php-8.5-octane": ("php:8.5-octane-trixie", "sha256:" + "7" * 64),
            "php-8.6-fpm": ("php:8.6-fpm-trixie", "sha256:" + "8" * 64),
            "php-8.6-octane": ("php:8.6-octane-trixie", "sha256:" + "9" * 64),
            "go": ("go:1.27-trixie", "sha256:" + "b" * 64),
        }
        chart_digest = "sha256:" + "c" * 64
        for name, digest in image_digests.items():
            build_dir = artifacts / f"release-build-{name}"
            build_dir.mkdir()
            (build_dir / f"build-{name}.json").write_text(
                json.dumps({"containerimage.digest": digest})
            )
        (artifacts / "release-chart" / "chart-digest.txt").write_text(chart_digest + "\n")
        (artifacts / "release-chart" / "stratus-9.9.9.tgz").write_bytes(b"fake-chart")
        (artifacts / "release-chart" / "stratus-docs-9.9.9.tar.gz").write_bytes(b"fake-docs")

        docker_stub = tmp_path / "docker"
        docker_stub.write_text(
            f"""#!/usr/bin/env bash
printf 'docker %s\\n' "$*" >> {str(asm_log)!r}
case "$*" in
  *rust:1.100-trixie*) printf '%s' {base_images["rust"][1]!r} ;;
  *php:8.5-fpm-trixie*) printf '%s' {base_images["php-8.5-fpm"][1]!r} ;;
  *php:8.5-octane-trixie*) printf '%s' {base_images["php-8.5-octane"][1]!r} ;;
  *php:8.6-fpm-trixie*) printf '%s' {base_images["php-8.6-fpm"][1]!r} ;;
  *php:8.6-octane-trixie*) printf '%s' {base_images["php-8.6-octane"][1]!r} ;;
  *go:1.27-trixie*) printf '%s' {base_images["go"][1]!r} ;;
  *) exit 1 ;;
esac
"""
        )
        docker_stub.chmod(0o755)
        payload = base64.b64encode(
            json.dumps(
                {
                    "_type": "https://in-toto.io/Statement/v0.1",
                    "predicateType": "https://cyclonedx.org/bom",
                    "subject": [],
                    "predicate": {"bomFormat": "CycloneDX", "specVersion": "1.5"},
                }
            ).encode()
        ).decode()
        cosign_stub = tmp_path / "cosign-release-stub"
        cosign_stub.write_text(
            f"""#!/usr/bin/env bash
printf '%s | %s\\n' "${{STRATUS_COSIGN_IDENTITY_REGEXP:-}}" "$*" >> {str(asm_log)!r}
if [ "$1" = "verify-attestation" ]; then
  printf '{{"payloadType":"application/vnd.in-toto+json","payload":"{payload}"}}\\n'
fi
exit 0
"""
        )
        cosign_stub.chmod(0o755)
        asm_env = {
            **os.environ,
            "PATH": f"{tmp_path}:{os.environ['PATH']}",
            "STRATUS_COSIGN": str(cosign_stub),
            "STRATUS_RELEASE_ARTIFACTS": str(artifacts),
            "STRATUS_RELEASE_OUTPUT": str(asm_dir / "release"),
            "RELEASE_VERSION": "9.9.9",
            "RELEASE_TAG": "v9.9.9",
            "RELEASE_COMMIT": "e" * 40,
            "RELEASE_IDENTITY": "^release-identity$",
            "MAIN_IDENTITY": "^main-identity$",
        }
        result = subprocess.run(
            ["bash", str(ASSEMBLE_RELEASE)], cwd=ROOT, env=asm_env, text=True, capture_output=True
        )
        check(result.returncode == 0, f"assemble-release failed: {result.stderr}")
        manifest = json.loads((asm_dir / "release" / "release-manifest.json").read_text())
        release_meta = manifest["release"]
        check(release_meta["tag"] == "v9.9.9", "release manifest tag mismatch")
        check(release_meta["commit"] == "e" * 40, "release manifest commit mismatch")
        check(set(release_meta["images"]) == set(image_digests), "release manifest images mismatch")
        for name, digest in image_digests.items():
            expected = f"ghcr.io/flakolefluk/stratus/{name}@{digest}"
            check(
                release_meta["images"][name] == {"reference": expected, "digest": digest},
                f"unexpected image metadata for {name}: {release_meta['images'].get(name)}",
            )
        expected_chart = f"ghcr.io/flakolefluk/stratus/charts/stratus@{chart_digest}"
        check(
            release_meta["chart"] == {"reference": expected_chart, "digest": chart_digest},
            f"unexpected chart metadata: {release_meta.get('chart')}",
        )
        check(len(release_meta["base_images"]) == 6, "release manifest should list all six base images")
        for name, (tag, digest) in base_images.items():
            expected = f"ghcr.io/flakolefluk/stratus/{tag}@{digest}"
            check(
                release_meta["base_images"][name] == {"reference": expected, "digest": digest},
                f"unexpected base image metadata for {name}: {release_meta['base_images'].get(name)}",
            )
        check((asm_dir / "release" / "stratus-9.9.9-release.tar.gz").is_file(), "release bundle missing")
        cosign_calls = [line for line in asm_log.read_text().splitlines() if " | " in line]
        release_calls = [line for line in cosign_calls if line.startswith("^release-identity$ | ")]
        main_calls = [line for line in cosign_calls if line.startswith("^main-identity$ | ")]
        check(len(cosign_calls) == 24, f"expected 24 verification calls, got {len(cosign_calls)}")
        check(len(release_calls) == 12, "release images and chart should verify with the release identity")
        check(len(main_calls) == 12, "base images should verify with the main images identity")
        for target in (asm_dir / "release", asm_dir / "release" / "stratus-9.9.9-release.tar.gz"):
            verify_result = subprocess.run(
                [
                    sys.executable,
                    str(VERIFY_RELEASE),
                    str(target),
                    "--expect-version",
                    "9.9.9",
                    "--expect-tag",
                    "v9.9.9",
                    "--expect-commit",
                    "e" * 40,
                ],
                cwd=ROOT,
                text=True,
                capture_output=True,
            )
            check(
                verify_result.returncode == 0,
                f"verify-release.py should accept the assembled {target.name}: {verify_result.stderr}",
            )
            check(
                "verified release v9.9.9" in verify_result.stdout,
                f"unexpected verify-release output for {target.name}",
            )

    print("release publishing checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
