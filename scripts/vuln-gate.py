#!/usr/bin/env python3
"""Enforce the Stratus vulnerability policy against a Trivy JSON report.

The policy (``scripts/vulnerability-policy.json``) is explicit:

- findings at ``fail_severities`` block only when a fixed version exists;
- findings at ``fail_unfixed_severities`` block even without a fixed version;
- every exception needs a package, justification, and an expiry date no more
  than ``max_exception_days`` away;
- malformed policies, malformed reports, and non-vulnerability Trivy findings
  fail closed.

Trivy runs with ``exit-code: 0`` so every finding reaches this gate; this
script decides pass/fail, writes a redacted-enough JSON summary, and exits
non-zero when any blocking finding remains.

Usage:
    python3 scripts/vuln-gate.py --report dist/trivy-image.json --output dist/vuln-gate.json
    python3 scripts/vuln-gate.py --check-policy
"""

from __future__ import annotations

import argparse
import json
import pathlib
import sys
from datetime import date, datetime, timedelta, timezone

ROOT = pathlib.Path(__file__).resolve().parent.parent
VERSION = "1.0"
DEFAULT_POLICY = ROOT / "scripts" / "vulnerability-policy.json"
SEVERITIES = ("CRITICAL", "HIGH", "MEDIUM", "LOW", "UNKNOWN")


class GateError(Exception):
    pass


def parse_today(value: str | None) -> date:
    if value is None:
        return datetime.now(timezone.utc).date()
    try:
        return datetime.strptime(value, "%Y-%m-%d").date()
    except ValueError as error:
        raise GateError(f"--today must be YYYY-MM-DD: {value}") from error


def parse_expiry(value: object, label: str) -> date:
    if not isinstance(value, str):
        raise GateError(f"{label} expiry must be YYYY-MM-DD")
    try:
        return datetime.strptime(value, "%Y-%m-%d").date()
    except ValueError as error:
        raise GateError(f"{label} expiry must be YYYY-MM-DD, got {value!r}") from error


def load_policy(path: pathlib.Path, today: date) -> dict:
    try:
        document = json.loads(path.read_text())
    except OSError as error:
        raise GateError(f"cannot read policy {path}: {error}") from error
    except json.JSONDecodeError as error:
        raise GateError(f"policy is not valid JSON: {error}") from error
    if not isinstance(document, dict):
        raise GateError("policy must be a JSON object")
    if document.get("schema") != 1:
        raise GateError("policy schema must be 1")
    name = document.get("name")
    if not isinstance(name, str) or not name.strip():
        raise GateError("policy name must be a non-empty string")

    def severity_list(key: str, allow_empty: bool = False) -> list[str]:
        raw = document.get(key)
        if not isinstance(raw, list) or (not raw and not allow_empty):
            raise GateError(f"policy {key} must be a list of severities")
        values = []
        for item in raw:
            if not isinstance(item, str) or item.upper() not in SEVERITIES:
                raise GateError(f"policy {key} contains invalid severity {item!r}")
            normalized = item.upper()
            if normalized in values:
                raise GateError(f"policy {key} contains duplicate severity {normalized}")
            values.append(normalized)
        return values

    fail_severities = severity_list("fail_severities")
    fail_unfixed = severity_list("fail_unfixed_severities", allow_empty=True)
    outside = [severity for severity in fail_unfixed if severity not in fail_severities]
    if outside:
        raise GateError(
            "policy fail_unfixed_severities must be a subset of fail_severities "
            f"(got {', '.join(outside)})"
        )
    max_days = document.get("max_exception_days")
    if not isinstance(max_days, int) or isinstance(max_days, bool) or not 1 <= max_days <= 365:
        raise GateError("policy max_exception_days must be an integer between 1 and 365")

    raw_exceptions = document.get("exceptions", [])
    if not isinstance(raw_exceptions, list):
        raise GateError("policy exceptions must be a list")
    exceptions = []
    seen = set()
    for index, raw in enumerate(raw_exceptions):
        label = f"policy exceptions[{index}]"
        if not isinstance(raw, dict):
            raise GateError(f"{label} must be an object")
        for key in ("id", "package", "justification", "expires"):
            value = raw.get(key)
            if not isinstance(value, str) or not value.strip():
                raise GateError(f"{label}.{key} must be a non-empty string")
        version = raw.get("version")
        if version is not None and (not isinstance(version, str) or not version.strip()):
            raise GateError(f"{label}.version must be a non-empty string when set")
        expires = parse_expiry(raw["expires"], label)
        if expires < today:
            raise GateError(
                f"{label} for {raw['id']}/{raw['package']} expired on {raw['expires']}; remove it"
            )
        if expires > today + timedelta(days=max_days):
            raise GateError(
                f"{label} for {raw['id']}/{raw['package']} expires after {max_days} days"
            )
        key = (raw["id"], raw["package"], version)
        if key in seen:
            raise GateError(f"{label} duplicates exception for {raw['id']}/{raw['package']}")
        seen.add(key)
        exceptions.append(
            {
                "id": raw["id"],
                "package": raw["package"],
                "version": version,
                "justification": raw["justification"].strip(),
                "expires": raw["expires"],
            }
        )
    return {
        "name": name.strip(),
        "description": document.get("description", ""),
        "fail_severities": fail_severities,
        "fail_unfixed_severities": fail_unfixed,
        "max_exception_days": max_days,
        "exceptions": exceptions,
    }


def load_report(path: pathlib.Path) -> dict:
    try:
        document = json.loads(path.read_text())
    except OSError as error:
        raise GateError(f"cannot read report {path}: {error}") from error
    except json.JSONDecodeError as error:
        raise GateError(f"report is not valid JSON: {error}") from error
    if not isinstance(document, dict):
        raise GateError("report must be a JSON object")
    if "SchemaVersion" not in document:
        raise GateError("report is missing SchemaVersion")
    results = document.get("Results")
    if results is None:
        results = []
    if not isinstance(results, list):
        raise GateError("report Results must be a list or null")

    findings = []
    for result_index, result in enumerate(results):
        if not isinstance(result, dict):
            raise GateError(f"report Results[{result_index}] must be an object")
        for unsupported in ("Secrets", "Misconfigurations"):
            if result.get(unsupported):
                raise GateError(
                    f"report Results[{result_index}] contains {unsupported}; "
                    "run Trivy with scanners: vuln"
                )
        target = result.get("Target", "")
        if not isinstance(target, str):
            raise GateError(f"report Results[{result_index}].Target must be a string")
        vulnerabilities = result.get("Vulnerabilities")
        if vulnerabilities is None:
            vulnerabilities = []
        if not isinstance(vulnerabilities, list):
            raise GateError(f"report Results[{result_index}].Vulnerabilities must be a list")
        for vuln_index, vulnerability in enumerate(vulnerabilities):
            label = f"report Results[{result_index}].Vulnerabilities[{vuln_index}]"
            if not isinstance(vulnerability, dict):
                raise GateError(f"{label} must be an object")
            identifier = vulnerability.get("VulnerabilityID")
            package = vulnerability.get("PkgName")
            severity = vulnerability.get("Severity")
            if not isinstance(identifier, str) or not identifier.strip():
                raise GateError(f"{label} is missing VulnerabilityID")
            if not isinstance(package, str) or not package.strip():
                raise GateError(f"{label} is missing PkgName")
            if not isinstance(severity, str) or severity.upper() not in SEVERITIES:
                raise GateError(f"{label} has invalid Severity {severity!r}")
            installed = vulnerability.get("InstalledVersion", "")
            fixed = vulnerability.get("FixedVersion", "") or ""
            if not isinstance(installed, str) or not isinstance(fixed, str):
                raise GateError(f"{label} InstalledVersion/FixedVersion must be strings")
            title = vulnerability.get("Title", "")
            if not isinstance(title, str):
                title = ""
            findings.append(
                {
                    "id": identifier.strip(),
                    "package": package.strip(),
                    "installed_version": installed,
                    "fixed_version": fixed.strip(),
                    "severity": severity.upper(),
                    "target": target,
                    "title": title.strip(),
                }
            )
    artifact = document.get("ArtifactName") or document.get("ArtifactID") or ""
    if not isinstance(artifact, str):
        artifact = str(artifact)
    return {"artifact": artifact, "findings": findings}


def matching_exception(finding: dict, exceptions: list[dict]) -> dict | None:
    for exception in exceptions:
        if exception["id"] != finding["id"] or exception["package"] != finding["package"]:
            continue
        if exception["version"] is not None and exception["version"] != finding["installed_version"]:
            continue
        return exception
    return None


def evaluate(policy: dict, report: dict) -> dict:
    by_severity = {severity: 0 for severity in SEVERITIES}
    blocking = []
    suppressed = []
    fixable = 0
    unfixed = 0
    for finding in report["findings"]:
        severity = finding["severity"]
        by_severity[severity] += 1
        has_fix = bool(finding["fixed_version"])
        if has_fix:
            fixable += 1
        else:
            unfixed += 1
        blocks = severity in policy["fail_severities"] and (
            has_fix or severity in policy["fail_unfixed_severities"]
        )
        if not blocks:
            continue
        exception = matching_exception(finding, policy["exceptions"])
        if exception is not None:
            suppressed.append({"finding": finding, "exception": exception})
        else:
            blocking.append(finding)
    blocking.sort(key=lambda item: (SEVERITIES.index(item["severity"]), item["id"], item["package"]))
    return {
        "schema": 1,
        "tool": {"name": "scripts/vuln-gate.py", "version": VERSION},
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "artifact": report["artifact"],
        "policy": {
            "name": policy["name"],
            "fail_severities": policy["fail_severities"],
            "fail_unfixed_severities": policy["fail_unfixed_severities"],
            "max_exception_days": policy["max_exception_days"],
        },
        "status": "fail" if blocking else "pass",
        "summary": {
            "findings": len(report["findings"]),
            "fixable": fixable,
            "unfixed": unfixed,
            "blocking": len(blocking),
            "suppressed": len(suppressed),
            "by_severity": by_severity,
        },
        "applied_exceptions": [
            {
                "id": item["exception"]["id"],
                "package": item["exception"]["package"],
                "installed_version": item["finding"]["installed_version"],
                "expires": item["exception"]["expires"],
                "justification": item["exception"]["justification"],
            }
            for item in suppressed
        ],
        "blocking": blocking,
    }


def write_output(path: pathlib.Path, document: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(document, indent=2) + "\n")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--policy", type=pathlib.Path, default=DEFAULT_POLICY)
    parser.add_argument("--report", type=pathlib.Path)
    parser.add_argument("--output", type=pathlib.Path)
    parser.add_argument("--today", help="override the UTC date (YYYY-MM-DD)")
    parser.add_argument("--check-policy", action="store_true")
    arguments = parser.parse_args()

    try:
        today = parse_today(arguments.today)
        policy = load_policy(arguments.policy, today)
        if arguments.check_policy:
            print(
                "vulnerability policy ok: {} (fail {}; unfixed {}; exceptions {}; "
                "max_exception_days {})".format(
                    policy["name"],
                    ",".join(policy["fail_severities"]),
                    ",".join(policy["fail_unfixed_severities"]) or "none",
                    len(policy["exceptions"]),
                    policy["max_exception_days"],
                )
            )
            return 0
        if arguments.report is None:
            raise GateError("--report is required unless --check-policy is set")
        report = load_report(arguments.report)
        document = evaluate(policy, report)
    except GateError as error:
        print(f"vulnerability gate error: {error}", file=sys.stderr)
        return 1

    if arguments.output:
        try:
            write_output(arguments.output, document)
        except OSError as error:
            print(f"vulnerability gate error: cannot write {arguments.output}: {error}", file=sys.stderr)
            return 1

    summary = document["summary"]
    counts = " ".join(f"{severity}:{summary['by_severity'][severity]}" for severity in SEVERITIES)
    line = (
        f"vulnerability gate: {document['status'].upper()} artifact={document['artifact'] or 'unknown'} "
        f"findings={summary['findings']} blocking={summary['blocking']} "
        f"suppressed={summary['suppressed']} {counts}"
    )
    print(line)
    if document["status"] == "fail":
        for finding in document["blocking"]:
            fixed = finding["fixed_version"] or "no-fix"
            print(
                "blocking: {} {} {} -> {} ({})".format(
                    finding["id"],
                    finding["package"],
                    finding["installed_version"] or "?",
                    fixed,
                    finding["severity"],
                )
            )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
