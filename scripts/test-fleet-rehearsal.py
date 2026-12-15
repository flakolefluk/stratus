#!/usr/bin/env python3
"""Offline contract tests for scripts/fleet-rehearsal.py.

Starts a small in-process fake control plane that mimics the token, budget,
usage, approval, effect-gate, and cleanup endpoints the rehearsal touches,
then runs the real script as a subprocess against it. Run from the repository
root or via make ci.
"""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "fleet-rehearsal.py"
MASTER = "master-token"


class FakeState:
    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.tokens: dict[int, dict[str, Any]] = {
            1: {
                "id": 1,
                "name": "master",
                "actor": "human",
                "scopes": "read,write",
                "budget_requests": None,
                "budget_used": 0,
                "require_approval": False,
                "allowed_clients": None,
                "last_used_client": None,
                "secret": MASTER,
            }
        }
        self.by_secret = {MASTER: 1}
        self.next_token = 2
        self.approvals: dict[int, dict[str, Any]] = {}
        self.next_approval = 1
        self.usage: dict[tuple[int, str], int] = {}
        self.active_reads = 0
        self.max_active_reads = 0
        self.calls: list[str] = []
        self.read_delay = 0.01


STATE = FakeState()


def client_allowed(patterns: str | None, client: str | None) -> bool:
    if not patterns:
        return True
    if not client:
        return False
    for raw in patterns.split(","):
        pattern = raw.strip()
        if not pattern:
            continue
        if pattern.endswith("*"):
            if client.startswith(pattern[:-1]):
                return True
        elif pattern == client:
            return True
    return False


def has_scope(scopes: str, required: str) -> bool:
    parts = {part.strip() for part in scopes.split(",") if part.strip()}
    if required == "read":
        return bool(parts & {"read", "deploy", "manage", "admin", "write"})
    if required == "admin":
        return bool(parts & {"admin", "write"})
    return required in parts


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
        return

    def send_json(self, status: int, payload: Any, headers: dict[str, str] | None = None) -> None:
        data = json.dumps(payload).encode() if payload is not None else b""
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        for key, value in (headers or {}).items():
            self.send_header(key, value)
        self.end_headers()
        if data and self.command != "HEAD":
            self.wfile.write(data)

    def send_empty(self, status: int) -> None:
        self.send_response(status)
        self.send_header("content-length", "0")
        self.end_headers()

    def read_json(self) -> Any:
        length = int(self.headers.get("content-length") or 0)
        if length <= 0:
            return None
        raw = self.rfile.read(length)
        return json.loads(raw) if raw else None

    def dispatch(self, method: str) -> None:
        parsed = urllib.parse.urlsplit(self.path)
        path = parsed.path
        query = urllib.parse.parse_qs(parsed.query)
        with STATE.lock:
            STATE.calls.append(f"{method} {path}")
        auth = self.headers.get("authorization", "")
        secret = auth.removeprefix("Bearer ").strip() if auth.startswith("Bearer ") else ""
        with STATE.lock:
            token_id = STATE.by_secret.get(secret)
            token = dict(STATE.tokens[token_id]) if token_id and token_id in STATE.tokens else None
        if token is None:
            self.send_json(401, {"error": "missing bearer token" if not secret else "invalid bearer token"})
            return
        client = self.headers.get("x-stratus-client")
        if not client_allowed(token["allowed_clients"], client):
            self.send_json(
                403,
                {
                    "error": "this token does not allow the calling client",
                    "code": "client_not_allowed",
                },
            )
            return

        if path == "/api/health" and method == "GET":
            self.send_json(200, {"status": "ok"})
            return

        if path == "/api/tokens" and method == "POST":
            if not has_scope(token["scopes"], "admin"):
                self.send_json(403, {"error": "scope", "code": "insufficient_scope"})
                return
            body = self.read_json() or {}
            with STATE.lock:
                new_id = STATE.next_token
                STATE.next_token += 1
                new_secret = f"stratus_probe_{new_id}"
                row = {
                    "id": new_id,
                    "name": body.get("name", ""),
                    "actor": body.get("actor", "human"),
                    "scopes": ",".join(body.get("scopes") or ["read", "write"]),
                    "budget_requests": body.get("budget_requests"),
                    "budget_used": 0,
                    "require_approval": bool(body.get("require_approval", False)),
                    "allowed_clients": body.get("allowed_clients"),
                    "last_used_client": None,
                    "secret": new_secret,
                }
                STATE.tokens[new_id] = row
                STATE.by_secret[new_secret] = new_id
            self.send_json(
                200,
                {
                    "id": new_id,
                    "name": row["name"],
                    "scopes": row["scopes"].split(","),
                    "actor": row["actor"],
                    "budget_requests": row["budget_requests"],
                    "require_approval": row["require_approval"],
                    "allowed_clients": row["allowed_clients"],
                    "token": new_secret,
                },
            )
            return

        if path == "/api/tokens" and method == "GET":
            if not has_scope(token["scopes"], "admin"):
                self.send_json(403, {"error": "scope", "code": "insufficient_scope"})
                return
            with STATE.lock:
                rows = [
                    {
                        "id": row["id"],
                        "name": row["name"],
                        "actor": row["actor"],
                        "scopes": row["scopes"],
                        "budget_requests": row["budget_requests"],
                        "budget_used": row["budget_used"],
                        "require_approval": row["require_approval"],
                        "allowed_clients": row["allowed_clients"],
                        "last_used_client": row["last_used_client"],
                    }
                    for row in sorted(STATE.tokens.values(), key=lambda item: item["id"], reverse=True)
                ]
            self.send_json(200, rows)
            return

        if path == "/api/usage/api" and method == "GET":
            if not has_scope(token["scopes"], "admin"):
                self.send_json(403, {"error": "scope", "code": "insufficient_scope"})
                return
            with STATE.lock:
                per_token: dict[int, dict[str, Any]] = {}
                total = 0
                for (usage_token_id, usage_client), requests in STATE.usage.items():
                    total += requests
                    label = STATE.tokens.get(usage_token_id, {}).get("name", f"token-{usage_token_id}")
                    actor = STATE.tokens.get(usage_token_id, {}).get("actor", "human")
                    entry = per_token.setdefault(
                        usage_token_id,
                        {
                            "token_id": usage_token_id,
                            "token_name": label,
                            "actor": actor,
                            "requests": 0,
                            "clients": [],
                        },
                    )
                    entry["requests"] += requests
                    entry["clients"].append({"client": usage_client, "requests": requests})
                tokens = sorted(per_token.values(), key=lambda item: item["requests"], reverse=True)
            self.send_json(200, {"days": int(query.get("days", ["1"])[0]), "requests": total, "tokens": tokens})
            return

        if path == "/api/applications" and method == "GET":
            if not has_scope(token["scopes"], "read"):
                self.send_json(403, {"error": "scope", "code": "insufficient_scope"})
                return
            with STATE.lock:
                STATE.active_reads += 1
                STATE.max_active_reads = max(STATE.max_active_reads, STATE.active_reads)
            try:
                time.sleep(STATE.read_delay)
            finally:
                with STATE.lock:
                    STATE.active_reads -= 1
            with STATE.lock:
                row = STATE.tokens[token_id]
                limit = row["budget_requests"]
                used = row["budget_used"]
                if limit is not None and used >= limit:
                    denied = {"limit": limit, "used": used}
                    headers = {}
                else:
                    row["budget_used"] = used + 1
                    row["last_used_client"] = client
                    key = (token_id, client or "unknown")
                    STATE.usage[key] = STATE.usage.get(key, 0) + 1
                    denied = None
                    headers = {}
                    if limit is not None:
                        headers["x-stratus-budget-limit"] = str(limit)
                        headers["x-stratus-budget-remaining"] = str(max(0, limit - (used + 1)))
            if denied is not None:
                self.send_json(
                    429,
                    {
                        "error": "token request budget exhausted",
                        "code": "budget_exhausted",
                        "budget_requests": denied["limit"],
                        "budget_used": denied["used"],
                    },
                    {
                        "x-stratus-budget-limit": str(denied["limit"]),
                        "x-stratus-budget-remaining": "0",
                    },
                )
                return
            self.send_json(200, [], headers)
            return

        if path.startswith("/api/approvals/") and path.endswith("/approve") and method == "POST":
            if token["actor"] == "agent":
                self.send_json(
                    403,
                    {"error": "agent tokens cannot decide approvals; a human must decide", "code": "agent_cannot_decide"},
                )
                return
            if not has_scope(token["scopes"], "admin"):
                self.send_json(403, {"error": "scope", "code": "insufficient_scope"})
                return
            try:
                approval_id = int(path.split("/")[3])
            except (IndexError, ValueError):
                self.send_json(404, {"error": "approval not found"})
                return
            with STATE.lock:
                approval = STATE.approvals.get(approval_id)
                if not approval:
                    self.send_json(404, {"error": "approval not found"})
                    return
                if approval["status"] != "pending":
                    self.send_json(409, {"error": "approval is not pending"})
                    return
                approval["status"] = "approved"
                approval["decided_by"] = token["name"]
            self.send_json(200, {"id": approval_id, "status": "approved"})
            return

        if path == "/api/approvals/bulk" and method == "POST":
            if token["actor"] == "agent":
                self.send_json(403, {"code": "agent_cannot_decide"})
                return
            if not has_scope(token["scopes"], "admin"):
                self.send_json(403, {"error": "scope", "code": "insufficient_scope"})
                return
            body = self.read_json() or {}
            decision = body.get("decision")
            status = "approved" if decision == "approve" else "rejected" if decision == "reject" else ""
            if not status:
                self.send_json(422, {"error": "decision must be approve or reject", "code": "invalid_decision"})
                return
            decided, skipped = [], []
            with STATE.lock:
                for raw_id in body.get("ids", []):
                    approval_id = int(raw_id)
                    approval = STATE.approvals.get(approval_id)
                    if not approval:
                        skipped.append({"id": approval_id, "reason": "not found"})
                    elif approval["status"] != "pending":
                        skipped.append({"id": approval_id, "reason": "approval is not pending or has expired"})
                    else:
                        approval["status"] = status
                        approval["decided_by"] = token["name"]
                        decided.append(approval_id)
            self.send_json(200, {"decision": decision, "decided": decided, "skipped": skipped})
            return

        if path.startswith("/api/tokens/") and method == "DELETE":
            try:
                target_id = int(path.rsplit("/", 1)[1])
            except ValueError:
                self.send_json(404, {"error": "not found"})
                return
            if not has_scope(token["scopes"], "admin"):
                self.send_json(403, {"error": "scope", "code": "insufficient_scope"})
                return
            if token["actor"] == "agent" and token["require_approval"]:
                approval_header = self.headers.get("x-stratus-approval")
                if not approval_header:
                    length = int(self.headers.get("content-length") or 0)
                    raw_body = self.rfile.read(length) if length else b""
                    digest = hashlib.sha256(f"DELETE|{path}|".encode() + raw_body).hexdigest()
                    with STATE.lock:
                        approval_id = STATE.next_approval
                        STATE.next_approval += 1
                        STATE.approvals[approval_id] = {
                            "id": approval_id,
                            "status": "pending",
                            "digest": digest,
                            "requested_by": token["name"],
                            "consumed_at": None,
                        }
                    self.send_json(
                        202,
                        {
                            "status": "approval_required",
                            "code": "approval_required",
                            "approval_id": approval_id,
                            "digest": digest,
                            "summary": f"DELETE {path.removeprefix('/api')}",
                            "expires_at": "2099-01-01T00:00:00Z",
                            "message": "A human must approve this action.",
                        },
                    )
                    return
                try:
                    approval_id = int(approval_header)
                except ValueError:
                    self.send_json(409, {"error": "approval not found", "code": "approval_invalid"})
                    return
                length = int(self.headers.get("content-length") or 0)
                raw_body = self.rfile.read(length) if length else b""
                expected_digest = hashlib.sha256(f"DELETE|{path}|".encode() + raw_body).hexdigest()
                with STATE.lock:
                    approval = STATE.approvals.get(approval_id)
                    if not approval:
                        self.send_json(409, {"error": "approval not found", "code": "approval_invalid"})
                        return
                    if approval["consumed_at"] is not None:
                        self.send_json(409, {"error": "approval was already used", "code": "approval_consumed"})
                        return
                    if approval["status"] != "approved":
                        self.send_json(409, {"error": "approval is not approved", "code": "approval_not_approved"})
                        return
                    if approval["digest"] != expected_digest:
                        self.send_json(409, {"error": "approval does not match this request", "code": "approval_mismatch"})
                        return
                    approval["consumed_at"] = "now"
                    existed = STATE.tokens.pop(target_id, None) is not None
                    if existed:
                        STATE.by_secret.pop(next((k for k, v in STATE.by_secret.items() if v == target_id), ""), None)
                if existed:
                    self.send_empty(204)
                else:
                    self.send_json(404, {"error": "not found"})
                return
            with STATE.lock:
                existed = STATE.tokens.pop(target_id, None) is not None
                if existed:
                    STATE.by_secret = {k: v for k, v in STATE.by_secret.items() if v != target_id}
            if existed:
                self.send_empty(204)
            else:
                self.send_json(404, {"error": "not found"})
            return

        self.send_json(404, {"error": "not found", "code": "not_found"})

    def do_GET(self) -> None:  # noqa: N802
        self.dispatch("GET")

    def do_POST(self) -> None:  # noqa: N802
        self.dispatch("POST")

    def do_DELETE(self) -> None:  # noqa: N802
        self.dispatch("DELETE")


def start_server() -> tuple[ThreadingHTTPServer, threading.Thread, str]:
    global STATE
    STATE = FakeState()
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    host, port = server.server_address
    return server, thread, f"http://{host}:{port}"


def run_script(base_url: str, *extra: str) -> subprocess.CompletedProcess[str]:
    command = [
        sys.executable,
        str(SCRIPT),
        "--base-url",
        base_url,
        "--token",
        MASTER,
        "--fleet-size",
        "3",
        "--fleet-requests",
        "9",
        "--concurrency",
        "4",
        "--budget-limit",
        "2",
        "--storm-size",
        "3",
        "--timeout",
        "10",
        *extra,
    ]
    return subprocess.run(command, capture_output=True, text=True, timeout=60)


def test_success() -> None:
    server, thread, base_url = start_server()
    try:
        result = run_script(base_url)
        if result.returncode != 0:
            raise AssertionError(f"expected success, got {result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}")
        for needle in (
            "PASS fleet rehearsal",
            "fleet: tokens=3 requests=9 concurrency=4",
            "attributed=3/3",
            "budget: limit=2 admitted=2 denied=2 code=budget_exhausted headers=ok",
            "approvals: storm=3 approved=1 rejected=2 agent_decision=blocked single_use=ok",
            "cleanup: probe tokens removed",
        ):
            if needle not in result.stdout:
                raise AssertionError(f"missing output {needle!r}\nstdout:\n{result.stdout}")
        if STATE.max_active_reads < 2:
            raise AssertionError(f"requests did not overlap; max active reads={STATE.max_active_reads}")
        if set(STATE.tokens) != {1}:
            raise AssertionError(f"probe tokens left behind: {sorted(STATE.tokens)}")
        pending = [approval for approval in STATE.approvals.values() if approval["status"] == "pending"]
        if pending:
            raise AssertionError(f"pending approvals left behind: {pending}")
        if len(STATE.approvals) != 3:
            raise AssertionError(f"expected 3 storm approvals, got {len(STATE.approvals)}")
        statuses = sorted(approval["status"] for approval in STATE.approvals.values())
        if statuses != ["approved", "rejected", "rejected"]:
            raise AssertionError(f"unexpected approval statuses: {statuses}")
        approved = [approval for approval in STATE.approvals.values() if approval["status"] == "approved"]
        if not all(approval["consumed_at"] for approval in approved):
            raise AssertionError("approved action was not consumed")
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)


def test_failure_cleans_up() -> None:
    server, thread, base_url = start_server()
    try:
        result = run_script(base_url, "--endpoint", "/api/missing")
        if result.returncode == 0:
            raise AssertionError("expected a non-zero exit for a missing endpoint")
        if "FAIL fleet rehearsal" not in result.stderr:
            raise AssertionError(f"missing failure line\nstderr:\n{result.stderr}")
        if set(STATE.tokens) != {1}:
            raise AssertionError(f"cleanup left probe tokens behind: {sorted(STATE.tokens)}")
        if not any(call.startswith("DELETE /api/tokens/") for call in STATE.calls):
            raise AssertionError("cleanup never deleted probe tokens")
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)


def main() -> int:
    tests = [test_success, test_failure_cleans_up]
    for test in tests:
        test()
        print(f"ok {test.__name__}")
    print(f"fleet rehearsal tests passed ({len(tests)})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
