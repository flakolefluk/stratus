#!/usr/bin/env python3
"""Offline tests for the vulnerability policy gate and workflow wiring."""

from __future__ import annotations

import json
import os
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
GATE = ROOT / "scripts" / "vuln-gate.py"
POLICY = ROOT / "scripts" / "vulnerability-policy.json"
CI_LOCAL = ROOT / "scripts" / "ci-local.sh"
WORKFLOWS = ROOT / ".github" / "workflows"
IMAGES = WORKFLOWS / "images.yml"
RELEASE = WORKFLOWS / "release.yml"
CI = WORKFLOWS / "ci.yml"
CHECK_ACTION_PINS = ROOT / "scripts" / "check-action-pins.py"
TODAY = "2026-12-18"
TRIVY_ACTION = "aquasecurity/trivy-action@ed142fd0673e97e23eac54620cfb913e5ce36c25 # v0.36.0"


def check(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def vuln(
    identifier="CVE-2026-0001",
    package="openssl",
    installed="1.0.0",
    fixed="1.0.1",
    severity="HIGH",
    title="test vulnerability",
):
    entry = {
        "VulnerabilityID": identifier,
        "PkgName": package,
        "InstalledVersion": installed,
        "Severity": severity,
        "Title": title,
    }
    if fixed is not None:
        entry["FixedVersion"] = fixed
    return entry


def report_document(vulnerabilities=None, results=True, artifact="ghcr.io/flakolefluk/stratus/control-plane@sha256:" + "a" * 64):
    document = {"SchemaVersion": 2, "ArtifactName": artifact, "ArtifactType": "container_image"}
    if results:
        document["Results"] = [
            {
                "Target": "debian 12",
                "Class": "os-pkgs",
                "Type": "debian",
                "Vulnerabilities": vulnerabilities,
            }
        ]
    else:
        document["Results"] = None
    return document


def run_gate(*arguments: str, today: str | None = TODAY) -> subprocess.CompletedProcess:
    command = [sys.executable, str(GATE), *arguments]
    if today is not None and "--check-policy" not in arguments and "--today" not in arguments:
        command.extend(["--today", today])
    return subprocess.run(command, cwd=ROOT, text=True, capture_output=True)


def write_json(path: pathlib.Path, document) -> pathlib.Path:
    path.write_text(json.dumps(document))
    return path


def policy_with(tmp: pathlib.Path, exceptions: list[dict], **overrides) -> pathlib.Path:
    document = json.loads(POLICY.read_text())
    document["exceptions"] = exceptions
    document.update(overrides)
    return write_json(tmp / "policy.json", document)


def exception(**overrides) -> dict:
    entry = {
        "id": "CVE-2026-0001",
        "package": "openssl",
        "justification": "upstream patch pending downstream backport",
        "expires": "2027-01-15",
    }
    entry.update(overrides)
    return entry


def main() -> int:
    images = IMAGES.read_text()
    release = RELEASE.read_text()
    ci = CI.read_text()
    ci_local = CI_LOCAL.read_text()
    policy = json.loads(POLICY.read_text())

    check(policy["schema"] == 1, "policy schema should be 1")
    check(policy["fail_severities"] == ["CRITICAL", "HIGH"], "default policy should fail CRITICAL and HIGH")
    check(policy["fail_unfixed_severities"] == ["CRITICAL"], "default policy should fail unfixed CRITICAL only")
    check(policy["max_exception_days"] == 90, "default policy should cap exceptions at 90 days")
    exceptions = policy["exceptions"]
    exception_keys = {(entry["id"], entry["package"]) for entry in exceptions}
    for required in (
        ("CVE-2026-143060", "linux-libc-dev"),
        ("CVE-2026-6653", "libxml2"),
    ):
        check(required in exception_keys, f"default policy should document {required}")
    for obsolete in (
        ("CVE-2023-45853", "zlib1g"),
        ("CVE-2023-45853", "zlib1g-dev"),
        ("CVE-2025-7458", "libsqlite3-0"),
        ("CVE-2023-6879", "libaom3"),
    ):
        check(obsolete not in exception_keys, f"trixie images should no longer need {obsolete}")
    check(len(exception_keys) == 24, "default policy should keep only the trixie-unfixed and npm tar exceptions")
    tar_exceptions = [entry for entry in exceptions if entry["package"] == "tar"]
    check(len(tar_exceptions) == 22, "default policy should list the 22 npm-bundled tar advisories")
    for entry in exceptions:
        check(entry.get("justification", "").strip() != "", "exception needs a justification")
        check(entry.get("expires", "") <= "2027-03-18", "exception must not outlive the 90-day window")

    # Debian runtime stages must use trixie and upgrade base packages before
    # installing extras; otherwise a rebuilt image ships stale packages and
    # fails Trivy.
    runtime_dockerfiles = [
        "apps/control-plane/Dockerfile",
        "apps/mcp/Dockerfile",
        "services/operator/Dockerfile",
        "services/gateway/Dockerfile",
        "services/resource-manager/Dockerfile",
        "deploy/images/rust/Dockerfile",
        "deploy/images/php/Dockerfile",
        "deploy/images/php/Dockerfile.octane",
        "deploy/images/go/Dockerfile",
        "deploy/images/local/control-plane.Dockerfile",
        "deploy/images/local/gateway.Dockerfile",
        "deploy/images/local/operator.Dockerfile",
        "deploy/images/local/mcp.Dockerfile",
    ]
    for relative in runtime_dockerfiles:
        text = (ROOT / relative).read_text()
        check("apt-get upgrade -y --no-install-recommends" in text, f"{relative} should upgrade Debian packages")
        check("trixie" in text and "bookworm" not in text, f"{relative} should use Debian trixie")
    for relative in ("deploy/images/rust/Dockerfile", "deploy/images/php/Dockerfile", "deploy/images/php/Dockerfile.octane", "deploy/images/go/Dockerfile"):
        text = (ROOT / relative).read_text()
        check("npm install -g npm@12.2.3" in text, f"{relative} should upgrade bundled npm")

    # Workflow wiring: every image job scans its pushed digest with Trivy and
    # enforces the policy; CI scans the repository dependencies the same way.
    check(images.count(TRIVY_ACTION) == 4, "Images should scan the image matrix, Rust, PHP and Go base images")
    check(release.count(TRIVY_ACTION) == 1, "Release images should scan each published runtime image")
    check(ci.count(TRIVY_ACTION) == 1, "CI should scan repository dependencies with Trivy")
    check(images.count('id: sign') == 4, "Images image jobs should expose the pushed digest from the sign step")
    check(release.count('id: sign') == 1, "Release image jobs should expose the pushed digest from the sign step")
    check(
        images.count("steps.sign.outputs.digest") == 4,
        "Images should scan images by digest, not a mutable tag",
    )
    check(
        release.count("steps.sign.outputs.digest") == 1,
        "Release should scan images by digest, not a mutable tag",
    )
    check(images.count("scan-type: image") == 4, "Images should scan container images")
    check(release.count("scan-type: image") == 1, "Release should scan container images")
    check("scan-type: fs" in ci and "scan-ref: ." in ci, "CI should scan repository filesystem dependencies")
    check("mkdir -p dist" in ci, "CI should create dist before the Trivy output step")
    check(images.count("scanners: vuln") == 4, "Images scans should only run vulnerability scanners")
    check(release.count("scanners: vuln") == 1, "Release scans should only run vulnerability scanners")
    check(ci.count("scanners: vuln") == 1, "CI scans should only run vulnerability scanners")
    check(images.count('exit-code: "0"') == 4, "Images should defer failure to the vulnerability gate")
    check(release.count('exit-code: "0"') == 1, "Release should defer failure to the vulnerability gate")
    check(ci.count('exit-code: "0"') == 1, "CI should defer failure to the vulnerability gate")
    check(images.count("ignore-unfixed: false") == 4, "Images should report unfixed findings to the policy gate")
    check(release.count("ignore-unfixed: false") == 1, "Release should report unfixed findings to the policy gate")
    check(ci.count("ignore-unfixed: false") == 1, "CI should report unfixed findings to the policy gate")
    check(
        images.count("python3 scripts/vuln-gate.py --report dist/trivy-") == 4,
        "every Images vulnerability scan should be followed by the policy gate",
    )
    check(
        release.count("python3 scripts/vuln-gate.py --report dist/trivy-") == 1,
        "Release image scans should be followed by the policy gate",
    )
    check(
        "python3 scripts/vuln-gate.py --report dist/trivy-fs.json --output dist/vuln-gate-fs.json" in ci,
        "CI should enforce the policy on the filesystem scan",
    )
    check(
        images.count("--output dist/vuln-gate-") == 4
        and release.count("--output dist/vuln-gate-") == 1,
        "scan jobs should persist gate summaries next to the scan report",
    )
    check("python3 scripts/vuln-gate.py --check-policy" in ci_local, "ci-local should validate the vulnerability policy")
    check("python3 scripts/vuln-gate.py --check-policy" in ci, "CI should validate the vulnerability policy")
    check("python3 scripts/test-vuln-gate.py" in ci_local, "ci-local should run the vulnerability gate tests")
    check("python3 scripts/test-vuln-gate.py" in ci, "CI should run the vulnerability gate tests")

    pins = subprocess.run(
        [sys.executable, str(CHECK_ACTION_PINS)], cwd=ROOT, text=True, capture_output=True
    )
    check(pins.returncode == 0, f"action pin check failed after adding Trivy: {pins.stderr}")

    with tempfile.TemporaryDirectory() as tmp_name:
        tmp = pathlib.Path(tmp_name)

        result = run_gate("--check-policy", today=None)
        check(result.returncode == 0, f"default policy should validate: {result.stderr}")
        check("vulnerability policy ok: stratus-default" in result.stdout, "policy summary missing")
        check("fail CRITICAL,HIGH; unfixed CRITICAL" in result.stdout, "policy summary should state thresholds")

        result = run_gate("--report", str(write_json(tmp / "clean.json", report_document(results=False))))
        check(result.returncode == 0, f"clean report should pass: {result.stderr}")
        check("vulnerability gate: PASS" in result.stdout, "clean report should print PASS")
        check("findings=0 blocking=0" in result.stdout, "clean summary counts mismatch")

        # MEDIUM/LOW/UNKNOWN findings are reported but never block.
        result = run_gate(
            "--report",
            str(
                write_json(
                    tmp / "low.json",
                    report_document(
                        [
                            vuln(identifier="CVE-2026-0002", severity="MEDIUM"),
                            vuln(identifier="CVE-2026-0003", severity="LOW"),
                            vuln(identifier="CVE-2026-0004", severity="UNKNOWN", fixed=None),
                        ]
                    ),
                )
            ),
        )
        check(result.returncode == 0, f"non-failing severities should pass: {result.stderr}")
        check("HIGH:0 MEDIUM:1 LOW:1 UNKNOWN:1" in result.stdout, "severity counts mismatch")

        # HIGH with a fix blocks, writes the report, and names the package.
        output = tmp / "gate" / "high.json"
        result = run_gate(
            "--report",
            str(write_json(tmp / "high.json", report_document([vuln()]))),
            "--output",
            str(output),
        )
        check(result.returncode == 1, "fixable HIGH vulnerability should fail")
        check("vulnerability gate: FAIL" in result.stdout, "blocking report should print FAIL")
        check("blocking: CVE-2026-0001 openssl 1.0.0 -> 1.0.1 (HIGH)" in result.stdout, "blocker line missing")
        document = json.loads(output.read_text())
        check(document["status"] == "fail", "output report should fail")
        check(document["summary"]["blocking"] == 1, "blocking count mismatch")
        check(document["blocking"][0]["target"] == "debian 12", "blocking finding should preserve target")
        check(
            document["policy"]["fail_severities"] == ["CRITICAL", "HIGH"],
            "output should record the policy",
        )

        # HIGH without a fix is allowed by the default policy.
        result = run_gate(
            "--report",
            str(write_json(tmp / "high-unfixed.json", report_document([vuln(fixed=None)]))),
        )
        check(result.returncode == 0, f"unfixed HIGH should be allowed: {result.stderr}")
        check("blocking=0" in result.stdout, "unfixed HIGH should not block")

        # CRITICAL blocks even without a fix.
        result = run_gate(
            "--report",
            str(write_json(tmp / "critical-unfixed.json", report_document([vuln(severity="CRITICAL", fixed=None)]))),
        )
        check(result.returncode == 1, "unfixed CRITICAL should fail")
        check("-> no-fix (CRITICAL)" in result.stdout, "unfixed blocker should show no-fix")

        # A valid, unexpired exception suppresses the matching finding.
        policy_path = policy_with(tmp, [exception()])
        result = run_gate(
            "--policy",
            str(policy_path),
            "--report",
            str(write_json(tmp / "excepted.json", report_document([vuln()]))),
            "--output",
            str(tmp / "excepted-out.json"),
        )
        check(result.returncode == 0, f"active exception should suppress the finding: {result.stderr}")
        check("suppressed=1" in result.stdout, "exception summary should count suppression")
        document = json.loads((tmp / "excepted-out.json").read_text())
        check(document["status"] == "pass", "excepted finding should pass")
        check(document["applied_exceptions"][0]["id"] == "CVE-2026-0001", "applied exception should be recorded")
        check(document["summary"]["blocking"] == 0, "excepted finding should not block")

        # An exception only matches its package/version; another finding still blocks.
        policy_path = policy_with(tmp, [exception(version="0.9.0")])
        result = run_gate(
            "--policy",
            str(policy_path),
            "--report",
            str(write_json(tmp / "wrong-version.json", report_document([vuln()]))),
        )
        check(result.returncode == 1, "exception with a different installed version must not suppress")

        policy_path = policy_with(tmp, [exception(package="curl")])
        result = run_gate(
            "--policy",
            str(policy_path),
            "--report",
            str(write_json(tmp / "wrong-package.json", report_document([vuln()]))),
        )
        check(result.returncode == 1, "exception for another package must not suppress")

        # Expired, overlong, unjustified, duplicate, and inconsistent policies fail closed.
        for name, entries, overrides, needles in (
            ("expired", [exception(expires="2026-12-17")], {}, ("expired",)),
            ("too-long", [exception(expires="2027-06-01")], {}, ("expires after 90 days",)),
            ("no-justification", [exception(justification="")], {}, ("justification",)),
            (
                "duplicate",
                [exception(), exception()],
                {},
                ("duplicates exception",),
            ),
            (
                "unfixed-outside",
                [],
                {"fail_unfixed_severities": ["MEDIUM"]},
                ("subset of fail_severities",),
            ),
            ("bad-schema", [], {"schema": 2}, ("schema must be 1",)),
            ("bad-severity", [], {"fail_severities": ["SEVERE"]}, ("invalid severity",)),
        ):
            policy_path = policy_with(tmp, entries, **overrides)
            result = run_gate(
                "--policy",
                str(policy_path),
                "--report",
                str(write_json(tmp / "valid.json", report_document(results=False))),
            )
            check(result.returncode == 1, f"{name} policy should be rejected")
            check(any(needle in result.stderr for needle in needles), f"{name} error mismatch: {result.stderr}")

        # Malformed reports fail closed rather than treating zero findings as pass.
        malformed = {
            "invalid-json": "{not json",
            "results-type": {"SchemaVersion": 2, "Results": "nope"},
            "no-schema": {"Results": None},
            "missing-id": report_document([{"PkgName": "openssl", "Severity": "HIGH"}]),
            "missing-package": report_document([{"VulnerabilityID": "CVE-2026-0001", "Severity": "HIGH"}]),
            "bad-severity": report_document([vuln(severity="SEVERE")]),
            "non-vuln-scanner": {
                "SchemaVersion": 2,
                "ArtifactName": "repo",
                "Results": [{"Target": "app", "Secrets": [{"RuleID": "aws"}]}],
            },
        }
        for name, document in malformed.items():
            path = tmp / f"{name}.json"
            if isinstance(document, str):
                path.write_text(document)
            else:
                write_json(path, document)
            result = run_gate("--report", str(path))
            check(result.returncode == 1, f"malformed report {name} should fail closed")
            check("vulnerability gate error:" in result.stderr, f"{name} should report a gate error")

        result = run_gate("--today", "not-a-date", "--report", str(tmp / "clean.json"))
        check(result.returncode == 1, "invalid --today should fail")
        result = run_gate()
        check(result.returncode == 1, "missing --report should fail")

    print("vulnerability gate checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
