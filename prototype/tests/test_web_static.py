from __future__ import annotations

import http.client
import json
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

import prototype.server as server_module
from prototype.server import PrototypeHTTPServer, create_server
from prototype.tests.helpers import (
    FakeNvmlReader,
    FakeSystemReader,
    make_mock_bus,
)


class TestWebStatic(unittest.TestCase):
    """阶段 B 静态托管 6 项验收用例（phase-b-plan 第 6 节）。"""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.audit_path = Path(self._tmp.name) / "logs" / "audit.jsonl"
        self.bus, _clock = make_mock_bus()
        self.server: PrototypeHTTPServer = create_server(
            "127.0.0.1",
            0,
            mock=True,
            audit_path=self.audit_path,
            conflict_detector=lambda: [],
            nvml=FakeNvmlReader(),
            sys_reader=FakeSystemReader(),
            bus=self.bus,
        )
        self.port = int(self.server.server_address[1])
        self.thread = threading.Thread(
            target=self.server.serve_forever,
            kwargs={"poll_interval": 0.01},
            daemon=True,
        )
        self.thread.start()

    def tearDown(self) -> None:
        self.server.shutdown()
        self.server.server_close()
        self.server.app.close()
        self.thread.join(timeout=3)

    def _request(
        self, method: str, path: str
    ) -> tuple[int, dict[str, str], bytes]:
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            conn.request(method, path, headers={"Connection": "close"})
            response = conn.getresponse()
            body = response.read()
            headers = {key.lower(): value for key, value in response.getheaders()}
            return response.status, headers, body
        finally:
            conn.close()

    # 1
    def test_index_route_serves_html(self) -> None:
        status, headers, body = self._request("GET", "/")
        self.assertEqual(status, 200)
        self.assertIn("text/html", headers.get("content-type", ""))
        self.assertEqual(headers.get("cache-control"), "no-store")
        self.assertEqual(headers.get("content-length"), str(len(body)))
        self.assertIn("access-control-allow-origin", headers)
        text = body.decode("utf-8")
        self.assertIn("<html", text.lower())
        self.assertIn("app.js", text)
        self.assertIn("styles.css", text)

        status2, headers2, _ = self._request("GET", "/web/index.html")
        self.assertEqual(status2, 200)
        self.assertIn("text/html", headers2.get("content-type", ""))

        fav_status, fav_headers, fav_body = self._request("GET", "/favicon.ico")
        self.assertEqual(fav_status, 200)
        self.assertIn("image/svg+xml", fav_headers.get("content-type", ""))
        self.assertIn(b"<svg", fav_body)

    # 2
    def test_web_assets_mime_and_content(self) -> None:
        expected = {
            "/web/styles.css": ("text/css", "color-scheme", "rgba(0, 0, 0, 0.65)"),
            "/web/api.js": ("application/javascript", "export", "ApiError"),
            "/web/fan_curve.js": (
                "application/javascript",
                "validateFanCurveClient",
                "renderFanCurveEditor",
            ),
            "/web/app.js": ("application/javascript", "const store", "getTelemetry"),
        }
        for path, (mime, marker_a, marker_b) in expected.items():
            with self.subTest(path=path):
                status, headers, body = self._request("GET", path)
                self.assertEqual(status, 200)
                self.assertTrue(
                    headers.get("content-type", "").startswith(mime),
                    headers.get("content-type"),
                )
                self.assertEqual(headers.get("cache-control"), "no-store")
                text = body.decode("utf-8")
                self.assertIn(marker_a, text)
                self.assertIn(marker_b, text)

        status, headers, _ = self._request("GET", "/web/app.js?v=1")
        self.assertEqual(status, 200)
        self.assertTrue(headers.get("content-type", "").startswith("application/javascript"))

    # 3
    def test_path_traversal_blocked(self) -> None:
        attacks = [
            "/web/../server.py",
            "/web/%2e%2e/server.py",
            "/web/..%2fserver.py",
            "/web/..%5cserver.py",
            "/web/..\\server.py",
            "/web/%252e%252e/server.py",
            "/web//server.py",
            "/web/C:%5cWindows%5cwin.ini",
        ]
        for path in attacks:
            with self.subTest(path=path):
                status, _headers, body = self._request("GET", path)
                self.assertIn(status, (403, 404))
                self.assertNotIn(b"PrototypeHTTPServer", body)
                self.assertNotIn(b"def do_GET", body)
                payload = json.loads(body.decode("utf-8"))
                self.assertFalse(payload.get("ok"))
                self.assertEqual(payload["error"]["code"], "NOT_FOUND")

    # 4
    def test_missing_or_disallowed_extension_rejected(self) -> None:
        status, _headers, body = self._request("GET", "/web/not-exists.js")
        self.assertEqual(status, 404)
        payload = json.loads(body.decode("utf-8"))
        self.assertEqual(payload["error"]["code"], "NOT_FOUND")

        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir).resolve()
            (root / "secret.txt").write_text("TOP-SECRET", encoding="utf-8")
            (root / "server.py").write_text("SECRET-SOURCE", encoding="utf-8")
            (root / "allowed.js").write_text("export const ok = true;\n", encoding="utf-8")
            (root / "allowed.svg").write_text("<svg xmlns='http://www.w3.org/2000/svg'/>", encoding="utf-8")
            with mock.patch.object(server_module, "WEB_ROOT", root):
                for path in ("/web/secret.txt", "/web/server.py", "/web/", "/web/missing.css"):
                    with self.subTest(path=path):
                        disallowed_status, _headers, disallowed_body = self._request("GET", path)
                        self.assertEqual(disallowed_status, 404)
                        self.assertNotIn(b"TOP-SECRET", disallowed_body)
                        self.assertNotIn(b"SECRET-SOURCE", disallowed_body)
                js_status, js_headers, js_body = self._request("GET", "/web/allowed.js")
                self.assertEqual(js_status, 200)
                self.assertTrue(js_headers.get("content-type", "").startswith("application/javascript"))
                self.assertIn(b"export const ok", js_body)
                svg_status, svg_headers, _svg_body = self._request("GET", "/web/allowed.svg")
                self.assertEqual(svg_status, 200)
                self.assertEqual(svg_headers.get("content-type"), "image/svg+xml")

    # 5
    def test_post_on_static_returns_405(self) -> None:
        for path in ("/", "/web/app.js"):
            with self.subTest(path=path):
                status, headers, body = self._request("POST", path)
                self.assertEqual(status, 405)
                payload = json.loads(body.decode("utf-8"))
                self.assertFalse(payload["ok"])
                self.assertEqual(payload["error"]["code"], "METHOD_NOT_ALLOWED")
                allow = headers.get("allow", "")
                self.assertIn("GET", allow)
                self.assertIn("OPTIONS", allow)

    # 6
    def test_api_routes_unchanged(self) -> None:
        status, headers, body = self._request("GET", "/api/health")
        self.assertEqual(status, 200)
        self.assertTrue(headers.get("content-type", "").startswith("application/json"))
        self.assertEqual(headers.get("cache-control"), "no-store")
        payload = json.loads(body.decode("utf-8"))
        self.assertTrue(payload["ok"])
        self.assertIn("write_capable", payload["data"])
        self.assertIn("read_only", payload["data"])
        self.assertEqual(payload["data"]["project_id"], 0x19)

        missing_status, _headers, missing_body = self._request("GET", "/api/nope")
        self.assertEqual(missing_status, 404)
        missing_payload = json.loads(missing_body.decode("utf-8"))
        self.assertEqual(missing_payload["error"]["code"], "NOT_FOUND")


if __name__ == "__main__":
    unittest.main()
