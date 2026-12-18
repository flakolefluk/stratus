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

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "images.yml"
RELEASE_WORKFLOW = ROOT / ".github" / "workflows" / "release.yml"
COSIGN_RELEASE = ROOT / "scripts" / "cosign-release.sh"
CHART_SIGN = ROOT / "scripts" / "chart-sign.sh"
CHART_PUBLISH = ROOT / "scripts" / "chart-publish.sh"
ASSEMBLE_RELEASE = ROOT / "scripts" / "assemble-release.sh"
VERIFY_RELEASE_TAG = ROOT / "scripts" / "verify-release-tag.py"
VERIFY_RELEASE = ROOT / "scripts" / "verify-release.py"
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


def main() -> int:
    workflow = WORKFLOW.read_text()
    release = RELEASE_WORKFLOW.read_text()
    chart_publish = CHART_PUBLISH.read_text()
    assemble_release = ASSEMBLE_RELEASE.read_text()
    ci_local = CI_LOCAL.read_text()
    ci_workflow = CI_WORKFLOW.read_text()
    provider_workflow = PROVIDER_WORKFLOW.read_text()
    cleanup_workflow = GHCR_CLEANUP_WORKFLOW.read_text()
    scripts = [COSIGN_RELEASE, CHART_SIGN, CHART_PUBLISH]

    check(executable(COSIGN_RELEASE), "cosign-release.sh should be executable")
    check(executable(CHART_SIGN), "chart-sign.sh should be executable")
    check(executable(VERIFY_RELEASE_TAG), "verify-release-tag.py should be executable")
    check(executable(VERIFY_RELEASE), "verify-release.py should be executable")
    check(executable(CHECK_ACTION_PINS), "check-action-pins.py should be executable")
    check("id-token: write" in workflow, "Images workflow needs id-token: write for keyless signing")
    check("packages: write" in workflow, "Images workflow needs packages: write")
    check(workflow.count(COSIGN_INSTALLER) == 4, "cosign should be installed in the 4 publishing jobs")
    check(workflow.count('scripts/cosign-release.sh sign "') == 4, "every publishing job should sign keyless")
    check(workflow.count('scripts/cosign-release.sh verify "') == 4, "every publishing job should verify the signature")
    check(workflow.count('scripts/cosign-release.sh attest-sbom "') == 4, "every publishing job should attest its CycloneDX SBOM")
    check(workflow.count('scripts/cosign-release.sh verify-sbom "') == 4, "every publishing job should verify the SBOM attestation")
    check(workflow.count("dist/sbom.cdx.json") >= 4, "every publishing job should attest the generated SBOM file")
    check(workflow.count("containerimage.digest") == 3, "image jobs should sign the pushed manifest digest")
    check("dist/build-${{ matrix.name }}.json" in workflow, "first-party builds should record buildx metadata")
    check("dist/build-rust-base.json" in workflow, "rust base build should record buildx metadata")
    check("dist/build-php-${{ matrix.tag }}.json" in workflow, "php base builds should record buildx metadata")
    check("scripts/chart-publish.sh" in workflow, "Images workflow should publish the chart")
    check("dist/chart-digest.txt" in workflow, "chart job should sign the digest written by chart-publish")
    check("ghcr.io/flakolefluk/stratus/charts/stratus@" in workflow, "chart job should sign the OCI chart digest")
    check("STRATUS_COSIGN_IDENTITY_REGEXP" in workflow, "workflow should pin the expected OIDC identity regexp")
    check("helm registry login ghcr.io" in workflow, "chart job should log in to GHCR with GITHUB_TOKEN")
    check(workflow.count(DOCKER_LOGIN) == 4, "every publishing job should write GHCR docker auth for cosign")
    check(workflow.count("cancel-in-progress: false") >= 4, "publishing jobs should serialize per image without canceling in-flight runs")
    check('-t "$image:main"' in workflow, "main branch builds should publish the moving main dev tag")
    check('-t "$image:sha-${GITHUB_SHA}"' in workflow, "runtime images should publish immutable full-SHA tags")
    check('-t "$image:${{ steps.version.outputs.version }}"' not in workflow, "runtime images must not publish mutable version tags from main")
    check("STRATUS_CHART_VERSION" in workflow, "chart job should publish a unique dev prerelease version")
    check("${base}-dev.g${GITHUB_SHA}" in workflow, "chart dev version should include the commit SHA")
    check('helm package "$CHART" --version "$VERSION"' in chart_publish, "chart-publish should honor the version override")
    check("group: image-${{ matrix.name }}-publish" in workflow, "first-party images should serialize per image across refs")
    check("group: image-rust-base-publish" in workflow, "rust base image should serialize")
    check("group: image-php-${{ matrix.tag }}-publish" in workflow, "php base images should serialize per tag")
    check("group: chart-publish" in workflow, "chart publishing should serialize")
    check("group: ci-${{ github.ref }}" in ci_workflow, "CI should cancel superseded runs on the same ref")
    check("cancel-in-progress: true" in ci_workflow, "CI should cancel previous in-flight run")
    check('"deploy/helm/**"' in workflow, "chart changes should trigger the Images workflow")
    check("chart=" in workflow, "changes job should expose a chart output")
    check("chart-digest.txt" in chart_publish, "chart-publish should persist the pushed digest")
    check("Digest: " in chart_publish, "chart-publish should parse helm push's digest line")
    check("scripts/test-release-publishing.py" in ci_local, "ci-local should run the release publishing test")
    check("test-release-publishing.py" in ci_workflow, "CI should run the release publishing test")

    check(RELEASE_WORKFLOW.is_file(), "release.yml should exist")
    check('      - "v*"' in release, "release workflow should trigger on v* tags")
    check("verify-release-tag.py" in release, "release workflow should validate the tag against Chart.yaml")
    check("id-token: write" in release, "release workflow needs id-token: write for keyless signing")
    check("packages: write" in release, "release workflow needs packages: write")
    check("contents: write" in release, "release workflow needs contents: write for GitHub Releases")
    check(release.count(COSIGN_INSTALLER) == 3, "release workflow should install cosign in build and publish jobs")
    check(SETUP_QEMU in release, "release images should build multi-arch")
    check("needs: [validate, images, chart]" in release, "release publish should wait for validate, images, and chart")
    for name, dockerfile in (
        ("control-plane", "apps/control-plane/Dockerfile"),
        ("operator", "services/operator/Dockerfile"),
        ("gateway", "services/gateway/Dockerfile"),
        ("wake-proxy", "services/wake-proxy/Dockerfile"),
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
        "rust:1.100-bookworm",
        "php:8.5-fpm-bookworm",
        "php:8.5-octane-bookworm",
        "php:8.6-fpm-bookworm",
        "php:8.6-octane-bookworm",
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
    check(workflow.count(CHECKOUT) == 5, "Images should use the pinned checkout action")
    check(workflow.count(UPLOAD_ARTIFACT) == 4, "Images should use the pinned upload-artifact action")
    check(workflow.count(SETUP_QEMU) == 3, "Images should use the pinned QEMU action")
    check(workflow.count(SETUP_BUILDX) == 3, "Images should use the pinned Buildx action")
    check(workflow.count(SETUP_HELM) == 1, "Images should use the pinned Helm action")
    check(workflow.count(TRIVY_ACTION) == 3, "Images should scan images with the pinned Trivy action")
    check(release.count(CHECKOUT) == 4, "Release should use the pinned checkout action")
    check(release.count(UPLOAD_ARTIFACT) == 4, "Release should use the pinned upload-artifact action")
    check(release.count(SETUP_BUILDX) == 2, "Release should use the pinned Buildx action")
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
        [sys.executable, str(VERIFY_RELEASE_TAG), "--tag", "v0.1.0", "--chart", str(ROOT / "deploy/helm/stratus/Chart.yaml")],
        cwd=ROOT,
        text=True,
        capture_output=True,
    )
    check(tag_result.returncode == 0, f"verify-release-tag should accept v0.1.0: {tag_result.stderr}")
    check(tag_result.stdout.strip() == "0.1.0", f"unexpected release version output: {tag_result.stdout!r}")
    with tempfile.TemporaryDirectory() as tmp:
        chart = pathlib.Path(tmp) / "Chart.yaml"
        chart.write_text('apiVersion: v2\nversion: 0.1.0\n')
        mismatch = subprocess.run(
            [sys.executable, str(VERIFY_RELEASE_TAG), "--tag", "v0.2.0", "--chart", str(chart)],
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
        check(f"{stub} sign --key {key} --yes --tlog-upload=false --allow-insecure-registry 127.0.0.1:5050/stratus/stratus:0.1.0" == calls[0], f"unexpected chart key sign args: {calls[0]}")
        check(f"{stub} verify --key {public} --insecure-ignore-tlog=true --allow-insecure-registry 127.0.0.1:5050/stratus/stratus:0.1.0" == calls[1], f"unexpected chart key verify args: {calls[1]}")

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
        }
        base_images = {
            "rust": ("rust:1.100-bookworm", "sha256:" + "5" * 64),
            "php-8.5-fpm": ("php:8.5-fpm-bookworm", "sha256:" + "6" * 64),
            "php-8.5-octane": ("php:8.5-octane-bookworm", "sha256:" + "7" * 64),
            "php-8.6-fpm": ("php:8.6-fpm-bookworm", "sha256:" + "8" * 64),
            "php-8.6-octane": ("php:8.6-octane-bookworm", "sha256:" + "9" * 64),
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
  *rust:1.100-bookworm*) printf '%s' {base_images["rust"][1]!r} ;;
  *php:8.5-fpm-bookworm*) printf '%s' {base_images["php-8.5-fpm"][1]!r} ;;
  *php:8.5-octane-bookworm*) printf '%s' {base_images["php-8.5-octane"][1]!r} ;;
  *php:8.6-fpm-bookworm*) printf '%s' {base_images["php-8.6-fpm"][1]!r} ;;
  *php:8.6-octane-bookworm*) printf '%s' {base_images["php-8.6-octane"][1]!r} ;;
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
        check(len(release_meta["base_images"]) == 5, "release manifest should list all five base images")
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
        check(len(cosign_calls) == 20, f"expected 20 verification calls, got {len(cosign_calls)}")
        check(len(release_calls) == 10, "release images and chart should verify with the release identity")
        check(len(main_calls) == 10, "base images should verify with the main images identity")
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
