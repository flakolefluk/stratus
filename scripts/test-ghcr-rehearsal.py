#!/usr/bin/env python3
"""Offline checks for the published GHCR install rehearsal script.

Stubs kubectl, helm, docker, curl, and cosign so the rehearsal's digest
resolution, keyless signature verification, digest-pinned Helm flags, smoke
pod checks, and cleanup run deterministically without a cluster.
"""

import os
import pathlib
import stat
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "rehearse-ghcr-install.sh"
MAKEFILE = ROOT / "Makefile"
CI_LOCAL = ROOT / "scripts" / "ci-local.sh"
CI_WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"

DIGESTS = {
    "charts/stratus": "sha256:" + "c" * 64,
    "control-plane": "sha256:" + "1" * 64,
    "operator": "sha256:" + "2" * 64,
    "gateway": "sha256:" + "3" * 64,
    "wake-proxy": "sha256:" + "4" * 64,
    "mcp": "sha256:" + "5" * 64,
}


def check(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def executable(path: pathlib.Path) -> bool:
    return bool(path.stat().st_mode & stat.S_IXUSR)


def write_tools(bin_dir: pathlib.Path, log: pathlib.Path) -> None:
    bin_dir.mkdir(exist_ok=True)
    cosign = bin_dir / "cosign"
    cosign.write_text(
        f"""#!/usr/bin/env bash
printf 'cosign %s\\n' "$*" >> {str(log)!r}
exit 0
"""
    )
    docker = bin_dir / "docker"
    docker.write_text(
        f"""#!/usr/bin/env bash
printf 'docker %s\\n' "$*" >> {str(log)!r}
case "$*" in
  *charts/stratus*) printf '%s' {DIGESTS["charts/stratus"]!r} ;;
  *control-plane*) printf '%s' {DIGESTS["control-plane"]!r} ;;
  *operator*) printf '%s' {DIGESTS["operator"]!r} ;;
  *gateway*) printf '%s' {DIGESTS["gateway"]!r} ;;
  *wake-proxy*) printf '%s' {DIGESTS["wake-proxy"]!r} ;;
  *stratus/mcp*) printf '%s' {DIGESTS["mcp"]!r} ;;
  *) exit 1 ;;
esac
"""
    )
    kubectl = bin_dir / "kubectl"
    kubectl.write_text(
        f"""#!/usr/bin/env bash
printf 'kubectl %s\\n' "$*" >> {str(log)!r}
case "$*" in
  *"get nodes"*) echo node ;;
  *"select 1 from pg_database"*) ;;
  *"logs"*operator-smoke*) echo "stratus operator started" ;;
  *"logs"*wake-proxy-smoke*) echo "wake proxy started" ;;
  *"get pods -o jsonpath"*)
    printf 'ghcr.io/flakolefluk/stratus/control-plane@%s\\n' {DIGESTS["control-plane"]!r}
    printf 'ghcr.io/flakolefluk/stratus/gateway@%s\\n' {DIGESTS["gateway"]!r} ;;
  *"port-forward"*) sleep 30 ;;
esac
exit 0
"""
    )
    helm = bin_dir / "helm"
    helm.write_text(
        f"""#!/usr/bin/env bash
printf 'helm %s\\n' "$*" >> {str(log)!r}
exit 0
"""
    )
    curl = bin_dir / "curl"
    curl.write_text(
        f"""#!/usr/bin/env bash
printf 'curl %s\\n' "$*" >> {str(log)!r}
args=("$@")
for ((i = 0; i < ${{#args[@]}}; i++)); do
  if [ "${{args[$i]}}" = "-o" ] && [ "${{args[$((i + 1))]}}" != "/dev/null" ]; then
    printf '{{"status":"ok"}}' > "${{args[$((i + 1))]}}"
  fi
done
printf '200'
exit 0
"""
    )
    for path in (cosign, docker, kubectl, helm, curl):
        path.chmod(0o755)


def run_rehearsal(bin_dir: pathlib.Path, extra_env: dict[str, str]) -> subprocess.CompletedProcess:
    env = {
        **os.environ,
        "PATH": f"{bin_dir}:{os.environ['PATH']}",
        **extra_env,
    }
    return subprocess.run(
        ["bash", str(SCRIPT)],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
        timeout=120,
    )


def main() -> int:
    check(executable(SCRIPT), "rehearse-ghcr-install.sh should be executable")
    check(subprocess.run(["bash", "-n", str(SCRIPT)]).returncode == 0, "rehearse-ghcr-install.sh has invalid shell syntax")
    check("ghcr-rehearsal:" in MAKEFILE.read_text(), "Makefile should expose ghcr-rehearsal")
    check("scripts/test-ghcr-rehearsal.py" in CI_LOCAL.read_text(), "ci-local should run the GHCR rehearsal test")
    check("scripts/test-ghcr-rehearsal.py" in CI_WORKFLOW.read_text(), "CI should run the GHCR rehearsal test")

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = pathlib.Path(tmp)
        bin_dir = tmp_path / "bin"
        log = tmp_path / "calls.log"
        write_tools(bin_dir, log)

        result = run_rehearsal(bin_dir, {})
        check(result.returncode == 0, f"default rehearsal failed: {result.stdout}\n{result.stderr}")
        calls = log.read_text().splitlines()
        verify_calls = [c for c in calls if c.startswith("cosign verify ")]
        check(len(verify_calls) == 6, f"expected chart + 5 image verifications, got {len(verify_calls)}")
        chart = DIGESTS["charts/stratus"]
        check(
            any(f"ghcr.io/flakolefluk/stratus/charts/stratus@{chart}" in c for c in verify_calls),
            "chart digest should be verified",
        )
        for component in ("control-plane", "operator", "gateway", "wake-proxy", "mcp"):
            check(
                any(f"ghcr.io/flakolefluk/stratus/{component}@{DIGESTS[component]}" in c for c in verify_calls),
                f"{component} digest should be verified",
            )
        helm_call = [c for c in calls if c.startswith("helm upgrade --install ")]
        check(len(helm_call) == 1, "expected one helm install call")
        helm_call = helm_call[0]
        check(
            f"oci://ghcr.io/flakolefluk/stratus/charts/stratus@{chart}" in helm_call,
            "helm should install the OCI chart pinned by digest",
        )
        for component, flag in (
            ("control-plane", "image.digest"),
            ("operator", "operator.image.digest"),
            ("gateway", "gateway.image.digest"),
            ("wake-proxy", "operator.wakeProxyImage.digest"),
            ("mcp", "mcp.image.digest"),
        ):
            check(f"--set {flag}={DIGESTS[component]}" in helm_call, f"helm should pin {flag}")
        for flag in (
            "--set operator.enabled=false",
            "--set postgres.mode=external",
            "--set valkey.enabled=false",
            "--set registry.enabled=false",
            "--set buildkit.enabled=false",
            "--set ingress.enabled=false",
            "--set ingress.host=console.ghcr.local",
            "--set controlPlane.env.STRATUS_AUTH_REQUIRED=false",
        ):
            check(flag in helm_call, f"helm should pass {flag}")
        check(any(c.startswith("kubectl") and "run ghcr-probe-operator-smoke" in c for c in calls), "operator smoke pod should run")
        check(any(c.startswith("kubectl") and "run ghcr-probe-wake-proxy-smoke" in c for c in calls), "wake-proxy smoke pod should run")
        check(any(c.startswith("helm uninstall ghcr-probe") for c in calls), "cleanup should uninstall the release")
        check(any(c.startswith("kubectl") and "delete namespace ghcr-probe" in c for c in calls), "cleanup should delete the namespace")
        check(any(c.startswith("kubectl") and "drop database" in c for c in calls), "cleanup should drop the database")

        log.write_text("")
        result = run_rehearsal(bin_dir, {"STRATUS_REHEARSAL_VERIFY_IMAGES": "0"})
        check(result.returncode == 0, f"skip-image-verify rehearsal failed: {result.stderr}")
        calls = log.read_text().splitlines()
        verify_calls = [c for c in calls if c.startswith("cosign verify ")]
        check(len(verify_calls) == 1, "verify=0 should still verify the chart only")
        check("WARNING: skipping image signature verification" in result.stderr, "skip should warn")

        log.write_text("")
        override = "sha256:" + "9" * 64
        result = run_rehearsal(
            bin_dir,
            {"STRATUS_IMAGE_DIGEST": override, "STRATUS_REHEARSAL_VERIFY_IMAGES": "0"},
        )
        check(result.returncode == 0, f"digest override rehearsal failed: {result.stderr}")
        calls = log.read_text().splitlines()
        check(
            not any(c.startswith("docker ") and "control-plane:0.4.0" in c for c in calls),
            "digest override should skip resolving the overridden image",
        )
        helm_call = [c for c in calls if c.startswith("helm upgrade --install ")][0]
        check(f"--set image.digest={override}" in helm_call, "helm should use the digest override")

        log.write_text("")
        result = run_rehearsal(
            bin_dir,
            {
                "STRATUS_CHART_VERSION": "0.1.0-dev.gabc123",
                "STRATUS_IMAGE_TAG": "sha-" + "a" * 40,
                "STRATUS_REHEARSAL_VERIFY_IMAGES": "0",
            },
        )
        check(result.returncode == 0, f"custom chart/tag rehearsal failed: {result.stderr}")
        calls = log.read_text().splitlines()
        check(
            any(c.startswith("docker ") and "charts/stratus:0.1.0-dev.gabc123" in c for c in calls),
            "custom chart version should resolve the prerelease chart tag",
        )
        check(
            any(c.startswith("docker ") and ("control-plane:sha-" + "a" * 40) in c for c in calls),
            "custom image tag should resolve the sha tag for images",
        )

        log.write_text("")
        result = run_rehearsal(bin_dir, {"STRATUS_IMAGE_DIGEST": "not-a-digest"})
        check(result.returncode != 0, "invalid digest override should fail")
        check("invalid digest" in result.stderr, "invalid digest override should explain the failure")
        calls = log.read_text().splitlines()
        check(not any(c.startswith("helm upgrade --install ") for c in calls), "invalid digest should fail before helm install")

    print("ghcr rehearsal checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
