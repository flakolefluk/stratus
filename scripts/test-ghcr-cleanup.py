#!/usr/bin/env python3
"""Offline checks for legacy GHCR tag/version cleanup tooling.

Runs scripts/ghcr-legacy-cleanup.py against an in-process fake GitHub Packages
API: verifies dry-run planning, tag classification, release tag protection,
base-image exclusion, pagination, confirmation guards, deletion behavior, and
fail-closed API errors. Also asserts the workflow_dispatch job is guarded and
pinned, and that the test is wired into local/CI gates.
"""

import contextlib
import http.server
import json
import os
import pathlib
import re
import stat
import subprocess
import sys
import threading
import urllib.parse

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "ghcr-legacy-cleanup.py"
WORKFLOW = ROOT / ".github" / "workflows" / "ghcr-cleanup.yml"
CHECK_ACTION_PINS = ROOT / "scripts" / "check-action-pins.py"
CI_LOCAL = ROOT / "scripts" / "ci-local.sh"
CI_WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"
CHECKOUT = "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7"
TOKEN = "test-token"

FIXTURE = {
    "stratus/control-plane": [
        {"id": 101, "tags": ["main", "sha-" + "a" * 40, "0.1.0"]},
        {"id": 102, "tags": ["sha-9346012"]},
        {"id": 103, "tags": ["0.1.0"]},
        {"id": 104, "tags": ["sha-" + "b" * 40]},
        {"id": 105, "tags": []},
        {"id": 106, "tags": ["v0.1.0"]},
    ],
    "stratus/operator": [
        {"id": 201, "tags": ["0.1.0", "main"]},
        {"id": 202, "tags": ["sha-9fa66d7"]},
        {"id": 203, "tags": ["main"]},
    ],
    "stratus/gateway": [
        {"id": 301, "tags": ["0.1.0"]},
    ],
    "stratus/wake-proxy": [
        {"id": 401, "tags": ["0.1.0"]},
        {"id": 402, "tags": ["sha-" + "c" * 40]},
    ],
    "stratus/mcp": [
        {"id": 601, "tags": ["0.1.0"]},
    ],
    "stratus/charts/stratus": [
        {"id": 501, "tags": ["0.1.0"]},
        {"id": 502, "tags": ["0.1.0-dev.g" + "d" * 40]},
    ],
}
BASE_FIXTURE = {
    "stratus/rust": [
        {"id": 701, "tags": ["1.100-bookworm"]},
        {"id": 702, "tags": ["1.100-trixie"]},
        {"id": 703, "tags": ["1.100-bookworm", "1.100-trixie"]},
        {"id": 704, "tags": ["buildcache-amd64"]},
        {"id": 705, "tags": ["buildcache-arm64"]},
        {"id": 706, "tags": []},
    ],
    "stratus/php": [
        {"id": 801, "tags": ["8.5-fpm-bookworm"]},
        {"id": 802, "tags": ["8.5-octane-bookworm", "buildcache-8.5-octane-bookworm-amd64"]},
        {"id": 803, "tags": ["buildcache-8.5-octane-bookworm-arm64"]},
        {"id": 804, "tags": ["8.5-fpm-trixie"]},
        {"id": 805, "tags": ["buildcache-8.6-fpm-trixie-amd64"]},
        {"id": 806, "tags": ["sha256-" + "a" * 64 + ".sig"]},
        {"id": 807, "tags": ["0.1.0"]},
        {"id": 808, "tags": ["buildcache-8.5-octane-bookworm-amd64", "sha256-" + "b" * 64 + ".att"]},
    ],
}
PAGE_SIZE = 2


def check(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def executable(path: pathlib.Path) -> bool:
    return bool(path.stat().st_mode & stat.S_IXUSR)


class FakePackageServer:
    def __init__(self, fixture=None, fail_delete=()):
        self.fixture = {
            name: [dict(entry, tags=list(entry["tags"])) for entry in entries]
            for name, entries in (fixture or FIXTURE).items()
        }
        self.fail_delete = set(fail_delete)
        self.requests = []
        self.lock = threading.Lock()
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, fmt, *args):
                return

            def _expected_auth(self):
                return self.headers.get("Authorization") == "Bearer {}".format(TOKEN)

            def _send(self, status, payload=None, headers=None):
                body = b""
                if payload is not None:
                    body = json.dumps(payload).encode()
                self.send_response(status)
                if payload is not None:
                    self.send_header("Content-Type", "application/json")
                if headers:
                    for key, value in headers.items():
                        self.send_header(key, value)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                if body:
                    self.wfile.write(body)

            def _record(self, method):
                parsed = urllib.parse.urlsplit(self.path)
                decoded = urllib.parse.unquote(parsed.path)
                query = urllib.parse.parse_qs(parsed.query)
                with outer.lock:
                    outer.requests.append(
                        {
                            "method": method,
                            "path": decoded,
                            "raw_path": parsed.path,
                            "query": query,
                            "auth": self.headers.get("Authorization"),
                        }
                    )
                return decoded, query

            def do_GET(self):
                path, query = self._record("GET")
                if not self._expected_auth():
                    self._send(401, {"message": "bad credentials"})
                    return
                match = re.match(
                    r"^/users/flakolefluk/packages/container/(.+)/versions$", path
                )
                if not match:
                    self._send(404, {"message": "not found"})
                    return
                package = match.group(1)
                entries = outer.fixture.get(package)
                if entries is None:
                    self._send(404, {"message": "package not found"})
                    return
                page = int(query.get("page", ["1"])[0])
                start = (page - 1) * PAGE_SIZE
                subset = entries[start : start + PAGE_SIZE]
                headers = {}
                if start + PAGE_SIZE < len(entries):
                    encoded = urllib.parse.quote(package, safe="")
                    next_page = page + 1
                    link = "<http://127.0.0.1:{}/users/flakolefluk/packages/container/{}/versions?per_page=100&page={}>; rel=\"next\"".format(
                        self.server.server_address[1], encoded, next_page
                    )
                    headers["Link"] = link
                payload = [
                    {"id": entry["id"], "metadata": {"container": {"tags": entry["tags"]}}}
                    for entry in subset
                ]
                self._send(200, payload, headers)

            def do_DELETE(self):
                path, _ = self._record("DELETE")
                if not self._expected_auth():
                    self._send(401, {"message": "bad credentials"})
                    return
                match = re.match(
                    r"^/users/flakolefluk/packages/container/(.+)/versions/(\d+)$",
                    path,
                )
                if not match:
                    self._send(404, {"message": "not found"})
                    return
                package = match.group(1)
                version_id = int(match.group(2))
                if version_id in outer.fail_delete:
                    self._send(500, {"message": "backend failure"})
                    return
                entries = outer.fixture.get(package, [])
                remaining = [entry for entry in entries if entry["id"] != version_id]
                if len(remaining) == len(entries):
                    self._send(404, {"message": "version not found"})
                    return
                outer.fixture[package] = remaining
                self._send(204)

        self.httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)

    @property
    def url(self):
        return "http://127.0.0.1:{}".format(self.httpd.server_address[1])

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *exc):
        self.httpd.shutdown()
        self.httpd.server_close()
        self.thread.join(timeout=5)


def base_env(**extra):
    env = {k: v for k, v in os.environ.items() if k not in ("GH_TOKEN", "GITHUB_TOKEN")}
    env.update(extra)
    return env


def run_cleanup(args, env):
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
    )


def request_ids(requests, method):
    ids = []
    for request in requests:
        if request["method"] != method:
            continue
        match = re.match(
            r"^/users/flakolefluk/packages/container/(.+)/versions/(\d+)$",
            request["path"],
        )
        if match:
            ids.append((match.group(1), int(match.group(2))))
    return ids


def check_plan():
    with FakePackageServer() as server:
        result = run_cleanup(
            ["plan", "--api-url", server.url, "--token", TOKEN],
            base_env(),
        )
        check(result.returncode == 0, f"plan failed: {result.stderr}")
        out = result.stdout
        check("plan: 7 versions to delete, 8 kept" in out, f"unexpected plan summary: {out}")
        for version_id in (102, 103, 202, 301, 401, 501, 601):
            check(
                f"delete {version_id}:" in out,
                f"legacy version {version_id} should be deleted in the plan: {out}",
            )
        for version_id in (101, 104, 105, 106, 201, 203, 402, 502):
            check(
                f"keep {version_id}:" in out,
                f"protected version {version_id} should be kept in the plan: {out}",
            )
        for package in (
            "stratus/control-plane",
            "stratus/operator",
            "stratus/gateway",
            "stratus/wake-proxy",
            "stratus/mcp",
            "stratus/charts/stratus",
        ):
            check(package + ":" in out, f"plan should list package {package}")
        check("protected packages (never queried or deleted): stratus/rust, stratus/php" in out, "base images must be listed as protected")
        check("release tags protected: none" in out, "pre-release run should report no release tags")
        check(any(req["method"] == "GET" for req in server.requests), "plan should query versions")
        check(not any(req["method"] == "DELETE" for req in server.requests), "plan must not delete")
        for request in server.requests:
            check(
                "/stratus/rust/" not in request["path"]
                and "/stratus/php/" not in request["path"],
                f"base image package must never be queried: {request['path']}",
            )
            check(
                request["auth"] == f"Bearer {TOKEN}",
                "requests should send the bearer token",
            )
        pages = {
            tuple(req["query"].get("page", []))
            for req in server.requests
            if req["method"] == "GET"
        }
        check(len(pages) >= 2, "fake API should paginate via Link headers")
        check(
            "(protected tags: main, sha-" + "a" * 40 + ")" in out,
            "mixed version should name protected tags",
        )


def check_release_protection():
    with FakePackageServer() as server:
        result = run_cleanup(
            ["plan", "--api-url", server.url, "--token", TOKEN, "--release-tag", "v0.1.0"],
            base_env(),
        )
        check(result.returncode == 0, f"release plan failed: {result.stderr}")
        out = result.stdout
        check("release tags protected: v0.1.0" in out, "released tag should be reported protected")
        check("plan: 2 versions to delete, 13 kept" in out, f"only short sha tags should be legacy: {out}")
        check("delete 102:" in out and "delete 202:" in out, "short sha versions should remain removable")
        for version_id in (103, 201, 301, 401, 501):
            check(f"keep {version_id}:" in out, f"released 0.1.0 version {version_id} must be protected: {out}")

    with FakePackageServer() as server:
        bad = run_cleanup(
            ["plan", "--api-url", server.url, "--token", TOKEN, "--release-tag", "0.1.0"],
            base_env(),
        )
        check(bad.returncode != 0, "non-v release tag should be rejected")
        check("expected vX.Y.Z" in bad.stderr, "invalid release tag error should explain the format")


def check_auth():
    with FakePackageServer() as server:
        missing = run_cleanup(["plan", "--api-url", server.url], base_env())
        check(missing.returncode == 2, "missing token should fail with usage")
        check("missing GitHub token" in missing.stderr, "missing token error should be explicit")
        check(not server.requests, "missing token should not call the API")

        wrong = run_cleanup(
            ["plan", "--api-url", server.url, "--token", "secret-wrong-token"],
            base_env(),
        )
        check(wrong.returncode != 0, "401 from the API should fail")
        check("401" in wrong.stderr, "401 should be reported")
        check("secret-wrong-token" not in wrong.stderr + wrong.stdout, "token must not be printed")


def check_apply():
    with FakePackageServer() as server:
        refused = run_cleanup(
            ["apply", "--api-url", server.url, "--token", TOKEN],
            base_env(),
        )
        check(refused.returncode == 2, "apply without confirmation should fail")
        check("confirm-delete-legacy" in refused.stderr, "confirmation error should name the flag")
        check(not server.requests, "refused apply should not call the API")

    with FakePackageServer() as server:
        applied = run_cleanup(
            [
                "apply",
                "--confirm-delete-legacy",
                "--api-url",
                server.url,
                "--token",
                TOKEN,
            ],
            base_env(),
        )
        check(applied.returncode == 0, f"apply failed: {applied.stderr}")
        check(
            "apply: deleted 7 versions across 6 packages; 8 versions kept" in applied.stdout,
            f"unexpected apply summary: {applied.stdout}",
        )
        deleted = request_ids(server.requests, "DELETE")
        expected = [
            ("stratus/control-plane", 102),
            ("stratus/control-plane", 103),
            ("stratus/operator", 202),
            ("stratus/gateway", 301),
            ("stratus/wake-proxy", 401),
            ("stratus/mcp", 601),
            ("stratus/charts/stratus", 501),
        ]
        check(deleted == expected, f"unexpected delete set: {deleted}")
        remaining = {
            package: sorted(entry["id"] for entry in entries)
            for package, entries in server.fixture.items()
        }
        check(
            remaining
            == {
                "stratus/control-plane": [101, 104, 105, 106],
                "stratus/operator": [201, 203],
                "stratus/gateway": [],
                "stratus/wake-proxy": [402],
                "stratus/mcp": [],
                "stratus/charts/stratus": [502],
            },
            f"unexpected remaining versions: {remaining}",
        )

    with FakePackageServer(fail_delete={102}) as server:
        failed = run_cleanup(
            [
                "apply",
                "--confirm-delete-legacy",
                "--api-url",
                server.url,
                "--token",
                TOKEN,
            ],
            base_env(),
        )
        check(failed.returncode != 0, "delete API failure should fail the run")
        check("500" in failed.stderr, "delete failure status should be reported")
        check(
            request_ids(server.requests, "DELETE") == [("stratus/control-plane", 102)],
            "apply should stop on the first failed delete",
        )


def check_base_cleanup():
    with FakePackageServer(fixture=BASE_FIXTURE) as server:
        result = run_cleanup(
            ["plan-base", "--api-url", server.url, "--token", TOKEN],
            base_env(),
        )
        check(result.returncode == 0, f"base plan failed: {result.stderr}")
        out = result.stdout
        check("base plan: 4 versions to delete, 10 kept" in out, f"unexpected base plan summary: {out}")
        for version_id in (701, 801, 802, 803):
            check(
                f"delete {version_id}:" in out,
                f"bookworm base version {version_id} should be deleted in the plan: {out}",
            )
        for version_id in (702, 703, 704, 705, 706, 804, 805, 806, 807, 808):
            check(
                f"keep {version_id}:" in out,
                f"protected base version {version_id} should be kept in the plan: {out}",
            )
        check("base plan:" in out and "plan-base" not in out.replace("base plan:", ""), "base plan should point at apply-base")
        queried = {
            re.match(r"^/users/flakolefluk/packages/container/(.+)/versions$", request["path"]).group(1)
            for request in server.requests
            if request["method"] == "GET"
        }
        check(queried == {"stratus/rust", "stratus/php"}, f"base plan should only query base packages: {queried}")
        check(not any(req["method"] == "DELETE" for req in server.requests), "base plan must not delete")
        check(
            "retired allowlist: -bookworm base tags and buildcache-*-bookworm-{amd64,arm64} tags only" in out,
            "base plan should state the retired allowlist",
        )

    with FakePackageServer(fixture=BASE_FIXTURE) as server:
        refused = run_cleanup(
            ["apply-base", "--api-url", server.url, "--token", TOKEN],
            base_env(),
        )
        check(refused.returncode == 2, "apply-base without confirmation should fail")
        check(
            "confirm-retire-bookworm-base-tags" in refused.stderr,
            "base confirmation error should name the flag",
        )
        check(not server.requests, "refused base apply should not call the API")

    with FakePackageServer(fixture=BASE_FIXTURE) as server:
        applied = run_cleanup(
            [
                "apply-base",
                "--confirm-retire-bookworm-base-tags",
                "--api-url",
                server.url,
                "--token",
                TOKEN,
            ],
            base_env(),
        )
        check(applied.returncode == 0, f"base apply failed: {applied.stderr}")
        check(
            "base apply: deleted 4 versions across 2 packages; 10 versions kept" in applied.stdout,
            f"unexpected base apply summary: {applied.stdout}",
        )
        deleted = request_ids(server.requests, "DELETE")
        check(
            deleted
            == [
                ("stratus/rust", 701),
                ("stratus/php", 801),
                ("stratus/php", 802),
                ("stratus/php", 803),
            ],
            f"unexpected base delete set: {deleted}",
        )
        remaining = {
            package: sorted(entry["id"] for entry in entries)
            for package, entries in server.fixture.items()
        }
        check(
            remaining
            == {
                "stratus/rust": [702, 703, 704, 705, 706],
                "stratus/php": [804, 805, 806, 807, 808],
            },
            f"unexpected base remaining versions: {remaining}",
        )


def check_workflow_and_gates():
    check(executable(SCRIPT), "ghcr-legacy-cleanup.py should be executable")
    check(WORKFLOW.is_file(), "ghcr-cleanup workflow should exist")
    workflow = WORKFLOW.read_text()
    check("workflow_dispatch:" in workflow, "cleanup should be workflow_dispatch only")
    check("push:" not in workflow and "pull_request:" not in workflow, "cleanup must not run automatically")
    check("      apply:" in workflow, "workflow should expose the apply input")
    check("        default: false" in workflow, "apply should default to a dry-run plan")
    check("      confirm:" in workflow, "workflow should expose the confirm input")
    check("      target:" in workflow, "workflow should expose the target input")
    check("          - runtime-legacy" in workflow and "          - bookworm-base-tags" in workflow, "workflow should offer both cleanup targets")
    check("delete-legacy-ghcr-tags" in workflow, "workflow should require a typed confirmation phrase")
    check("retire-bookworm-base-tags" in workflow, "workflow should require the base-tag confirmation phrase")
    check("if: inputs.apply" in workflow, "confirmation step should only run for apply")
    check("if: inputs.target != 'bookworm-base-tags'" in workflow, "runtime cleanup should be skipped for base tags")
    check("if: inputs.target == 'bookworm-base-tags'" in workflow, "bookworm base cleanup should be guarded by target")
    check("python3 scripts/ghcr-legacy-cleanup.py plan-base" in workflow, "workflow should run the read-only base plan by default")
    check(
        "python3 scripts/ghcr-legacy-cleanup.py apply-base --confirm-retire-bookworm-base-tags" in workflow,
        "workflow should run the guarded base apply command",
    )
    check("packages: write" in workflow, "workflow needs packages write for version deletion")
    check("contents: read" in workflow, "workflow should keep contents read-only")
    check(workflow.count(CHECKOUT) == 1, "cleanup workflow should use the pinned checkout action")
    check("fetch-depth: 0" in workflow, "checkout should fetch release tags for protection")
    check("python3 scripts/ghcr-legacy-cleanup.py plan" in workflow, "workflow should run the read-only plan by default")
    check(
        "python3 scripts/ghcr-legacy-cleanup.py apply --confirm-delete-legacy" in workflow,
        "workflow should run the guarded apply command",
    )
    check("GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}" in workflow, "workflow should authenticate with GITHUB_TOKEN")
    check(
        workflow.index("Require deletion confirmation") < workflow.index("Run runtime legacy GHCR cleanup"),
        "confirmation must be checked before cleanup runs",
    )
    check("scripts/test-ghcr-cleanup.py" in CI_LOCAL.read_text(), "ci-local should run the cleanup tests")
    check("scripts/test-ghcr-cleanup.py" in CI_WORKFLOW.read_text(), "CI should run the cleanup tests")
    compile(SCRIPT.read_text(), str(SCRIPT), "exec")
    pins = subprocess.run(
        [sys.executable, str(CHECK_ACTION_PINS)],
        cwd=ROOT,
        text=True,
        capture_output=True,
    )
    check(pins.returncode == 0, f"action pins check failed: {pins.stderr}")
    check(
        "action pins ok: 85 references (10 actions) in 6 files" in pins.stdout,
        f"unexpected action pin summary: {pins.stdout}",
    )


def main():
    check_plan()
    check_release_protection()
    check_auth()
    check_apply()
    check_base_cleanup()
    check_workflow_and_gates()
    print("legacy GHCR cleanup checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
