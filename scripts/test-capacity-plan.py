#!/usr/bin/env python3
"""Offline tests for scripts/capacity-plan.py.

Covers quantity parsing, footprint math, and the CLI end to end against a fake
`kubectl` and an in-process fake control plane. Run from the repository root
or via make ci.
"""

from __future__ import annotations

import importlib.util
import json
import os
import stat
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "capacity-plan.py"
TOKEN = "master-token"


def load_module():
    spec = importlib.util.spec_from_file_location("capacity_plan", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


cp = load_module()


class FakeApi:
    def __init__(self) -> None:
        self.requests: list[str] = []

    def start(self) -> ThreadingHTTPServer:
        state = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *args) -> None:  # noqa: A002
                return

            def send_body(self, status: int, body: str, content_type: str) -> None:
                data = body.encode()
                self.send_response(status)
                self.send_header("content-type", content_type)
                self.send_header("content-length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def do_GET(self) -> None:  # noqa: N802
                path = self.path.split("?", 1)[0]
                state.requests.append(path)
                if path == "/metrics":
                    body = "\n".join(
                        [
                            "# HELP stratus_postgres_connections_used used",
                            "stratus_postgres_connections_used 11",
                            "stratus_postgres_connections_max 100",
                            "stratus_postgres_connection_saturation 0.11",
                        ]
                    )
                    self.send_body(200, body, "text/plain")
                    return
                if self.headers.get("authorization") != f"Bearer {TOKEN}":
                    self.send_body(401, '{"message":"Unauthenticated"}', "application/json")
                    return
                routes = {
                    "/api/applications": [{"id": 1, "slug": "siren"}],
                    "/api/applications/siren/environments": [
                        {"id": 1, "status": "active"},
                        {"id": 2, "status": "active"},
                        {"id": 3, "status": "preview"},
                    ],
                    "/api/applications/siren/previews": [{"id": 1}],
                    "/api/applications/siren/databases": [{"id": 1}],
                    "/api/applications/siren/caches": [],
                    "/api/applications/siren/queues": [{"id": 1}],
                }
                if path in routes:
                    self.send_body(200, json.dumps(routes[path]), "application/json")
                    return
                self.send_body(404, '{"message":"Not Found"}', "application/json")

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        return server


NODES = {
    "items": [
        {
            "metadata": {"name": "node-1"},
            "status": {
                "allocatable": {
                    "cpu": "10",
                    "memory": "8195968Ki",
                    "pods": "110",
                    "ephemeral-storage": "22784Mi",
                }
            },
        }
    ]
}
PODS = {
    "items": [
        {
            "metadata": {"name": "app"},
            "status": {"phase": "Running"},
            "spec": {
                "containers": [{"resources": {"requests": {"cpu": "250m", "memory": "256Mi"}}}],
                "initContainers": [{"resources": {"requests": {"cpu": "100m", "memory": "512Mi"}}}],
            },
        },
        {
            "metadata": {"name": "idle"},
            "status": {"phase": "Running"},
            "spec": {"containers": [{"resources": {}}]},
        },
        {
            "metadata": {"name": "done-job"},
            "status": {"phase": "Succeeded"},
            "spec": {"containers": [{"resources": {"requests": {"cpu": "2", "memory": "4Gi"}}}]},
        },
    ]
}
PVCS = {
    "items": [
        {
            "metadata": {"name": "a"},
            "status": {"phase": "Bound"},
            "spec": {"resources": {"requests": {"storage": "5Gi"}}},
        },
        {
            "metadata": {"name": "b"},
            "status": {"phase": "Pending"},
            "spec": {"resources": {"requests": {"storage": "2Gi"}}},
        },
    ]
}


class CapacityPlanTest(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.work = Path(self.temp.name)
        fixtures = self.work / "fixtures"
        fixtures.mkdir()
        (fixtures / "nodes.json").write_text(json.dumps(NODES))
        (fixtures / "pods.json").write_text(json.dumps(PODS))
        (fixtures / "pvcs.json").write_text(json.dumps(PVCS))
        kubectl = self.work / "kubectl"
        kubectl.write_text(
            "#!/usr/bin/env bash\n"
            'case "$*" in\n'
            f'  "get nodes -o json") cat "{fixtures}/nodes.json" ;;\n'
            f'  "get pods -A -o json") cat "{fixtures}/pods.json" ;;\n'
            f'  "get pvc -A -o json") cat "{fixtures}/pvcs.json" ;;\n'
            '  *) echo "unexpected kubectl: $*" >&2; exit 2 ;;\n'
            "esac\n"
        )
        kubectl.chmod(kubectl.stat().st_mode | stat.S_IXUSR)
        self.kubectl = str(kubectl)

    def tearDown(self) -> None:
        self.temp.cleanup()

    def run_script(self, args: list[str], env: dict[str, str] | None = None):
        merged = {key: value for key, value in os.environ.items() if key != "STRATUS_TOKEN"}
        merged.update(env or {})
        return subprocess.run(
            [sys.executable, str(SCRIPT), *args],
            capture_output=True,
            text=True,
            env=merged,
            timeout=30,
        )

    def test_quantities(self) -> None:
        self.assertEqual(cp.parse_cpu_millis("100m"), 100)
        self.assertEqual(cp.parse_cpu_millis("2"), 2000)
        self.assertEqual(cp.parse_cpu_millis("0.5"), 500)
        self.assertEqual(cp.parse_memory_bytes("128Mi"), 128 * 1024 * 1024)
        self.assertEqual(cp.parse_memory_bytes("1Gi"), 1024**3)
        self.assertEqual(cp.parse_memory_bytes("500M"), 500_000_000)
        self.assertEqual(cp.format_bytes(1024**3), "1.00Gi")
        self.assertEqual(cp.format_cpu(1500), "1.50")
        with self.assertRaises(cp.CapacityError):
            cp.parse_cpu_millis("nope")
        with self.assertRaises(cp.CapacityError):
            cp.parse_memory_bytes("12XB")

    def test_max_additional_limits(self) -> None:
        available = cp.Footprint(1000, 1024**3, 10, 0)
        unit = cp.Footprint(100, 512 * 1024 * 1024, 1, 0)
        self.assertEqual(cp.max_additional(available, unit), (2, "memory"))
        self.assertEqual(cp.max_additional(cp.Footprint(0, 0, 0), unit), (0, "cpu"))
        self.assertEqual(cp.max_additional(available, cp.Footprint()), (0, None))

    def test_check_fit(self) -> None:
        usable = cp.Footprint(1600, 4 * 1024**3, 88, 20 * 1024**3)
        self.assertEqual(
            cp.check_fit(cp.Footprint(1600, 4 * 1024**3, 88, 20 * 1024**3), usable),
            (True, []),
        )
        fits, exceeded = cp.check_fit(cp.Footprint(1700, 4 * 1024**3, 89, 21 * 1024**3), usable)
        self.assertFalse(fits)
        self.assertEqual(len(exceeded), 3)
        self.assertTrue(exceeded[0].startswith("cpu "))
        self.assertTrue(exceeded[1].startswith("pods "))
        self.assertTrue(exceeded[2].startswith("storage "))

    def test_live_report_with_fake_cluster(self) -> None:
        api = FakeApi()
        server = api.start()
        try:
            url = f"http://127.0.0.1:{server.server_address[1]}"
            result = self.run_script(
                [
                    "--kubectl",
                    self.kubectl,
                    "--base-url",
                    url,
                    "--token",
                    TOKEN,
                    "--target-rps",
                    "700",
                    "--json",
                ]
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
        finally:
            server.shutdown()
            server.server_close()

        self.assertEqual(report["mode"], "live")
        self.assertEqual(report["allocatable"]["cpu_millis"], 10000)
        self.assertEqual(report["current"]["cpu_millis"], 250)
        self.assertEqual(report["current"]["memory_bytes"], 512 * 1024 * 1024)
        self.assertEqual(report["current"]["pods"], 2)
        self.assertEqual(report["pvc"]["bytes"], 7 * 1024**3)
        self.assertEqual(report["pvc"]["claims"], 2)
        self.assertEqual(report["pvc"]["bound"], 1)
        self.assertEqual(
            report["api"]["counts"],
            {
                "applications": 1,
                "environments": 2,
                "previews": 1,
                "databases": 1,
                "caches": 0,
                "queues": 1,
            },
        )
        self.assertEqual(report["postgres"]["max"], 100)
        self.assertEqual(report["postgres"]["max_control_plane_replicas"], 8)
        self.assertFalse(report["postgres"]["over_threshold"])
        self.assertEqual(
            report["additional"]["environments"], {"fit": 46, "limited_by": "memory"}
        )
        self.assertEqual(
            report["additional"]["previews"], {"fit": 46, "limited_by": "memory"}
        )
        self.assertEqual(report["api_reference"]["tokens_required"], 70)
        self.assertFalse(report["api_reference"]["exceeds_measured_baseline"])

    def test_live_preview_database_and_no_token(self) -> None:
        api = FakeApi()
        server = api.start()
        try:
            url = f"http://127.0.0.1:{server.server_address[1]}"
            result = self.run_script(
                [
                    "--kubectl",
                    self.kubectl,
                    "--base-url",
                    url,
                    "--preview-database",
                    "--json",
                ]
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
        finally:
            server.shutdown()
            server.server_close()

        self.assertEqual(report["api"]["status"], "skipped")
        self.assertTrue(report["assumptions"]["preview_includes_database"])
        self.assertEqual(
            report["additional"]["previews"], {"fit": 15, "limited_by": "memory"}
        )

    def test_plan_only_success_and_failure(self) -> None:
        common = [
            "--plan-only",
            "--node-cpu",
            "2",
            "--node-memory",
            "4Gi",
            "--node-pods",
            "110",
            "--json",
        ]
        ok = self.run_script(
            common
            + [
                "--apps",
                "2",
                "--environments",
                "4",
                "--previews",
                "2",
                "--preview-database",
            ]
        )
        self.assertEqual(ok.returncode, 0, ok.stderr)
        report = json.loads(ok.stdout)
        self.assertEqual(report["mode"], "plan")
        self.assertTrue(report["target"]["fits"])
        self.assertEqual(report["target"]["required"]["cpu_millis"], 1600)
        self.assertEqual(report["target"]["required"]["pods"], 19)
        self.assertEqual(report["target"]["required"]["storage_bytes"], 15 * 1024**3)

        too_big = self.run_script(
            common + ["--apps", "2", "--environments", "5", "--previews", "2", "--preview-database"]
        )
        self.assertEqual(too_big.returncode, 1, too_big.stderr)
        failed = json.loads(too_big.stdout)
        self.assertFalse(failed["target"]["fits"])
        self.assertTrue(any(item.startswith("cpu ") for item in failed["target"]["exceeded"]))

    def test_plan_only_storage_ceiling_and_text_output(self) -> None:
        result = self.run_script(
            [
                "--plan-only",
                "--node-cpu",
                "2",
                "--node-memory",
                "4Gi",
                "--node-pods",
                "110",
                "--storage-capacity",
                "13Gi",
                "--apps",
                "1",
                "--previews",
                "1",
                "--preview-database",
            ]
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Stratus capacity plan", result.stdout)
        self.assertIn("target: apps=1 environments=0 previews=1", result.stdout)
        self.assertIn("-> fits", result.stdout)

        too_much_storage = self.run_script(
            [
                "--plan-only",
                "--storage-capacity",
                "12Gi",
                "--previews",
                "1",
                "--preview-database",
            ]
        )
        self.assertEqual(too_much_storage.returncode, 1, too_much_storage.stderr)
        self.assertIn("exceeded: storage ", too_much_storage.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
