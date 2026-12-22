#!/usr/bin/env python3
"""Offline checks for the v0.1 -> v0.2 upgrade rehearsal script.

Stubs kubectl, helm, docker, curl, and cosign so the rehearsal's published
chart resolution, keyless verification, digest-pinned values, image retagging,
migration/rollback phases, and cleanup run deterministically without a cluster.
"""

import os
import pathlib
import stat
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "rehearse-upgrade.sh"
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


def write_tools(bin_dir: pathlib.Path, log: pathlib.Path, values_log: pathlib.Path) -> None:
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
  *"buildx imagetools inspect "*charts/stratus*) printf '%s' {DIGESTS["charts/stratus"]!r} ;;
  *"buildx imagetools inspect "*"/control-plane:"*) printf '%s' {DIGESTS["control-plane"]!r} ;;
  *"buildx imagetools inspect "*"/operator:"*) printf '%s' {DIGESTS["operator"]!r} ;;
  *"buildx imagetools inspect "*"/gateway:"*) printf '%s' {DIGESTS["gateway"]!r} ;;
  *"buildx imagetools inspect "*"/wake-proxy:"*) printf '%s' {DIGESTS["wake-proxy"]!r} ;;
  *"buildx imagetools inspect "*"/mcp:"*) printf '%s' {DIGESTS["mcp"]!r} ;;
  *"crictl inspecti"*) exit 0 ;;
  *"ctr -n k8s.io images"*) exit 0 ;;
  *) exit 0 ;;
esac
"""
    )

    helm = bin_dir / "helm"
    helm.write_text(
        f"""#!/usr/bin/env python3
import os, pathlib, sys

log = pathlib.Path({str(log)!r})
values_log = pathlib.Path({str(values_log)!r})
state_dir = pathlib.Path(os.environ["STUB_STATE"])
args = sys.argv[1:]
with log.open("a") as fh:
    fh.write("helm " + " ".join(args) + "\\n")
if "-f" in args:
    value_file = pathlib.Path(args[args.index("-f") + 1])
    with values_log.open("a") as fh:
        fh.write(f"=== {{value_file.name}} ===\\n")
        fh.write(value_file.read_text())
if not args:
    raise SystemExit(1)
command = args[0]
if command == "history":
    print('[{{"revision":1,"status":"superseded"}},{{"revision":2,"status":"deployed"}}]')
elif command == "upgrade":
    state = "v02" if "--install" not in args else "v01"
    (state_dir / "helm_state").write_text(state)
elif command == "rollback":
    (state_dir / "helm_state").write_text("v01")
raise SystemExit(0)
"""
    )

    kubectl = bin_dir / "kubectl"
    kubectl.write_text(
        f"""#!/usr/bin/env python3
import base64, os, pathlib, sys, time

log = pathlib.Path({str(log)!r})
state_dir = pathlib.Path(os.environ["STUB_STATE"])
args = sys.argv[1:]
with log.open("a") as fh:
    fh.write("kubectl " + " ".join(args) + "\\n")

def arg_after(flag):
    return args[args.index(flag) + 1] if flag in args else ""

if "port-forward" in args:
    time.sleep(20)
    raise SystemExit(0)
if "logs" in args and "migrate" in args:
    counter = state_dir / "migrate_calls"
    count = int(counter.read_text()) + 1 if counter.exists() else 1
    counter.write_text(str(count))
    if count == 1:
        print("100 migrations ran.")
    elif count == 2:
        print("No pending migrations found.")
    else:
        print("Migrating `2027_02_26_000000_add_edge_namespace_to_clusters_table`...")
        print("1 migration ran.")
        for name in ("dropped", "migration_deleted"):
            (state_dir / name).unlink(missing_ok=True)
    raise SystemExit(0)
if "get" in args and "deployment" in args and "jsonpath" in " ".join(args):
    state = (state_dir / "helm_state").read_text().strip() if (state_dir / "helm_state").exists() else "v01"
    if state == "v02":
        print("stratus/control-plane:v0.2", end="")
    else:
        print("ghcr.io/flakolefluk/stratus/control-plane@" + {DIGESTS["control-plane"]!r}, end="")
    raise SystemExit(0)
if "get" in args and "secret" in args:
    if "org-upgrade-probe-secrets" in args:
        print(base64.b64encode(b"keep-me-12345").decode())
    else:
        print("c2VjcmV0LWFwcC1rZXk=")
    raise SystemExit(0)
if "pg_dump" in args:
    print("-- PostgreSQL database dump")
    print("CREATE TABLE probe (id integer);")
    raise SystemExit(0)
query = arg_after("-tAc")
if query:
    if "alter table clusters drop column" in query:
        (state_dir / "dropped").write_text("1")
        print("")
    elif "delete from migrations" in query:
        (state_dir / "migration_deleted").write_text("1")
        print("")
    elif "pg_database where datname" in query:
        print("")
    elif "information_schema.columns" in query and "edge_namespace" in query:
        print("0" if (state_dir / "dropped").exists() else "1")
    elif "select count(*) from migrations" in query:
        print("99" if (state_dir / "migration_deleted").exists() else "100")
    elif "select count(*) from audit_logs" in query:
        print("3")
    elif "select count(*) from information_schema.tables" in query:
        print("49")
    else:
        print("1")
    raise SystemExit(0)
command = arg_after("-c")
if command:
    if "alter table clusters drop column" in command:
        (state_dir / "dropped").write_text("1")
    elif "delete from migrations" in command:
        (state_dir / "migration_deleted").write_text("1")
    raise SystemExit(0)
raise SystemExit(0)
"""
    )

    curl = bin_dir / "curl"
    curl.write_text(
        f"""#!/usr/bin/env python3
import json, pathlib, sys
from urllib.parse import urlsplit

log = pathlib.Path({str(log)!r})
args = sys.argv[1:]
with log.open("a") as fh:
    fh.write("curl " + " ".join(args) + "\\n")

method = "GET"
if "-X" in args:
    method = args[args.index("-X") + 1]
url = [a for a in args if a.startswith("http")][-1]
path = urlsplit(url).path

response = {{}}
if path == "/api/tokens" and method == "POST":
    response = {{"token": "probe-token"}}
elif path == "/api/organizations" and method == "POST":
    response = {{"id": 1}}
elif path == "/api/applications" and method == "GET":
    response = [{{"slug": "upgrade-probe"}}]
elif path == "/api/tokens" and method == "GET":
    response = [{{"name": "upgrade-probe"}}]
elif path == "/api/organizations/upgrade-probe/secrets" and method == "GET":
    response = {{"keys": ["UPGRADE_PROBE_SECRET"]}}

if "-o" in args:
    output = args[args.index("-o") + 1]
    if output != "/dev/null":
        pathlib.Path(output).write_text(json.dumps(response))
if "-w" in args:
    print("200", end="")
raise SystemExit(0)
"""
    )

    for path in (cosign, docker, helm, kubectl, curl):
        path.chmod(0o755)


def run_rehearsal(bin_dir, state_dir, extra_env=None):
    state_dir.mkdir(parents=True, exist_ok=True)
    env = {
        **os.environ,
        "PATH": f"{bin_dir}:{os.environ['PATH']}",
        "STUB_STATE": str(state_dir),
        **(extra_env or {}),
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
    check(executable(SCRIPT), "rehearse-upgrade.sh should be executable")
    check(subprocess.run(["bash", "-n", str(SCRIPT)]).returncode == 0, "rehearse-upgrade.sh has invalid shell syntax")
    check("upgrade-rehearsal:" in MAKEFILE.read_text(), "Makefile should expose upgrade-rehearsal")
    check("scripts/test-upgrade-rehearsal.py" in CI_LOCAL.read_text(), "ci-local should run the upgrade rehearsal test")
    check("scripts/test-upgrade-rehearsal.py" in CI_WORKFLOW.read_text(), "CI should run the upgrade rehearsal test")

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = pathlib.Path(tmp)
        bin_dir = tmp_path / "bin"
        log = tmp_path / "calls.log"
        values_log = tmp_path / "values.log"
        write_tools(bin_dir, log, values_log)

        state = tmp_path / "state-published"
        result = run_rehearsal(bin_dir, state)
        check(result.returncode == 0, f"published rehearsal failed: {result.stdout}\n{result.stderr}")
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
        installs = [c for c in calls if c.startswith("helm upgrade --install ")]
        check(len(installs) == 1, "expected one v0.1 helm install")
        check(
            f"oci://ghcr.io/flakolefluk/stratus/charts/stratus@{chart}" in installs[0],
            "v0.1 should install the published OCI chart pinned by digest",
        )
        values = values_log.read_text()
        check("=== v0.1.yaml ===" in values and "=== v0.2.yaml ===" in values, "both values files should be rendered")
        v01_values = values.split("=== v0.1.yaml ===")[1].split("===")[0]
        v02_values = values.split("=== v0.2.yaml ===")[1].split("===")[0]
        for component in ("control-plane", "gateway", "wake-proxy"):
            check(f"digest: {DIGESTS[component]}" in v01_values, f"v0.1 values should pin {component} by digest")
        check('STRATUS_AUTH_REQUIRED: "false"' in v01_values, "v0.1 values should disable auth for the probe")
        check("tag: v0.2" in v02_values and "digest:" not in v02_values, "v0.2 values should use retagged images")
        for component in ("control-plane", "gateway", "wake-proxy"):
            check(
                any(
                    c.startswith("docker ") and "images tag" in c
                    and f"{component}@{DIGESTS[component]}" in c
                    and f"docker.io/stratus/{component}:v0.2" in c
                    for c in calls
                ),
                f"published {component} image should be retagged for v0.2",
            )
        rollbacks = [c for c in calls if c.startswith("helm rollback ")]
        check(len(rollbacks) == 2, f"expected two rollbacks, got {len(rollbacks)}")
        check(any("rolled back to ghcr.io/flakolefluk/stratus/control-plane@" in result.stdout for _ in [0]), "rollback should restore the v0.1 image")
        check("upgrade rehearsal passed" in result.stdout, "rehearsal should report success")
        check("No pending migrations found." in result.stdout, "phase A should report no pending migrations")
        check("1 migration ran." in result.stdout, "phase B should apply the simulated migration")
        check(any(c.startswith("helm uninstall upgrade-probe") for c in calls), "cleanup should uninstall the release")
        check(any(c.startswith("kubectl") and "delete namespace upgrade-probe" in c for c in calls), "cleanup should delete the namespace")
        check(any(c.startswith("kubectl") and "drop database" in c for c in calls), "cleanup should drop the databases")
        timeout_tags = [c for c in calls if "stratus/wake-proxy:v0.2" in c and "images rm" in c]
        check(len(timeout_tags) >= 1, "cleanup should remove the v0.2 retag")

        log.write_text("")
        values_log.write_text("")
        result = run_rehearsal(bin_dir, tmp_path / "state-no-verify", {"STRATUS_UPGRADE_VERIFY_SIGNATURES": "0"})
        check(result.returncode == 0, f"skip-signature rehearsal failed: {result.stderr}")
        calls = log.read_text().splitlines()
        check(not any(c.startswith("cosign ") for c in calls), "verify=0 should skip cosign")
        check("WARNING: skipping keyless signature verification" in result.stderr, "skip should warn")

        log.write_text("")
        values_log.write_text("")
        result = run_rehearsal(bin_dir, tmp_path / "state-local", {"STRATUS_UPGRADE_V01_SOURCE": "local"})
        check(result.returncode == 0, f"local-source rehearsal failed: {result.stdout}\n{result.stderr}")
        calls = log.read_text().splitlines()
        check(not any(c.startswith("cosign ") for c in calls), "local source should not verify signatures")
        check(
            not any(c.startswith("docker ") and "buildx" in c for c in calls),
            "local source should not resolve published digests",
        )
        installs = [c for c in calls if c.startswith("helm upgrade --install ")]
        check("deploy/helm/stratus " in installs[0], "local source should install the repo chart")
        local_values = values_log.read_text().split("=== v0.1.yaml ===")[1].split("===")[0]
        check("tag: local" in local_values and "digest:" not in local_values, "local values should use kind local images")

        log.write_text("")
        values_log.write_text("")
        result = run_rehearsal(bin_dir, tmp_path / "state-invalid", {"STRATUS_UPGRADE_V01_SOURCE": "bogus"})
        check(result.returncode != 0, "invalid source should fail")
        check("invalid STRATUS_UPGRADE_V01_SOURCE" in result.stderr, "invalid source should explain the failure")
        calls = log.read_text().splitlines()
        check(not any(c.startswith("helm upgrade --install ") for c in calls), "invalid source should fail before helm install")

    print("upgrade rehearsal checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
