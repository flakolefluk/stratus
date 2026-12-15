#!/usr/bin/env python3
"""Rehearse a simulated agent fleet against a live control plane.

This is an end-to-end load rehearsal for the agent-first surface, not a
microbenchmark. It creates throwaway scoped tokens and exercises:

1. A fleet of agent tokens sending concurrent authenticated reads, with
   latency percentiles, status counts, and per-token/client usage attribution.
2. A lifetime token budget: admitted requests carry budget headers, excess
   requests get 429 `budget_exhausted`, and no request slips through.
3. An approval storm: agent tokens with `require_approval` make destructive
   requests concurrently, agents are refused when they try to decide their own
   approvals, a human approves one and bulk-rejects the rest, the approved
   action runs exactly once, and a rejected approval cannot run.

All probe tokens and pending approvals are cleaned up on exit, including on
failure (pass --keep to leave them for debugging). The script only needs
Python 3 and a platform-admin API token.

Usage:
    export STRATUS_TOKEN=$(cat /tmp/stratus-token)
    python3 scripts/fleet-rehearsal.py --base-url http://127.0.0.1:8000

See docs/14-agent-fleet-operations.md for the runbook and capacity notes.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import sys
import time
import urllib.error
import urllib.request
import uuid
from dataclasses import dataclass
from typing import Any


@dataclass
class Response:
    status: int
    headers: dict[str, str]
    body: Any
    raw: str

    @property
    def code(self) -> str:
        if isinstance(self.body, dict):
            value = self.body.get("code")
            if isinstance(value, str):
                return value
        return ""


class RehearsalError(RuntimeError):
    pass


class Client:
    def __init__(self, base_url: str, timeout: float) -> None:
        self.base_url = base_url.rstrip("/")
        self.timeout = timeout
        # Never route localhost probes through an ambient proxy.
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def request(
        self,
        method: str,
        path: str,
        *,
        token: str | None = None,
        client: str | None = None,
        body: dict[str, Any] | None = None,
        approval: int | None = None,
    ) -> Response:
        data = None
        headers = {"accept": "application/json"}
        if body is not None:
            data = json.dumps(body).encode()
            headers["content-type"] = "application/json"
        if token:
            headers["authorization"] = f"Bearer {token}"
        if client:
            headers["x-stratus-client"] = client
        if approval is not None:
            headers["x-stratus-approval"] = str(approval)
        req = urllib.request.Request(self.base_url + path, data=data, headers=headers, method=method)
        try:
            with self.opener.open(req, timeout=self.timeout) as response:
                raw = response.read().decode("utf-8", "replace")
                status = response.status
                header_map = {key.lower(): value for key, value in response.headers.items()}
        except urllib.error.HTTPError as error:
            raw = error.read().decode("utf-8", "replace")
            status = error.code
            header_map = {key.lower(): value for key, value in error.headers.items()}
        except urllib.error.URLError as error:
            raise RehearsalError(f"{method} {path} failed: {error.reason}") from error
        parsed: Any = None
        if raw.strip():
            try:
                parsed = json.loads(raw)
            except json.JSONDecodeError:
                parsed = None
        return Response(status, header_map, parsed, raw)


def expect(response: Response, status: int, context: str) -> Response:
    if response.status != status:
        body = response.raw[:300].strip()
        raise RehearsalError(f"{context}: expected HTTP {status}, got {response.status}: {body}")
    return response


def expect_code(response: Response, status: int, code: str, context: str) -> Response:
    expect(response, status, context)
    if response.code != code:
        body = response.raw[:300].strip()
        raise RehearsalError(f"{context}: expected code `{code}`, got `{response.code or 'none'}`: {body}")
    return response


def percentile(values: list[float], fraction: float) -> float:
    if not values:
        return 0.0
    ordered = sorted(values)
    index = (len(ordered) - 1) * fraction
    lower = int(index)
    upper = min(lower + 1, len(ordered) - 1)
    weight = index - lower
    return ordered[lower] * (1 - weight) + ordered[upper] * weight


def create_token(
    client: Client,
    master: str,
    run: str,
    name: str,
    *,
    actor: str,
    scopes: list[str],
    control_client: str,
    budget: int | None = None,
    require_approval: bool = False,
    allowed_clients: str | None = None,
) -> tuple[int, str, str]:
    payload: dict[str, Any] = {
        "name": f"{run}-{name}",
        "actor": actor,
        "scopes": scopes,
    }
    if budget is not None:
        payload["budget_requests"] = budget
    if require_approval:
        payload["require_approval"] = True
    if allowed_clients:
        payload["allowed_clients"] = allowed_clients
    response = expect(
        client.request("POST", "/api/tokens", token=master, client=control_client, body=payload),
        200,
        f"create token {name}",
    )
    data = response.body
    if not isinstance(data, dict) or "id" not in data or "token" not in data:
        raise RehearsalError(f"create token {name}: unexpected response {response.raw[:200]}")
    return int(data["id"]), str(data["token"]), str(data["name"])


def pick_code(response: Response) -> str:
    return response.code or str(response.status)


def run(args: argparse.Namespace) -> int:
    master = args.token or os.environ.get("STRATUS_TOKEN", "")
    if not master:
        print("error: pass --token or set STRATUS_TOKEN to a platform-admin token", file=sys.stderr)
        return 2
    if args.fleet_size < 1 or args.fleet_requests < 1 or args.concurrency < 1:
        print("error: fleet size, requests, and concurrency must be positive", file=sys.stderr)
        return 2
    if args.budget_limit < 1 or args.storm_size < 1:
        print("error: budget limit and storm size must be positive", file=sys.stderr)
        return 2

    client = Client(args.base_url, args.timeout)
    run = f"load-{uuid.uuid4().hex[:8]}"
    control_client = f"{args.client}-control"
    probe_token_ids: list[int] = []
    created_approval_ids: list[int] = []
    report: dict[str, Any] = {"run": run, "base_url": args.base_url, "checks": {}}

    print(f"Stratus fleet rehearsal run={run} base={args.base_url}")
    try:
        health = expect(
            client.request("GET", "/api/health", token=master, client=control_client),
            200,
            "preflight health",
        )
        if not isinstance(health.body, dict) or health.body.get("status") != "ok":
            raise RehearsalError(f"preflight health: unexpected body {health.raw[:200]}")

        # Create every probe credential up front so failure paths can clean up
        # in one place.
        fleet: list[dict[str, Any]] = []
        expected_per_fleet: dict[int, int] = {}
        for index in range(1, args.fleet_size + 1):
            token_id, plaintext, name = create_token(
                client,
                master,
                run,
                f"fleet-{index}",
                actor="agent",
                scopes=["read"],
                control_client=control_client,
                budget=max(50, args.fleet_requests),
                allowed_clients=f"{args.client}*",
            )
            probe_token_ids.append(token_id)
            fleet.append({"id": token_id, "token": plaintext, "name": name})
            expected_per_fleet[token_id] = 0

        budget_id, budget_token, _ = create_token(
            client,
            master,
            run,
            "budget",
            actor="agent",
            scopes=["read"],
            control_client=control_client,
            budget=args.budget_limit,
            allowed_clients=f"{args.client}*",
        )
        probe_token_ids.append(budget_id)

        storm: list[dict[str, Any]] = []
        for index in range(1, args.storm_size + 1):
            token_id, plaintext, name = create_token(
                client,
                master,
                run,
                f"storm-{index}",
                actor="agent",
                scopes=["admin"],
                control_client=control_client,
                require_approval=True,
                allowed_clients=f"{args.client}*",
            )
            probe_token_ids.append(token_id)
            target_id, _, _ = create_token(
                client,
                master,
                run,
                f"target-{index}",
                actor="human",
                scopes=["read"],
                control_client=control_client,
            )
            probe_token_ids.append(target_id)
            storm.append(
                {
                    "id": token_id,
                    "token": plaintext,
                    "name": name,
                    "target_id": target_id,
                }
            )

        # Phase 1: concurrent reads across the simulated fleet.
        assignments: list[dict[str, Any]] = []
        for index in range(args.fleet_requests):
            member = fleet[index % len(fleet)]
            assignments.append(member)
            expected_per_fleet[member["id"]] += 1

        def fleet_call(member: dict[str, Any]) -> tuple[int, str, float]:
            started = time.perf_counter()
            response = client.request(
                "GET",
                args.endpoint,
                token=member["token"],
                client=args.client,
            )
            elapsed = time.perf_counter() - started
            return response.status, pick_code(response), elapsed

        phase_started = time.perf_counter()
        with concurrent.futures.ThreadPoolExecutor(max_workers=args.concurrency) as pool:
            results = list(pool.map(fleet_call, assignments))
        phase_elapsed = max(time.perf_counter() - phase_started, 0.000001)

        statuses: dict[int, int] = {}
        latencies: list[float] = []
        failures = []
        for status, code, elapsed in results:
            statuses[status] = statuses.get(status, 0) + 1
            latencies.append(elapsed * 1000)
            if status != 200:
                failures.append(f"{status} {code}".strip())
        if failures:
            raise RehearsalError(
                f"fleet reads: {len(failures)}/{len(results)} failed (first: {failures[0]})"
            )

        usage_response = expect(
            client.request("GET", "/api/usage/api?days=1", token=master, client=control_client),
            200,
            "usage report",
        )
        usage_body = usage_response.body if isinstance(usage_response.body, dict) else {}
        usage_by_token = {
            int(item.get("token_id")): item
            for item in usage_body.get("tokens", [])
            if isinstance(item, dict) and isinstance(item.get("token_id"), int)
        }
        tokens_response = expect(
            client.request("GET", "/api/tokens", token=master, client=control_client),
            200,
            "token inventory",
        )
        inventory = {
            int(item.get("id")): item
            for item in (tokens_response.body if isinstance(tokens_response.body, list) else [])
            if isinstance(item, dict) and isinstance(item.get("id"), int)
        }

        attributed = 0
        for member in fleet:
            token_id = member["id"]
            expected = expected_per_fleet[token_id]
            entry = usage_by_token.get(token_id)
            if not entry or int(entry.get("requests", 0)) < expected:
                got = entry.get("requests") if entry else 0
                raise RehearsalError(
                    f"usage attribution for {member['name']}: expected {expected}, got {got}"
                )
            clients = {
                item.get("client"): int(item.get("requests", 0))
                for item in entry.get("clients", [])
                if isinstance(item, dict)
            }
            if clients.get(args.client, 0) < expected:
                raise RehearsalError(
                    f"client attribution for {member['name']}: expected {expected} for "
                    f"`{args.client}`, got {clients.get(args.client, 0)}"
                )
            row = inventory.get(token_id)
            if not row or int(row.get("budget_used", 0)) != expected:
                raise RehearsalError(
                    f"budget_used for {member['name']}: expected {expected}, "
                    f"got {row.get('budget_used') if row else 'missing'}"
                )
            if row.get("last_used_client") != args.client:
                raise RehearsalError(
                    f"last_used_client for {member['name']}: expected `{args.client}`, "
                    f"got `{row.get('last_used_client')}`"
                )
            attributed += 1

        rps = len(results) / phase_elapsed
        p50 = percentile(latencies, 0.50)
        p95 = percentile(latencies, 0.95)
        p99 = percentile(latencies, 0.99)
        print(
            f"fleet: tokens={len(fleet)} requests={len(results)} concurrency={args.concurrency} "
            f"rps={rps:.1f} p50={p50:.1f}ms p95={p95:.1f}ms p99={p99:.1f}ms "
            f"statuses={','.join(f'{key}={value}' for key, value in sorted(statuses.items()))} "
            f"attributed={attributed}/{len(fleet)}"
        )
        report["checks"]["fleet"] = {
            "tokens": len(fleet),
            "requests": len(results),
            "concurrency": args.concurrency,
            "rps": round(rps, 1),
            "p50_ms": round(p50, 1),
            "p95_ms": round(p95, 1),
            "p99_ms": round(p99, 1),
            "statuses": statuses,
            "attributed": attributed,
        }

        # Phase 2: lifetime token budget under concurrency. All requests are
        # fired at once so a read-modify-write race would over-admit.
        def budget_call(_: int) -> Response:
            return client.request("GET", args.endpoint, token=budget_token, client=args.client)

        with concurrent.futures.ThreadPoolExecutor(
            max_workers=min(args.concurrency, args.budget_limit + 2)
        ) as pool:
            budget_responses = list(pool.map(budget_call, range(args.budget_limit + 2)))

        admitted_responses = [response for response in budget_responses if response.status == 200]
        denied_responses = [response for response in budget_responses if response.status == 429]
        other_responses = [
            response for response in budget_responses if response.status not in (200, 429)
        ]
        if other_responses:
            raise RehearsalError(
                f"budget concurrency: unexpected status {other_responses[0].status}: "
                f"{other_responses[0].raw[:200]}"
            )
        if len(admitted_responses) != args.budget_limit or len(denied_responses) != 2:
            raise RehearsalError(
                f"budget exhaustion: admitted={len(admitted_responses)} "
                f"denied={len(denied_responses)}, expected {args.budget_limit}/2"
            )
        remaining_values = []
        for response in admitted_responses:
            limit_header = response.headers.get("x-stratus-budget-limit")
            remaining_header = response.headers.get("x-stratus-budget-remaining")
            if limit_header != str(args.budget_limit):
                raise RehearsalError(
                    f"budget header: limit={limit_header}, expected {args.budget_limit}"
                )
            try:
                remaining_values.append(int(remaining_header or "-1"))
            except ValueError:
                raise RehearsalError(
                    f"budget header: invalid remaining {remaining_header!r}"
                ) from None
        if sorted(remaining_values) != list(range(args.budget_limit)):
            raise RehearsalError(
                f"budget headers: remaining={sorted(remaining_values)}, "
                f"expected {list(range(args.budget_limit))}"
            )
        for response in denied_responses:
            if response.code != "budget_exhausted":
                raise RehearsalError(
                    f"budget denial: expected code budget_exhausted, got `{response.code or 'none'}`"
                )
            if response.headers.get("x-stratus-budget-remaining") != "0":
                raise RehearsalError("budget denial: missing x-stratus-budget-remaining: 0")
            if response.headers.get("x-stratus-budget-limit") != str(args.budget_limit):
                raise RehearsalError(
                    f"budget denial: missing x-stratus-budget-limit: {args.budget_limit}"
                )

        budget_inventory = expect(
            client.request("GET", "/api/tokens", token=master, client=control_client),
            200,
            "budget token inventory",
        )
        budget_row = next(
            (
                item
                for item in (
                    budget_inventory.body if isinstance(budget_inventory.body, list) else []
                )
                if isinstance(item, dict) and item.get("id") == budget_id
            ),
            None,
        )
        if not budget_row or int(budget_row.get("budget_used", -1)) != args.budget_limit:
            raise RehearsalError(
                f"budget_used after exhaustion: expected {args.budget_limit}, "
                f"got {budget_row.get('budget_used') if budget_row else 'missing'}"
            )

        admitted = len(admitted_responses)
        denied = len(denied_responses)
        print(
            f"budget: limit={args.budget_limit} admitted={admitted} denied={denied} "
            "code=budget_exhausted headers=ok"
        )
        report["checks"]["budget"] = {
            "limit": args.budget_limit,
            "admitted": admitted,
            "denied": denied,
        }

        # Phase 3: concurrent approval storm.
        def storm_call(member: dict[str, Any]) -> Response:
            return client.request(
                "DELETE",
                f"/api/tokens/{member['target_id']}",
                token=member["token"],
                client=args.client,
            )

        with concurrent.futures.ThreadPoolExecutor(max_workers=min(args.concurrency, len(storm))) as pool:
            storm_responses = list(pool.map(storm_call, storm))

        approvals: list[tuple[dict[str, Any], int]] = []
        seen_ids: set[int] = set()
        for member, response in zip(storm, storm_responses):
            expect_code(response, 202, "approval_required", f"approval storm {member['name']}")
            body = response.body if isinstance(response.body, dict) else {}
            if "approval_id" not in body:
                raise RehearsalError(f"approval storm {member['name']}: missing approval_id")
            approval_id = int(body["approval_id"])
            if approval_id in seen_ids:
                raise RehearsalError(f"approval storm: duplicate approval id {approval_id}")
            seen_ids.add(approval_id)
            created_approval_ids.append(approval_id)
            approvals.append((member, approval_id))

        approved_member, approved_id = approvals[0]
        rejected = approvals[1:]
        expect_code(
            client.request(
                "POST",
                f"/api/approvals/{approved_id}/approve",
                token=approved_member["token"],
                client=args.client,
            ),
            403,
            "agent_cannot_decide",
            "agent deciding its own approval",
        )

        decided = expect(
            client.request(
                "POST",
                f"/api/approvals/{approved_id}/approve",
                token=master,
                client=control_client,
            ),
            200,
            "human approve",
        )
        decided_body = decided.body if isinstance(decided.body, dict) else {}
        if decided_body.get("status") != "approved":
            raise RehearsalError(f"human approve: unexpected status {decided_body.get('status')}")

        if rejected:
            bulk = expect(
                client.request(
                    "POST",
                    "/api/approvals/bulk",
                    token=master,
                    client=control_client,
                    body={
                        "ids": [approval_id for _, approval_id in rejected],
                        "decision": "reject",
                        "note": f"{run} rehearsal cleanup",
                    },
                ),
                200,
                "bulk reject",
            )
            bulk_body = bulk.body if isinstance(bulk.body, dict) else {}
            decided_ids = set(bulk_body.get("decided", []))
            expected_ids = {approval_id for _, approval_id in rejected}
            if decided_ids != expected_ids or bulk_body.get("skipped"):
                raise RehearsalError(
                    f"bulk reject: decided={sorted(decided_ids)} expected={sorted(expected_ids)} "
                    f"skipped={bulk_body.get('skipped')}"
                )

        retry_headers = client.request(
            "DELETE",
            f"/api/tokens/{approved_member['target_id']}",
            token=approved_member["token"],
            client=args.client,
            approval=approved_id,
        )
        expect(retry_headers, 204, "approved action retry")

        consumed = expect_code(
            client.request(
                "DELETE",
                f"/api/tokens/{approved_member['target_id']}",
                token=approved_member["token"],
                client=args.client,
                approval=approved_id,
            ),
            409,
            "approval_consumed",
            "approval reuse",
        )
        if consumed.code != "approval_consumed":
            raise RehearsalError("approval reuse was not rejected with approval_consumed")

        if rejected:
            rejected_member, rejected_id = rejected[0]
            rejected_retry = expect_code(
                client.request(
                    "DELETE",
                    f"/api/tokens/{rejected_member['target_id']}",
                    token=rejected_member["token"],
                    client=args.client,
                    approval=rejected_id,
                ),
                409,
                "approval_not_approved",
                "rejected approval retry",
            )
            if rejected_retry.code != "approval_not_approved":
                raise RehearsalError("rejected approval was not refused with approval_not_approved")

        tokens_after = expect(
            client.request("GET", "/api/tokens", token=master, client=control_client),
            200,
            "token inventory after approval",
        )
        after_ids = {
            int(item.get("id"))
            for item in (tokens_after.body if isinstance(tokens_after.body, list) else [])
            if isinstance(item, dict) and isinstance(item.get("id"), int)
        }
        if approved_member["target_id"] in after_ids:
            raise RehearsalError("approved action did not delete its target token")
        if rejected and rejected[0][0]["target_id"] not in after_ids:
            raise RehearsalError("rejected action mutated its target token")

        print(
            f"approvals: storm={len(approvals)} approved=1 rejected={len(rejected)} "
            "agent_decision=blocked single_use=ok"
        )
        report["checks"]["approvals"] = {
            "storm": len(approvals),
            "approved": 1,
            "rejected": len(rejected),
            "agent_decision_blocked": True,
            "single_use": True,
        }
    except RehearsalError as error:
        print(f"FAIL fleet rehearsal: {error}", file=sys.stderr)
        report["error"] = str(error)
        code = 1
    except Exception as error:  # noqa: BLE001 - surface unexpected API shapes without a traceback
        print(f"FAIL fleet rehearsal: unexpected error: {error}", file=sys.stderr)
        report["error"] = str(error)
        code = 1
    else:
        print(f"PASS fleet rehearsal run={run}")
        code = 0
    finally:
        pending_note = ""
        if created_approval_ids:
            try:
                client.request(
                    "POST",
                    "/api/approvals/bulk",
                    token=master,
                    client=control_client,
                    body={"ids": created_approval_ids, "decision": "reject", "note": f"{run} cleanup"},
                )
            except RehearsalError:
                pass
        if not args.keep:
            deleted = 0
            cleanup_failed = 0
            for token_id in probe_token_ids:
                try:
                    response = client.request(
                        "DELETE", f"/api/tokens/{token_id}", token=master, client=control_client
                    )
                    if response.status in (200, 204, 404):
                        deleted += 1
                    else:
                        cleanup_failed += 1
                except RehearsalError:
                    cleanup_failed += 1
            pending_note = f" cleanup=deleted {deleted}/{len(probe_token_ids)}"
            if cleanup_failed:
                pending_note += f" failed={cleanup_failed}"
                code = 1
            print(f"cleanup: probe tokens removed ({deleted}/{len(probe_token_ids)})")
        else:
            print(f"cleanup: skipped (--keep) tokens={probe_token_ids} approvals={created_approval_ids}")
        if args.report:
            report["probe_token_ids"] = probe_token_ids
            report["approval_ids"] = created_approval_ids
            report["cleanup"] = pending_note.strip()
            try:
                with open(args.report, "w", encoding="utf-8") as handle:
                    json.dump(report, handle, indent=2, sort_keys=True)
                    handle.write("\n")
            except OSError as error:
                print(f"warning: could not write report {args.report}: {error}", file=sys.stderr)
    return code


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--base-url",
        default=os.environ.get("STRATUS_API_URL", "http://127.0.0.1:8000"),
        help="control-plane URL (default: STRATUS_API_URL or http://127.0.0.1:8000)",
    )
    parser.add_argument(
        "--token",
        default="",
        help="platform-admin API token (default: STRATUS_TOKEN)",
    )
    parser.add_argument("--endpoint", default="/api/applications", help="read endpoint for fleet and budget phases")
    parser.add_argument("--client", default="stratus-loadtest/1.0", help="X-Stratus-Client sent by probe tokens")
    parser.add_argument("--fleet-size", type=int, default=8, help="number of fleet tokens (default 8)")
    parser.add_argument("--fleet-requests", type=int, default=48, help="total fleet requests (default 48)")
    parser.add_argument("--concurrency", type=int, default=12, help="concurrent requests (default 12)")
    parser.add_argument("--budget-limit", type=int, default=3, help="probe token lifetime budget (default 3)")
    parser.add_argument("--storm-size", type=int, default=6, help="concurrent approval requests (default 6)")
    parser.add_argument("--timeout", type=float, default=30.0, help="HTTP timeout in seconds (default 30)")
    parser.add_argument("--report", default="", help="optional path to write a JSON report")
    parser.add_argument("--keep", action="store_true", help="leave probe tokens and approvals for debugging")
    args = parser.parse_args()
    return run(args)


if __name__ == "__main__":
    sys.exit(main())
