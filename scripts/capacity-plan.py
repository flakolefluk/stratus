#!/usr/bin/env python3
"""Estimate how many apps, environments, and previews fit on a Stratus cluster.

The script reads live cluster capacity (`kubectl`), current control-plane
inventory and `/metrics`, then either:

- reports current allocation, Postgres connection headroom, and how many
  additional environments/previews fit after a reserve (`--reserve-percent`);
- or checks an explicit target plan (`--apps N --environments N --previews N`)
  against platform baseline + per-unit footprints, exiting 1 when it does not
  fit;
- or runs fully offline with `--plan-only` against a hypothetical node shape
  (defaults to the v0.1 2 vCPU / 4 GiB / 110 pod target).

See docs/35-capacity-plan.md for the model and assumptions.

Usage:
    export STRATUS_TOKEN=$(cat /tmp/stratus-token)
    python3 scripts/capacity-plan.py --base-url http://127.0.0.1:8000
    python3 scripts/capacity-plan.py --plan-only --apps 4 --environments 8 --previews 4
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request
from dataclasses import dataclass
from typing import Any

MIB = 1024 * 1024
GIB = 1024 * MIB


class CapacityError(RuntimeError):
    pass


# ---------------------------------------------------------------------------
# Quantity parsing and formatting
# ---------------------------------------------------------------------------

_QUANTITY = re.compile(r"^\s*([0-9]+(?:\.[0-9]+)?)\s*([a-zA-Z]*)\s*$")


def _split_quantity(raw: str) -> tuple[float, str]:
    match = _QUANTITY.match(str(raw))
    if not match:
        raise CapacityError(f"invalid quantity: {raw!r}")
    return float(match.group(1)), match.group(2)


def parse_cpu_millis(raw: str) -> int:
    value, suffix = _split_quantity(raw)
    if suffix == "":
        return int(round(value * 1000))
    if suffix == "m":
        return int(round(value))
    raise CapacityError(f"invalid CPU quantity: {raw!r}")


_BYTE_UNITS = {
    "": 1,
    "k": 1000,
    "M": 1000**2,
    "G": 1000**3,
    "T": 1000**4,
    "Ki": 1024,
    "Mi": 1024**2,
    "Gi": 1024**3,
    "Ti": 1024**4,
}


def parse_memory_bytes(raw: str) -> int:
    value, suffix = _split_quantity(raw)
    if suffix not in _BYTE_UNITS:
        raise CapacityError(f"invalid byte quantity: {raw!r}")
    return int(round(value * _BYTE_UNITS[suffix]))


def format_cpu(millis: int) -> str:
    return f"{millis / 1000:.2f}"


def format_bytes(value: int) -> str:
    if value >= GIB:
        return f"{value / GIB:.2f}Gi"
    if value >= MIB:
        return f"{value / MIB:.2f}Mi"
    if value >= 1024:
        return f"{value / 1024:.2f}Ki"
    return f"{value}B"


# ---------------------------------------------------------------------------
# Model
# ---------------------------------------------------------------------------


@dataclass
class Footprint:
    cpu_millis: int = 0
    memory_bytes: int = 0
    pods: int = 0
    storage_bytes: int = 0

    def added(self, other: "Footprint", count: int = 1) -> "Footprint":
        return Footprint(
            self.cpu_millis + other.cpu_millis * count,
            self.memory_bytes + other.memory_bytes * count,
            self.pods + other.pods * count,
            self.storage_bytes + other.storage_bytes * count,
        )

    def scaled(self, factor: float) -> "Footprint":
        return Footprint(
            int(round(self.cpu_millis * factor)),
            int(round(self.memory_bytes * factor)),
            int(math.floor(self.pods * factor)),
            int(round(self.storage_bytes * factor)),
        )

    def as_dict(self) -> dict[str, Any]:
        return {
            "cpu_millis": self.cpu_millis,
            "cpu": format_cpu(self.cpu_millis),
            "memory_bytes": self.memory_bytes,
            "memory": format_bytes(self.memory_bytes),
            "pods": self.pods,
            "storage_bytes": self.storage_bytes,
            "storage": format_bytes(self.storage_bytes),
        }


def max_additional(available: Footprint, unit: Footprint) -> tuple[int, str | None]:
    """Return (count, limiting_dimension) for how many `unit`s fit."""
    limits: list[tuple[int, str]] = []
    if unit.cpu_millis > 0:
        limits.append((max(0, available.cpu_millis) // unit.cpu_millis, "cpu"))
    if unit.memory_bytes > 0:
        limits.append((max(0, available.memory_bytes) // unit.memory_bytes, "memory"))
    if unit.pods > 0:
        limits.append((max(0, available.pods) // unit.pods, "pods"))
    if unit.storage_bytes > 0 and available.storage_bytes > 0:
        limits.append((max(0, available.storage_bytes) // unit.storage_bytes, "storage"))
    if not limits:
        return (0, None)
    # Stable order: the first dimension with the smallest count wins ties.
    return min(limits, key=lambda item: item[0])


def check_fit(required: Footprint, usable: Footprint) -> tuple[bool, list[str]]:
    exceeded: list[str] = []
    if required.cpu_millis > usable.cpu_millis:
        exceeded.append(
            f"cpu {format_cpu(required.cpu_millis)} > {format_cpu(usable.cpu_millis)}"
        )
    if required.memory_bytes > usable.memory_bytes:
        exceeded.append(
            f"memory {format_bytes(required.memory_bytes)} > {format_bytes(usable.memory_bytes)}"
        )
    if required.pods > usable.pods:
        exceeded.append(f"pods {required.pods} > {usable.pods}")
    if usable.storage_bytes > 0 and required.storage_bytes > usable.storage_bytes:
        exceeded.append(
            f"storage {format_bytes(required.storage_bytes)} > {format_bytes(usable.storage_bytes)}"
        )
    return (not exceeded, exceeded)


# ---------------------------------------------------------------------------
# Live collection
# ---------------------------------------------------------------------------


def kubectl_json(kubectl: str, args: list[str], timeout: float) -> dict[str, Any]:
    try:
        proc = subprocess.run(
            [kubectl, *args, "-o", "json"],
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except FileNotFoundError as error:
        raise CapacityError(f"kubectl not found: {kubectl}") from error
    except subprocess.TimeoutExpired as error:
        raise CapacityError(f"kubectl {' '.join(args)} timed out") from error
    if proc.returncode != 0:
        detail = proc.stderr.strip().splitlines()[-1:] or ["unknown error"]
        raise CapacityError(f"kubectl {' '.join(args)} failed: {detail[0]}")
    try:
        data = json.loads(proc.stdout)
    except json.JSONDecodeError as error:
        raise CapacityError(f"kubectl {' '.join(args)} returned invalid JSON") from error
    if not isinstance(data, dict):
        raise CapacityError(f"kubectl {' '.join(args)} returned unexpected JSON")
    return data


def collect_nodes(kubectl: str, timeout: float) -> tuple[Footprint, int]:
    data = kubectl_json(kubectl, ["get", "nodes"], timeout)
    items = data.get("items") or []
    total = Footprint()
    ephemeral = 0
    for node in items:
        allocatable = ((node.get("status") or {}).get("allocatable")) or {}
        if "cpu" not in allocatable or "memory" not in allocatable or "pods" not in allocatable:
            raise CapacityError("node allocatable is missing cpu, memory, or pods")
        total.cpu_millis += parse_cpu_millis(str(allocatable["cpu"]))
        total.memory_bytes += parse_memory_bytes(str(allocatable["memory"]))
        total.pods += int(str(allocatable["pods"]))
        if allocatable.get("ephemeral-storage"):
            try:
                ephemeral += parse_memory_bytes(str(allocatable["ephemeral-storage"]))
            except CapacityError:
                pass
    if not items:
        raise CapacityError("cluster has no nodes")
    return total, ephemeral


def _container_requests(containers: list[dict[str, Any]]) -> tuple[int, int]:
    cpu = 0
    memory = 0
    for container in containers or []:
        requests = ((container.get("resources") or {}).get("requests")) or {}
        if requests.get("cpu"):
            cpu += parse_cpu_millis(str(requests["cpu"]))
        if requests.get("memory"):
            memory += parse_memory_bytes(str(requests["memory"]))
    return cpu, memory


def collect_pod_requests(kubectl: str, timeout: float) -> tuple[Footprint, int]:
    data = kubectl_json(kubectl, ["get", "pods", "-A"], timeout)
    allocated = Footprint()
    total_seen = 0
    for pod in data.get("items") or []:
        phase = ((pod.get("status") or {}).get("phase")) or ""
        if phase in ("Succeeded", "Failed"):
            continue
        spec = pod.get("spec") or {}
        total_seen += 1
        cpu, memory = _container_requests(spec.get("containers") or [])
        # Kubernetes schedules the larger of the sum of app containers and
        # the largest init container request.
        init_cpu, init_memory = _container_requests(spec.get("initContainers") or [])
        cpu = max(cpu, init_cpu)
        memory = max(memory, init_memory)
        allocated.cpu_millis += cpu
        allocated.memory_bytes += memory
        allocated.pods += 1
    return allocated, total_seen


def collect_pvc_storage(kubectl: str, timeout: float) -> dict[str, Any]:
    data = kubectl_json(kubectl, ["get", "pvc", "-A"], timeout)
    total = 0
    claims = 0
    bound = 0
    for pvc in data.get("items") or []:
        claims += 1
        if ((pvc.get("status") or {}).get("phase")) == "Bound":
            bound += 1
        requests = (((pvc.get("spec") or {}).get("resources") or {}).get("requests")) or {}
        if requests.get("storage"):
            total += parse_memory_bytes(str(requests["storage"]))
    return {"bytes": total, "claims": claims, "bound": bound}


class HttpClient:
    def __init__(self, base_url: str, token: str, timeout: float) -> None:
        self.base_url = base_url.rstrip("/")
        self.token = token
        self.timeout = timeout
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def get(self, path: str, *, auth: bool = True) -> str:
        headers = {"accept": "application/json"}
        if auth and self.token:
            headers["authorization"] = f"Bearer {self.token}"
            headers["x-stratus-client"] = "stratus-capacity-plan/1.0"
        req = urllib.request.Request(self.base_url + path, headers=headers, method="GET")
        try:
            with self.opener.open(req, timeout=self.timeout) as response:
                return response.read().decode("utf-8", "replace")
        except urllib.error.HTTPError as error:
            raise CapacityError(f"GET {path} -> HTTP {error.code}") from error
        except urllib.error.URLError as error:
            raise CapacityError(f"GET {path} failed: {error.reason}") from error


def _json_list(body: str) -> list[Any]:
    parsed = json.loads(body)
    if isinstance(parsed, list):
        return parsed
    if isinstance(parsed, dict) and isinstance(parsed.get("data"), list):
        return parsed["data"]
    raise CapacityError("expected a JSON list")


def collect_api(client: HttpClient) -> dict[str, Any]:
    if not client.token:
        return {"status": "skipped", "reason": "no token"}
    try:
        apps = [item for item in _json_list(client.get("/api/applications")) if isinstance(item, dict)]
        counts = {
            "applications": len(apps),
            "environments": 0,
            "previews": 0,
            "databases": 0,
            "caches": 0,
            "queues": 0,
        }
        for app in apps:
            slug = app.get("slug") or app.get("name")
            if not slug:
                continue
            environments = _json_list(client.get(f"/api/applications/{slug}/environments"))
            counts["environments"] += sum(
                1
                for env in environments
                if isinstance(env, dict) and env.get("status") != "preview"
            )
            previews = _json_list(client.get(f"/api/applications/{slug}/previews"))
            counts["previews"] += sum(1 for item in previews if isinstance(item, dict))
            for kind in ("databases", "caches", "queues"):
                items = _json_list(client.get(f"/api/applications/{slug}/{kind}"))
                counts[kind] += sum(1 for item in items if isinstance(item, dict))
        return {"status": "ok", "counts": counts}
    except (CapacityError, json.JSONDecodeError) as error:
        return {"status": "unavailable", "error": str(error)}


def _parse_gauges(text: str, names: list[str]) -> dict[str, float]:
    wanted = set(names)
    values: dict[str, float] = {}
    for line in text.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split()
        if len(parts) < 2:
            continue
        metric = parts[0].split("{", 1)[0]
        if metric in wanted:
            try:
                values[metric] = float(parts[1])
            except ValueError:
                continue
    return values


def collect_postgres(client: HttpClient, threshold: float, per_replica: int) -> dict[str, Any]:
    try:
        text = client.get("/metrics", auth=False)
    except CapacityError as error:
        return {"status": "unavailable", "error": str(error)}
    gauges = _parse_gauges(
        text,
        [
            "stratus_postgres_connections_used",
            "stratus_postgres_connections_max",
            "stratus_postgres_connection_saturation",
        ],
    )
    used = gauges.get("stratus_postgres_connections_used")
    maximum = gauges.get("stratus_postgres_connections_max")
    saturation = gauges.get("stratus_postgres_connection_saturation")
    if used is None or maximum is None or maximum <= 0:
        return {"status": "unavailable", "error": "postgres metrics not found in /metrics"}
    if saturation is None:
        saturation = used / maximum
    replica_budget = int(math.floor(maximum * threshold / per_replica)) if per_replica > 0 else None
    return {
        "status": "ok",
        "used": round(used, 2),
        "max": int(round(maximum)),
        "saturation": round(saturation, 4),
        "threshold": threshold,
        "connections_per_replica": per_replica,
        "max_control_plane_replicas": replica_budget,
        "over_threshold": saturation >= threshold,
    }


# ---------------------------------------------------------------------------
# Report building
# ---------------------------------------------------------------------------


def build_plan(args: argparse.Namespace) -> dict[str, Any]:
    env_unit = Footprint(
        parse_cpu_millis(args.environment_cpu),
        parse_memory_bytes(args.environment_memory),
        args.environment_replicas,
    )
    preview_unit = Footprint(
        parse_cpu_millis(args.preview_cpu),
        parse_memory_bytes(args.preview_memory),
        args.preview_replicas,
    )
    preview_db_unit = Footprint(
        parse_cpu_millis(args.preview_db_cpu),
        parse_memory_bytes(args.preview_db_memory),
        1,
        parse_memory_bytes(args.preview_db_storage),
    )
    platform = Footprint(
        parse_cpu_millis(args.platform_cpu),
        parse_memory_bytes(args.platform_memory),
        args.platform_pods,
        parse_memory_bytes(args.platform_storage),
    )

    report: dict[str, Any] = {
        "mode": "plan" if args.plan_only else "live",
        "assumptions": {
            "reserve_percent": args.reserve_percent,
            "platform": platform.as_dict(),
            "environment": env_unit.as_dict(),
            "preview": preview_unit.as_dict(),
            "preview_database": preview_db_unit.as_dict() if args.preview_database else None,
            "preview_includes_database": args.preview_database,
        },
    }

    node_override: dict[str, Any] = {}
    if args.node_cpu:
        node_override["cpu_millis"] = parse_cpu_millis(args.node_cpu)
    if args.node_memory:
        node_override["memory_bytes"] = parse_memory_bytes(args.node_memory)
    if args.node_pods:
        node_override["pods"] = args.node_pods

    if args.plan_only:
        allocatable = Footprint(
            parse_cpu_millis(args.node_cpu or "2"),
            parse_memory_bytes(args.node_memory or "4Gi"),
            args.node_pods or 110,
        )
        report["source"] = "plan-only"
    else:
        allocatable, ephemeral = collect_nodes(args.kubectl, args.timeout)
        report["source"] = "kubectl"
        report["node_ephemeral_storage"] = ephemeral
        if "cpu_millis" in node_override:
            allocatable.cpu_millis = node_override["cpu_millis"]
        if "memory_bytes" in node_override:
            allocatable.memory_bytes = node_override["memory_bytes"]
        if "pods" in node_override:
            allocatable.pods = node_override["pods"]

    reserve_factor = 1.0 - (args.reserve_percent / 100.0)
    usable = Footprint(
        int(math.floor(allocatable.cpu_millis * reserve_factor)),
        int(math.floor(allocatable.memory_bytes * reserve_factor)),
        int(math.floor(allocatable.pods * reserve_factor)),
        allocatable.storage_bytes,
    )
    report["allocatable"] = allocatable.as_dict()
    report["usable"] = usable.as_dict()

    if args.storage_capacity:
        usable.storage_bytes = parse_memory_bytes(args.storage_capacity)
        report["storage_capacity"] = usable.storage_bytes

    def attach_capacity(headroom: Footprint) -> None:
        report["headroom"] = headroom.as_dict()
        env_fit, env_limit = max_additional(headroom, env_unit)
        preview_effective = (
            preview_unit.added(preview_db_unit) if args.preview_database else preview_unit
        )
        preview_fit, preview_limit = max_additional(headroom, preview_effective)
        report["additional"] = {
            "environments": {"fit": env_fit, "limited_by": env_limit},
            "previews": {"fit": preview_fit, "limited_by": preview_limit},
        }

    if not args.plan_only:
        current, pod_count = collect_pod_requests(args.kubectl, args.timeout)
        pvc = collect_pvc_storage(args.kubectl, args.timeout)
        report["current"] = current.as_dict()
        report["current"]["pods_seen"] = pod_count
        report["pvc"] = {
            "bytes": pvc["bytes"],
            "storage": format_bytes(pvc["bytes"]),
            "claims": pvc["claims"],
            "bound": pvc["bound"],
        }
        client = HttpClient(
            args.base_url,
            args.token or os.environ.get("STRATUS_TOKEN", ""),
            args.timeout,
        )
        report["api"] = collect_api(client)
        report["postgres"] = collect_postgres(
            client, args.postgres_alert_threshold, args.connections_per_replica
        )
        attach_capacity(
            Footprint(
                max(0, usable.cpu_millis - current.cpu_millis),
                max(0, usable.memory_bytes - current.memory_bytes),
                max(0, usable.pods - current.pods),
                max(0, (usable.storage_bytes or 0) - pvc["bytes"]),
            )
        )
    else:
        attach_capacity(
            Footprint(
                max(0, usable.cpu_millis - platform.cpu_millis),
                max(0, usable.memory_bytes - platform.memory_bytes),
                max(0, usable.pods - platform.pods),
                max(0, usable.storage_bytes - platform.storage_bytes),
            )
        )

    target_requested = bool(args.apps or args.environments or args.previews)
    if target_requested:
        required = platform
        required = required.added(env_unit, args.environments)
        preview_effective = preview_unit.added(preview_db_unit) if args.preview_database else preview_unit
        required = required.added(preview_effective, args.previews)
        fits, exceeded = check_fit(required, usable)
        report["target"] = {
            "apps": args.apps,
            "environments": args.environments,
            "previews": args.previews,
            "required": required.as_dict(),
            "fits": fits,
            "exceeded": exceeded,
        }
        if report["mode"] == "live":
            report["mode"] = "live+plan"

    if args.target_rps:
        if args.token_rate_per_minute <= 0:
            raise CapacityError("--token-rate-per-minute must be positive")
        tokens = int(math.ceil(args.target_rps * 60.0 / args.token_rate_per_minute))
        report["api_reference"] = {
            "target_rps": args.target_rps,
            "token_rate_per_minute": args.token_rate_per_minute,
            "tokens_required": tokens,
            "measured_single_host_rps": args.measured_rps,
            "exceeds_measured_baseline": args.target_rps > args.measured_rps,
        }

    return report


def print_human(report: dict[str, Any]) -> None:
    print("Stratus capacity plan")
    alloc = report["allocatable"]
    usable = report["usable"]
    print(
        f"allocatable: cpu={alloc['cpu']} mem={alloc['memory']} pods={alloc['pods']}"
        f" usable_after_reserve(cpu={usable['cpu']} mem={usable['memory']} pods={usable['pods']})"
    )
    if "current" in report:
        current = report["current"]
        pvc = report["pvc"]
        print(
            f"current: cpu={current['cpu']} mem={current['memory']} pods={current['pods']}"
            f" pvc={pvc['storage']} ({pvc['bound']}/{pvc['claims']} bound)"
        )
    api = report.get("api")
    if api:
        if api.get("status") == "ok":
            c = api["counts"]
            print(
                "counts: "
                f"apps={c['applications']} environments={c['environments']} previews={c['previews']}"
                f" databases={c['databases']} caches={c['caches']} queues={c['queues']}"
            )
        else:
            reason = api.get("error") or api.get("reason") or "unavailable"
            print(f"counts: {api.get('status')} ({reason})")
    pg = report.get("postgres")
    if pg:
        if pg.get("status") == "ok":
            flag = " OVER_THRESHOLD" if pg["over_threshold"] else ""
            print(
                f"postgres: used={pg['used']} max={pg['max']} saturation={pg['saturation']}"
                f" threshold={pg['threshold']} replica_budget={pg['max_control_plane_replicas']}{flag}"
            )
        else:
            print(f"postgres: unavailable ({pg.get('error')})")
    if "headroom" in report:
        head = report["headroom"]
        print(f"headroom: cpu={head['cpu']} mem={head['memory']} pods={head['pods']}")
    if "additional" in report:
        env = report["additional"]["environments"]
        prev = report["additional"]["previews"]
        print(
            f"additional: environments={env['fit']} (limited_by={env['limited_by']})"
            f" previews={prev['fit']} (limited_by={prev['limited_by']})"
        )
    target = report.get("target")
    if target:
        req = target["required"]
        verdict = "fits" if target["fits"] else "DOES NOT FIT"
        print(
            f"target: apps={target['apps']} environments={target['environments']}"
            f" previews={target['previews']} requires cpu={req['cpu']} mem={req['memory']}"
            f" pods={req['pods']} storage={req['storage']} -> {verdict}"
        )
        for item in target["exceeded"]:
            print(f"  exceeded: {item}")
    api_ref = report.get("api_reference")
    if api_ref:
        flag = " (above measured single-host baseline)" if api_ref["exceeds_measured_baseline"] else ""
        print(
            f"api: target_rps={api_ref['target_rps']} tokens_required={api_ref['tokens_required']}"
            f" at {api_ref['token_rate_per_minute']}/min{flag}"
        )


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Estimate Stratus apps/environments/previews capacity on a cluster."
    )
    parser.add_argument("--apps", type=int, default=0, help="target applications (metadata only)")
    parser.add_argument("--environments", type=int, default=0, help="target non-preview environments")
    parser.add_argument("--previews", type=int, default=0, help="target previews")
    parser.add_argument("--preview-database", action="store_true", help="include a branched DB per preview")
    parser.add_argument("--environment-cpu", default="100m")
    parser.add_argument("--environment-memory", default="128Mi")
    parser.add_argument("--environment-replicas", type=int, default=1)
    parser.add_argument("--preview-cpu", default="100m")
    parser.add_argument("--preview-memory", default="128Mi")
    parser.add_argument("--preview-replicas", type=int, default=1)
    parser.add_argument("--preview-db-cpu", default="250m")
    parser.add_argument("--preview-db-memory", default="256Mi")
    parser.add_argument("--preview-db-storage", default="2Gi")
    parser.add_argument("--platform-cpu", default="500m")
    parser.add_argument("--platform-memory", default="768Mi")
    parser.add_argument("--platform-pods", type=int, default=11)
    parser.add_argument("--platform-storage", default="11Gi")
    parser.add_argument("--reserve-percent", type=int, default=20)
    parser.add_argument("--storage-capacity", default="", help="optional PVC storage ceiling")
    parser.add_argument("--node-cpu", default="", help="override allocatable CPU (e.g. 2 or 2000m)")
    parser.add_argument("--node-memory", default="", help="override allocatable memory (e.g. 4Gi)")
    parser.add_argument("--node-pods", type=int, default=0, help="override allocatable pod slots")
    parser.add_argument("--plan-only", action="store_true", help="skip kubectl and API calls")
    parser.add_argument("--base-url", default="http://127.0.0.1:8000")
    parser.add_argument("--token", default="")
    parser.add_argument("--kubectl", default="kubectl")
    parser.add_argument("--timeout", type=float, default=10.0)
    parser.add_argument("--postgres-alert-threshold", type=float, default=0.8)
    parser.add_argument("--connections-per-replica", type=int, default=10)
    parser.add_argument("--target-rps", type=float, default=0.0)
    parser.add_argument("--token-rate-per-minute", type=int, default=600)
    parser.add_argument("--measured-rps", type=float, default=1476.6)
    parser.add_argument("--json", action="store_true", help="emit JSON instead of text")
    args = parser.parse_args(argv)
    if args.apps < 0 or args.environments < 0 or args.previews < 0:
        parser.error("target counts must be non-negative")
    if args.environment_replicas < 1 or args.preview_replicas < 1:
        parser.error("replica counts must be positive")
    if args.platform_pods < 0:
        parser.error("platform pods must be non-negative")
    if not 0 <= args.reserve_percent < 100:
        parser.error("reserve percent must be between 0 and 99")
    if not 0 < args.postgres_alert_threshold <= 1:
        parser.error("postgres alert threshold must be in (0, 1]")
    return args


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    try:
        report = build_plan(args)
    except CapacityError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    if args.json:
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print_human(report)
    target = report.get("target")
    if target and not target["fits"] and (args.apps or args.environments or args.previews):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
