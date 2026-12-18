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
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "images.yml"
COSIGN_RELEASE = ROOT / "scripts" / "cosign-release.sh"
CHART_SIGN = ROOT / "scripts" / "chart-sign.sh"
CHART_PUBLISH = ROOT / "scripts" / "chart-publish.sh"
CI_LOCAL = ROOT / "scripts" / "ci-local.sh"
CI_WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"
DIGEST = "sha256:" + "a" * 64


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
    chart_publish = CHART_PUBLISH.read_text()
    ci_local = CI_LOCAL.read_text()
    ci_workflow = CI_WORKFLOW.read_text()
    scripts = [COSIGN_RELEASE, CHART_SIGN, CHART_PUBLISH]

    check(executable(COSIGN_RELEASE), "cosign-release.sh should be executable")
    check(executable(CHART_SIGN), "chart-sign.sh should be executable")
    check("id-token: write" in workflow, "Images workflow needs id-token: write for keyless signing")
    check("packages: write" in workflow, "Images workflow needs packages: write")
    check(workflow.count("sigstore/cosign-installer@v4.1.4") == 4, "cosign should be installed in the 4 publishing jobs")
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
    check(workflow.count("docker/login-action@v4") == 4, "every publishing job should write GHCR docker auth for cosign")
    check(workflow.count("cancel-in-progress: false") >= 4, "publishing jobs should serialize per image without canceling in-flight runs")
    check('-t "$image:main"' in workflow, "main branch builds should publish the moving main dev tag")
    check('-t "$image:sha-${GITHUB_SHA}"' in workflow, "runtime images should publish immutable full-SHA tags")
    check('-t "$image:${{ steps.version.outputs.version }}"' not in workflow, "runtime images must not publish mutable version tags from main")
    check("STRATUS_CHART_VERSION" in workflow, "chart job should publish a unique dev prerelease version")
    check("${base}-dev.g${GITHUB_SHA}" in workflow, "chart dev version should include the commit SHA")
    check('helm package "$CHART" --version "$VERSION"' in chart_publish, "chart-publish should honor the version override")
    check("group: image-${{ matrix.name }}-${{ github.ref }}" in workflow, "first-party images should serialize per image")
    check("group: image-rust-base-${{ github.ref }}" in workflow, "rust base image should serialize")
    check("group: image-php-${{ matrix.tag }}-${{ github.ref }}" in workflow, "php base images should serialize per tag")
    check("group: chart-${{ github.ref }}" in workflow, "chart publishing should serialize")
    check("group: ci-${{ github.ref }}" in ci_workflow, "CI should cancel superseded runs on the same ref")
    check("cancel-in-progress: true" in ci_workflow, "CI should cancel previous in-flight run")
    check('"deploy/helm/**"' in workflow, "chart changes should trigger the Images workflow")
    check("chart=" in workflow, "changes job should expose a chart output")
    check("chart-digest.txt" in chart_publish, "chart-publish should persist the pushed digest")
    check("Digest: " in chart_publish, "chart-publish should parse helm push's digest line")
    check("scripts/test-release-publishing.py" in ci_local, "ci-local should run the release publishing test")
    check("test-release-publishing.py" in ci_workflow, "CI should run the release publishing test")

    for script in scripts:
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

    print("release publishing checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
