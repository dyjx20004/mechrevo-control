from __future__ import annotations

import copy
import http.client
import json
import tempfile
import threading
import unittest
from pathlib import Path
from typing import Any

from prototype.hw import ec_bus
from prototype.hw.ec_bus import AcpiEcBus
from prototype.hw.registers import clone_default_fan_table
from prototype.server import (
    PrototypeHTTPServer,
    _build_parser,
    create_server,
)
from prototype.tests.helpers import (
    FakeClock,
    FakeKernel32,
    FakeNvmlReader,
    FakeSystemReader,
    make_mock_bus,
)


class TestHttpApi(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.audit_path = Path(self._tmp.name) / "logs" / "audit.jsonl"
        self.bus, self.clock = make_mock_bus()
        self.sys = FakeSystemReader()
        self.nvml = FakeNvmlReader()
        self.server: PrototypeHTTPServer | None = None
        self._start_primary(allow_write=False)

    def _start_primary(self, *, allow_write: bool) -> None:
        self._stop_server()
        self.server = create_server(
            "127.0.0.1",
            0,
            mock=True,
            allow_write=allow_write,
            audit_path=self.audit_path,
            conflict_detector=lambda: [],
            nvml=self.nvml,
            sys_reader=self.sys,
            bus=self.bus,
        )
        self.port = int(self.server.server_address[1])
        thread = threading.Thread(
            target=self.server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True
        )
        thread.start()
        self._thread = thread

    def _stop_server(self) -> None:
        server = getattr(self, "server", None)
        if server is not None:
            server.shutdown()
            server.server_close()
            server.app.close()
            server = None

    def tearDown(self) -> None:
        self._stop_server()
        thread = getattr(self, "_thread", None)
        if thread is not None:
            thread.join(timeout=3)

    def _request(
        self,
        method: str,
        path: str,
        body: Any = None,
        *,
        raw_body: bytes | None = None,
        port: int | None = None,
    ) -> tuple[int, dict[str, str], Any, bytes]:
        headers: dict[str, str] = {"Connection": "close"}
        data: bytes | None
        if raw_body is not None:
            data = raw_body
            headers["Content-Type"] = "application/json"
        elif body is not None:
            data = json.dumps(body).encode("utf-8")
            headers["Content-Type"] = "application/json"
        else:
            data = None
        conn = http.client.HTTPConnection(
            "127.0.0.1", port or self.port, timeout=10
        )
        try:
            conn.request(method, path, body=data, headers=headers)
            resp = conn.getresponse()
            raw = resp.read()
            header_map = {k.lower(): v for k, v in resp.getheaders()}
            parsed = None
            if raw:
                try:
                    parsed = json.loads(raw.decode("utf-8"))
                except (UnicodeDecodeError, json.JSONDecodeError):
                    parsed = None
            return resp.status, header_map, parsed, raw
        finally:
            conn.close()

    def _post(self, path: str, payload: Any, port: int | None = None):
        return self._request("POST", path, payload, port=port)

    @staticmethod
    def _gaming_payload() -> dict[str, Any]:
        table = clone_default_fan_table("gaming")
        return {
            "cpu_points": table["cpu"],
            "gpu_points": table["gpu"],
            "enable": True,
        }

    # ------------------------------------------------------------------
    def test_health_default_readonly_and_cors_envelope(self) -> None:
        status, headers, body, _ = self._request("GET", "/api/health")
        self.assertEqual(status, 200)
        self.assertEqual(headers["access-control-allow-origin"], "*")
        self.assertIn("application/json", headers["content-type"])
        self.assertEqual(
            headers["access-control-allow-methods"], "GET, POST, OPTIONS"
        )
        self.assertEqual(set(body.keys()), {"ok", "data", "error"})
        self.assertTrue(body["ok"])
        self.assertIsNone(body["error"])
        data = body["data"]
        self.assertEqual(data["mode"], "mock")
        self.assertTrue(data["read_only"])
        self.assertTrue(data["write_capable"])
        self.assertEqual(data["project_id"], 25)
        self.assertTrue(data["driver_ok"])
        self.assertTrue(data["nvml_ok"])
        self.assertEqual(data["conflicts"], [])
        self.assertEqual(data["status"], "ok")

    def test_health_write_capable_and_hard_readonly_unlock_denied(self) -> None:
        ec_bus._reset_bus_timing_for_tests()
        clk = FakeClock()
        fake = FakeKernel32(mirror={0x0740: 0x19})
        read_only_bus = AcpiEcBus(
            allow_write=False,
            kernel32=fake,
            clock=clk.time,
            sleeper=clk.sleep,
        )
        fake_nvml = FakeNvmlReader()
        server = create_server(
            "127.0.0.1",
            0,
            mock=False,
            allow_write=False,
            bus=read_only_bus,
            audit_path=self.audit_path,
            conflict_detector=lambda: [],
            nvml=fake_nvml,
            sys_reader=self.sys,
        )
        thread = threading.Thread(
            target=server.serve_forever,
            kwargs={"poll_interval": 0.01},
            daemon=True,
        )
        thread.start()
        port = int(server.server_address[1])
        try:
            status, _, health, _ = self._request("GET", "/api/health", port=port)
            self.assertEqual(status, 200)
            data = health["data"]
            self.assertEqual(data["mode"], "live")
            self.assertTrue(data["read_only"])
            self.assertFalse(data["write_capable"])
            self.assertEqual(data["project_id"], 25)
            self.assertTrue(data["driver_ok"])

            status, _, body, _ = self._post(
                "/api/safety/write-lock",
                {"read_only": False, "confirm": "UNLOCK_EC_WRITE"},
                port=port,
            )
            self.assertEqual(status, 403)
            self.assertFalse(body["ok"])
            self.assertEqual(body["error"]["code"], "BUS_READ_ONLY")
            self.assertIn("--allow-write", body["error"]["message"])

            status, _, health2, _ = self._request(
                "GET", "/api/health", port=port
            )
            self.assertEqual(status, 200)
            self.assertTrue(health2["data"]["read_only"])
            self.assertFalse(health2["data"]["write_capable"])

            status, _, audit, _ = self._request(
                "GET", "/api/audit?limit=10", port=port
            )
            self.assertEqual(status, 200)
            entry = audit["data"][-1]
            self.assertEqual(entry["action"], "write_lock")
            self.assertEqual(entry["status"], "denied")
            self.assertEqual(entry["code"], "BUS_READ_ONLY")
            self.assertEqual(entry["before"], 1)
            self.assertEqual(entry["after"], 1)
            # 全程仅出现读 ProjectID 的 ioctl，绝无写 ioctl。
            self.assertTrue(fake.ioctl_calls)
            self.assertTrue(
                all(code == 0x9C40A488 for code, _ in fake.ioctl_calls)
            )
        finally:
            server.shutdown()
            server.server_close()
            server.app.close()
            thread.join(timeout=3)

    def test_get_telemetry_state_audit(self) -> None:
        status, _, body, _ = self._request("GET", "/api/telemetry")
        self.assertEqual(status, 200)
        self.assertTrue(body["ok"])
        tele = body["data"]
        self.assertEqual(tele["cpu_fan_rpm"], 2298)
        self.assertEqual(tele["gpu_fan_rpm"], 2369)
        self.assertEqual(tele["cpu_temp"], 59)
        self.assertFalse(tele["cpu_temp_verified"])
        self.assertEqual(tele["gpu_temp"], 52)
        self.assertTrue(tele["gpu_temp_verified"])
        self.assertIn("RTX 4060", tele["gpu_name"])
        self.assertEqual(tele["battery_percent"], 80)
        self.assertEqual(tele["memory_total_mb"], 16384.0)

        status, _, body, _ = self._request("GET", "/api/state")
        self.assertEqual(status, 200)
        state = body["data"]
        self.assertEqual(state["mode"], "gaming")
        self.assertTrue(state["read_only"])
        self.assertEqual(state["keyboard"]["protocol_status"], "UNVERIFIED")
        self.assertEqual(
            set(state["default_fan_tables"].keys()), {"office", "gaming", "turbo"}
        )
        self.assertEqual(len(state["fan_table"]["cpu"]), 16)
        self.assertEqual(len(state["fan_table"]["gpu"]), 16)
        self.assertEqual(
            state["default_fan_tables"]["turbo"]["name"], "DefaultFanTable_Turbo"
        )

        status, _, body, _ = self._request("GET", "/api/audit?limit=50")
        self.assertEqual(status, 200)
        self.assertTrue(body["ok"])
        self.assertEqual(body["data"], [])

    def test_options_preflight_cors(self) -> None:
        status, headers, body, raw = self._request(
            "OPTIONS", "/api/control/mode"
        )
        self.assertEqual(status, 204)
        self.assertEqual(raw, b"")
        self.assertIsNone(body)
        self.assertEqual(headers["access-control-allow-origin"], "*")
        self.assertIn("POST", headers["access-control-allow-methods"])
        self.assertIn("Content-Type", headers["access-control-allow-headers"])

    def test_default_readonly_blocks_all_write_endpoints(self) -> None:
        gaming = self._gaming_payload()
        attempts = [
            ("/api/control/mode", {"mode": "gaming"}),
            ("/api/control/fan-boost", {"enabled": True}),
            ("/api/control/fan-curve", gaming),
            ("/api/control/fan-curve", {"action": "reset_default", "mode": "gaming"}),
            ("/api/control/battery-mode", {"mode": "middle"}),
            (
                "/api/control/keyboard",
                {"enabled": True, "brightness": 2, "rgb": [255, 0, 0]},
            ),
        ]
        for path, payload in attempts:
            with self.subTest(path=path, payload=str(payload)[:40]):
                status, headers, body, _ = self._post(path, payload)
                self.assertEqual(status, 403)
                self.assertEqual(headers["access-control-allow-origin"], "*")
                self.assertFalse(body["ok"])
                self.assertIsNone(body["data"])
                self.assertEqual(body["error"]["code"], "READ_ONLY_LOCKED")
        self.assertEqual(self.bus.write_log, [])
        status, _, body, _ = self._request("GET", "/api/audit?limit=20")
        self.assertEqual(status, 200)
        entries = body["data"]
        self.assertEqual(len(entries), len(attempts))
        self.assertTrue(all(e["status"] == "denied" for e in entries))
        self.assertTrue(all(e["code"] == "READ_ONLY_LOCKED" for e in entries))

    def test_unlock_requires_exact_confirmation(self) -> None:
        status, _, body, _ = self._post(
            "/api/safety/write-lock", {"read_only": False}
        )
        self.assertEqual(status, 400)
        self.assertEqual(body["error"]["code"], "CONFIRMATION_REQUIRED")
        status, _, body, _ = self._post(
            "/api/safety/write-lock",
            {"read_only": False, "confirm": "WRONG"},
        )
        self.assertEqual(status, 400)
        self.assertEqual(body["error"]["code"], "CONFIRMATION_REQUIRED")
        _, _, health, _ = self._request("GET", "/api/health")
        self.assertTrue(health["data"]["read_only"])

        status, _, body, _ = self._post(
            "/api/safety/write-lock",
            {"read_only": False, "confirm": "UNLOCK_EC_WRITE"},
        )
        self.assertEqual(status, 200)
        self.assertFalse(body["data"]["read_only"])
        _, _, health, _ = self._request("GET", "/api/health")
        self.assertFalse(health["data"]["read_only"])

        status, _, body, _ = self._post(
            "/api/safety/write-lock", {"read_only": True}
        )
        self.assertEqual(status, 200)
        self.assertTrue(body["data"]["read_only"])
        _, _, audit, _ = self._request("GET", "/api/audit?limit=20")
        self.assertEqual(
            [e["status"] for e in audit["data"]], ["denied", "denied", "ok", "ok"]
        )

    def test_controls_work_in_mock_after_unlock(self) -> None:
        status, _, _, _ = self._post(
            "/api/safety/write-lock",
            {"read_only": False, "confirm": "UNLOCK_EC_WRITE"},
        )
        self.assertEqual(status, 200)

        status, _, body, _ = self._post(
            "/api/control/mode",
            {"mode": "custom", "pl1": 45, "pl2": 60, "pl4": 90},
        )
        self.assertEqual(status, 200)
        self.assertEqual(body["data"]["mode"], "custom")
        self.assertTrue(body["data"]["power_limits_written"])

        status, _, body, _ = self._post(
            "/api/control/fan-boost", {"enabled": True}
        )
        self.assertEqual(status, 200)
        self.assertTrue(body["data"]["enabled"])
        self.assertEqual(body["data"]["mode"], "custom")

        status, _, body, _ = self._post(
            "/api/control/battery-mode", {"mode": "middle"}
        )
        self.assertEqual(status, 200)
        self.assertEqual(body["data"]["mode"], "middle")
        status, _, body, _ = self._post(
            "/api/control/battery-mode", {"mode": "low"}
        )
        self.assertEqual(status, 200)

        status, _, body, _ = self._post(
            "/api/control/fan-curve", self._gaming_payload()
        )
        self.assertEqual(status, 200)
        self.assertTrue(body["data"]["enabled"])
        self.assertEqual(body["data"]["fan_table"]["cpu"][9]["duty"], 95)
        self.assertEqual(body["data"]["fan_table"]["gpu"][9]["duty"], 95)

        status, _, body, _ = self._post(
            "/api/control/fan-curve",
            {"action": "reset_default", "mode": "office"},
        )
        self.assertEqual(status, 200)
        self.assertTrue(body["data"]["reset"])
        office = clone_default_fan_table("office")
        self.assertEqual(body["data"]["fan_table"]["cpu"], office["cpu"])
        self.assertEqual(body["data"]["fan_table"]["gpu"], office["gpu"])

        status, _, body, _ = self._request("GET", "/api/state")
        self.assertEqual(status, 200)
        state = body["data"]
        self.assertEqual(state["mode"], "custom")
        self.assertTrue(state["fan_boost"])
        self.assertEqual(state["power_limits"]["pl1"], 45)
        self.assertEqual(state["power_limits"]["pl2"], 60)
        self.assertEqual(state["power_limits"]["pl4"], 90)
        self.assertEqual(state["battery_mode"], "low")
        self.assertFalse(state["read_only"])

        before_writes = len(self.bus.write_log)
        status, _, body, _ = self._post(
            "/api/control/keyboard",
            {"enabled": True, "brightness": 3, "rgb": [255, 0, 0]},
        )
        self.assertEqual(status, 403)
        self.assertEqual(body["error"]["code"], "UNVERIFIED_PROTOCOL")
        self.assertEqual(len(self.bus.write_log), before_writes)

        status, _, audit, _ = self._request("GET", "/api/audit?limit=500")
        self.assertEqual(status, 200)
        entries = audit["data"]
        self.assertTrue(any(e["status"] == "ok" and e["action"] == "set_performance_mode" for e in entries))
        self.assertTrue(
            any(
                e["status"] == "denied" and e["code"] == "UNVERIFIED_PROTOCOL"
                for e in entries
            )
        )

    def test_validation_and_http_error_contracts(self) -> None:
        self._start_primary(allow_write=True)
        bad_curve = copy.deepcopy(self._gaming_payload())
        bad_curve["cpu_points"] = bad_curve["cpu_points"][:15]
        unsafe = copy.deepcopy(self._gaming_payload())
        for i in range(9, 16):
            unsafe["cpu_points"][i]["duty"] = 60
            unsafe["gpu_points"][i]["duty"] = 60
        cases = [
            ("/api/control/mode", {"mode": "ultra"}, 400, "INVALID_MODE"),
            ("/api/control/mode", {"mode": "custom"}, 400, "INVALID_POWER_LIMITS"),
            (
                "/api/control/mode",
                {"mode": "custom", "pl1": 91, "pl2": 91, "pl4": 100},
                400,
                "INVALID_POWER_LIMITS",
            ),
            ("/api/control/mode", {}, 400, "INVALID_ARGUMENT"),
            ("/api/control/fan-boost", {"enabled": "yes"}, 400, "INVALID_ARGUMENT"),
            ("/api/control/fan-curve", bad_curve, 400, "INVALID_FAN_CURVE"),
            ("/api/control/fan-curve", unsafe, 400, "INVALID_FAN_CURVE"),
            ("/api/control/fan-curve", {}, 400, "INVALID_ARGUMENT"),
            ("/api/control/battery-mode", {"mode": "turbo"}, 400, "INVALID_ARGUMENT"),
            (
                "/api/control/keyboard",
                {"enabled": True, "brightness": 5, "rgb": [255, 0, 0]},
                400,
                "INVALID_ARGUMENT",
            ),
        ]
        for path, payload, expected_status, expected_code in cases:
            with self.subTest(path=path, payload=str(payload)[:50]):
                status, _, body, _ = self._post(path, payload)
                self.assertEqual(status, expected_status)
                self.assertFalse(body["ok"])
                self.assertEqual(body["error"]["code"], expected_code)
        self.assertEqual(self.bus.write_log, [])

        status, _, body, _ = self._request(
            "POST", "/api/control/mode", raw_body=b"{bad json"
        )
        self.assertEqual(status, 400)
        self.assertEqual(body["error"]["code"], "INVALID_JSON")
        status, _, body, _ = self._request(
            "POST", "/api/control/mode", raw_body=b"[]"
        )
        self.assertEqual(status, 400)
        self.assertEqual(body["error"]["code"], "INVALID_ARGUMENT")

        status, _, body, _ = self._request("GET", "/api/nope")
        self.assertEqual(status, 404)
        self.assertEqual(body["error"]["code"], "NOT_FOUND")
        status, _, body, _ = self._post("/api/nope", {})
        self.assertEqual(status, 404)
        self.assertEqual(body["error"]["code"], "NOT_FOUND")
        status, headers, body, _ = self._request("GET", "/api/control/mode")
        self.assertEqual(status, 405)
        self.assertEqual(body["error"]["code"], "METHOD_NOT_ALLOWED")
        self.assertIn("POST", headers["allow"])
        status, headers, body, _ = self._post("/api/health", {})
        self.assertEqual(status, 405)
        self.assertIn("GET", headers["allow"])
        status, _, body, _ = self._request("PUT", "/api/health", body={})
        self.assertEqual(status, 405)
        self.assertEqual(body["error"]["code"], "METHOD_NOT_ALLOWED")

        for bad_limit in ("0", "-1", "abc", "501"):
            status, _, body, _ = self._request(
                "GET", f"/api/audit?limit={bad_limit}"
            )
            self.assertEqual(status, 400)
            self.assertEqual(body["error"]["code"], "INVALID_ARGUMENT")

    def test_conflict_maps_to_409_and_no_write(self) -> None:
        # 独立 Mock 服务：启动即解锁但模拟原厂冲突进程。
        bus, _ = make_mock_bus()
        server = create_server(
            "127.0.0.1",
            0,
            mock=True,
            allow_write=True,
            audit_path=self.audit_path,
            conflict_detector=lambda: ["GCUService.exe", "GCUBridge.exe"],
            nvml=self.nvml,
            sys_reader=self.sys,
            bus=bus,
        )
        thread = threading.Thread(
            target=server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True
        )
        thread.start()
        port = int(server.server_address[1])
        try:
            status, _, health, _ = self._request("GET", "/api/health", port=port)
            self.assertEqual(status, 200)
            self.assertEqual(
                health["data"]["conflicts"], ["GCUService.exe", "GCUBridge.exe"]
            )
            status, _, body, _ = self._post(
                "/api/control/mode", {"mode": "turbo"}, port=port
            )
            self.assertEqual(status, 409)
            self.assertEqual(body["error"]["code"], "OEM_CONFLICT")
            self.assertEqual(bus.write_log, [])
        finally:
            server.shutdown()
            server.server_close()
            server.app.close()
            thread.join(timeout=3)

    def test_cli_defaults_are_loopback_18765_readonly(self) -> None:
        args = _build_parser().parse_args([])
        self.assertEqual(args.host, "127.0.0.1")
        self.assertEqual(args.port, 18765)
        self.assertFalse(args.mock)
        self.assertFalse(args.allow_write)
        self._start_primary(allow_write=False)
        self.assertFalse(self.server.app.guard.read_only is False)


if __name__ == "__main__":
    unittest.main()
