"""阶段 A 本地 HTTP 服务：默认 127.0.0.1:18765，默认只读，JSON + CORS。"""

from __future__ import annotations

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sys
import threading
from typing import Any
from urllib.parse import parse_qs, unquote, urlsplit

# 允许 ``python prototype/server.py`` 直接运行以及 ``python -m prototype.server``。
if __package__ in (None, ""):
    _ROOT = Path(__file__).resolve().parents[1]
    if str(_ROOT) not in sys.path:
        sys.path.insert(0, str(_ROOT))

from prototype.hw.controller import HardwareController
from prototype.hw.ec_bus import (
    AcpiEcBus,
    EcBusError,
    MockEcBus,
)
from prototype.hw.guard import GuardError, SafetyGuard
from prototype.hw.nvml_reader import NvmlReader
from prototype.hw.registers import ADDR_PROJECT_ID
from prototype.hw.sys_reader import SystemReader
from prototype.hw.telemetry import TelemetryService

MAX_BODY_BYTES = 1024 * 1024

WEB_ROOT = (Path(__file__).resolve().parent / "web").resolve()
STATIC_MIME_TYPES = {
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".svg": "image/svg+xml",
}

GET_ROUTES = frozenset(
    {"/api/health", "/api/telemetry", "/api/state", "/api/audit"}
)
POST_ROUTES = frozenset(
    {
        "/api/safety/write-lock",
        "/api/control/mode",
        "/api/control/fan-boost",
        "/api/control/fan-curve",
        "/api/control/battery-mode",
        "/api/control/keyboard",
    }
)

CORS_HEADERS = {
    "Access-Control-Allow-Origin": "*",
    "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
    "Access-Control-Allow-Headers": "Content-Type",
    "Access-Control-Max-Age": "600",
}


class AppContext:
    def __init__(
        self,
        *,
        bus,
        guard: SafetyGuard,
        controller: HardwareController,
        telemetry: TelemetryService,
        nvml,
        sys_reader: SystemReader,
        conflict_detector,
    ) -> None:
        self.bus = bus
        self.guard = guard
        self.controller = controller
        self.telemetry = telemetry
        self.nvml = nvml
        self.sys_reader = sys_reader
        self.conflict_detector = conflict_detector

    def _safe_conflicts(self) -> list[str]:
        try:
            result = self.conflict_detector()
            return [str(name) for name in result] if result is not None else []
        except Exception:
            return []

    def _nvml_ok(self) -> bool:
        try:
            return bool(getattr(self.nvml, "available", False))
        except Exception:
            return False

    def get_health(self) -> dict[str, Any]:
        driver_ok = bool(getattr(self.bus, "driver_ok", False))
        project_id: int | None = None
        error: str | None = None
        if driver_ok:
            try:
                project_id = self.bus.read_byte(ADDR_PROJECT_ID)
            except Exception as exc:
                driver_ok = False
                error = str(exc)
        else:
            error = getattr(self.bus, "open_error", None)
        data: dict[str, Any] = {
            "status": "ok" if driver_ok else "degraded",
            "mode": self.bus.mode_name,
            "read_only": self.guard.read_only,
            "write_capable": bool(getattr(self.bus, "write_capable", False)),
            "project_id": project_id,
            "driver_ok": driver_ok,
            "nvml_ok": self._nvml_ok(),
            "conflicts": self._safe_conflicts(),
        }
        if error:
            data["error"] = error
        return data

    def get_state(self) -> dict[str, Any]:
        data = self.telemetry.get_state()
        data["read_only"] = self.guard.read_only
        data["conflicts"] = self._safe_conflicts()
        return data

    def handle_control(self, path: str, payload: dict[str, Any]) -> dict[str, Any]:
        if path == "/api/safety/write-lock":
            if "read_only" not in payload:
                raise GuardError("INVALID_ARGUMENT", "缺少 read_only 字段", 400)
            value = self.guard.set_read_only(
                payload.get("read_only"), payload.get("confirm")
            )
            return {"read_only": value}
        if path == "/api/control/mode":
            if "mode" not in payload:
                raise GuardError("INVALID_ARGUMENT", "缺少 mode 字段", 400)
            return self.controller.set_performance_mode(
                payload.get("mode"),
                pl1=payload.get("pl1"),
                pl2=payload.get("pl2"),
                pl4=payload.get("pl4"),
            )
        if path == "/api/control/fan-boost":
            if "enabled" not in payload:
                raise GuardError("INVALID_ARGUMENT", "缺少 enabled 字段", 400)
            return self.controller.set_fan_boost(payload.get("enabled"))
        if path == "/api/control/fan-curve":
            if payload.get("action") == "reset_default":
                if "mode" not in payload:
                    raise GuardError("INVALID_ARGUMENT", "缺少 mode 字段", 400)
                return self.controller.reset_fan_curve_default(payload.get("mode"))
            cpu_points = payload.get("cpu_points", payload.get("cpu"))
            gpu_points = payload.get("gpu_points", payload.get("gpu"))
            if cpu_points is None or gpu_points is None:
                raise GuardError(
                    "INVALID_ARGUMENT",
                    "缺少 cpu_points / gpu_points，或使用 action=reset_default",
                    400,
                )
            return self.controller.set_fan_curve(
                cpu_points, gpu_points, enable=payload.get("enable", True)
            )
        if path == "/api/control/battery-mode":
            if "mode" not in payload:
                raise GuardError("INVALID_ARGUMENT", "缺少 mode 字段", 400)
            return self.controller.set_battery_mode(payload.get("mode"))
        if path == "/api/control/keyboard":
            for key in ("enabled", "brightness", "rgb"):
                if key not in payload:
                    raise GuardError(
                        "INVALID_ARGUMENT", f"缺少 {key} 字段", 400
                    )
            return self.controller.set_keyboard_backlight(
                payload.get("enabled"),
                payload.get("brightness"),
                payload.get("rgb"),
            )
        raise GuardError("NOT_FOUND", "接口不存在", 404)

    def close(self) -> None:
        try:
            self.bus.close()
        except Exception:
            pass
        try:
            self.nvml.close()
        except Exception:
            pass


def build_app(
    *,
    mock: bool = False,
    allow_write: bool = False,
    audit_path: str | Path | None = None,
    conflict_detector=None,
    nvml=None,
    sys_reader=None,
    bus=None,
    guard: SafetyGuard | None = None,
    controller: HardwareController | None = None,
    telemetry: TelemetryService | None = None,
    poll_interval: float | None = None,
) -> AppContext:
    if bus is None:
        bus = MockEcBus() if mock else AcpiEcBus(allow_write=allow_write)
    if sys_reader is None:
        sys_reader = SystemReader()
    if conflict_detector is None:
        conflict_detector = (lambda: []) if mock else sys_reader.detect_conflicts
    if nvml is None:
        nvml = NvmlReader()
    if guard is None:
        guard = SafetyGuard(
            bus,
            read_only=not allow_write,
            conflict_detector=conflict_detector,
            audit_path=audit_path,
        )
    if poll_interval is None:
        poll_interval = 0.0 if mock else 0.5
    if controller is None:
        controller = HardwareController(
            bus, guard, poll_interval=poll_interval
        )
    if telemetry is None:
        telemetry = TelemetryService(bus, nvml, sys_reader)
    return AppContext(
        bus=bus,
        guard=guard,
        controller=controller,
        telemetry=telemetry,
        nvml=nvml,
        sys_reader=sys_reader,
        conflict_detector=conflict_detector,
    )


class PrototypeHTTPServer(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, server_address, handler_cls, app: AppContext) -> None:
        self.app = app
        super().__init__(server_address, handler_cls)


class PrototypeRequestHandler(BaseHTTPRequestHandler):
    server_version = "GM5HG0A-Prototype/1.0"
    protocol_version = "HTTP/1.1"

    @property
    def app(self) -> AppContext:
        return self.server.app  # type: ignore[attr-defined]

    def log_message(self, format: str, *args: Any) -> None:
        # 原型保持终端干净；需要访问日志时由调用方在反向代理侧采集。
        return None

    def _common_headers(self, *, cache_control: str = "no-store") -> None:
        for key, value in CORS_HEADERS.items():
            self.send_header(key, value)
        self.send_header("Cache-Control", cache_control)

    def _send_json(
        self,
        status: int,
        *,
        ok: bool,
        data: Any = None,
        error: dict[str, str] | None = None,
        extra_headers: dict[str, str] | None = None,
    ) -> None:
        body = json.dumps(
            {"ok": ok, "data": data, "error": error},
            ensure_ascii=False,
            separators=(",", ":"),
        ).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self._common_headers()
        if extra_headers:
            for key, value in extra_headers.items():
                self.send_header(key, value)
        self.end_headers()
        try:
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _send_error(
        self,
        status: int,
        code: str,
        message: str,
        *,
        extra_headers: dict[str, str] | None = None,
    ) -> None:
        self._send_json(
            status,
            ok=False,
            data=None,
            error={"code": code, "message": message},
            extra_headers=extra_headers,
        )

    def _send_static_bytes(
        self,
        body: bytes,
        *,
        content_type: str,
        cache_control: str,
    ) -> None:
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self._common_headers(cache_control=cache_control)
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        try:
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _resolve_web_asset(self, raw_relative: str) -> Path | None:
        """严格解析 prototype/web 下白名单静态文件；任何越界均返回 None。"""

        try:
            decoded = unquote(raw_relative, errors="strict")
        except (UnicodeDecodeError, ValueError):
            return None
        if (
            not decoded
            or "\x00" in decoded
            or "\\" in decoded
            or decoded.startswith("/")
            or ".." in decoded
        ):
            return None
        parts = decoded.split("/")
        if any(part in ("", ".", "..") or ":" in part for part in parts):
            return None
        suffix = Path(parts[-1]).suffix.lower()
        if suffix not in STATIC_MIME_TYPES:
            return None
        try:
            target = (WEB_ROOT / decoded).resolve()
            if not target.is_relative_to(WEB_ROOT):
                return None
        except (OSError, RuntimeError, ValueError):
            return None
        if not target.is_file():
            return None
        return target

    def _serve_web_file(self, candidate: Path) -> None:
        suffix = candidate.suffix.lower()
        content_type = STATIC_MIME_TYPES.get(suffix)
        if content_type is None:
            self._send_error(404, "NOT_FOUND", "静态资源不存在")
            return
        try:
            body = candidate.read_bytes()
        except OSError:
            self._send_error(404, "NOT_FOUND", "静态资源不存在")
            return
        self._send_static_bytes(
            body,
            content_type=content_type,
            cache_control="no-store",
        )

    def _serve_index(self) -> None:
        index_path = (WEB_ROOT / "index.html").resolve()
        try:
            if not index_path.is_relative_to(WEB_ROOT):
                self._send_error(404, "NOT_FOUND", "静态资源不存在")
                return
        except (OSError, ValueError):
            self._send_error(404, "NOT_FOUND", "静态资源不存在")
            return
        self._serve_web_file(index_path)

    def _serve_favicon(self) -> None:
        icon_path = (WEB_ROOT / "favicon.svg").resolve()
        try:
            if not icon_path.is_relative_to(WEB_ROOT) or not icon_path.is_file():
                self._send_error(404, "NOT_FOUND", "静态资源不存在")
                return
        except (OSError, ValueError):
            self._send_error(404, "NOT_FOUND", "静态资源不存在")
            return
        self._serve_web_file(icon_path)

    def _route_path(self) -> str:
        path = urlsplit(self.path).path
        if len(path) > 1:
            path = path.rstrip("/")
        return path

    def do_OPTIONS(self) -> None:
        self.send_response(204)
        self._common_headers()
        self.send_header("Content-Length", "0")
        self.end_headers()

    def do_GET(self) -> None:
        parsed = urlsplit(self.path)
        path = self._route_path()
        raw_path = parsed.path or "/"
        try:
            if path == "/api/health":
                self._send_json(200, ok=True, data=self.app.get_health())
                return
            if path == "/api/telemetry":
                self._send_json(
                    200, ok=True, data=self.app.telemetry.get_telemetry()
                )
                return
            if path == "/api/state":
                self._send_json(200, ok=True, data=self.app.get_state())
                return
            if path == "/api/audit":
                values = parse_qs(parsed.query, keep_blank_values=True).get(
                    "limit", ["50"]
                )
                raw_limit = values[-1] if values else "50"
                try:
                    limit = int(raw_limit)
                except (TypeError, ValueError):
                    raise GuardError(
                        "INVALID_ARGUMENT", "limit 必须是 1..500 的整数", 400
                    )
                self._send_json(
                    200, ok=True, data=self.app.guard.read_audit(limit)
                )
                return
            if raw_path == "/":
                self._serve_index()
                return
            if raw_path == "/favicon.ico":
                self._serve_favicon()
                return
            if raw_path.startswith("/web/"):
                candidate = self._resolve_web_asset(raw_path[len("/web/") :])
                if candidate is None:
                    self._send_error(404, "NOT_FOUND", "静态资源不存在")
                else:
                    self._serve_web_file(candidate)
                return
            if path in POST_ROUTES:
                self._send_error(
                    405,
                    "METHOD_NOT_ALLOWED",
                    "该接口仅支持 POST",
                    extra_headers={"Allow": "POST, OPTIONS"},
                )
                return
            self._send_error(404, "NOT_FOUND", "接口不存在")
        except GuardError as exc:
            self._send_error(exc.status_code, exc.code, exc.message)
        except EcBusError as exc:
            self._send_error(503, "DRIVER_ERROR", str(exc))
        except Exception as exc:
            self._send_error(
                500, "INTERNAL_ERROR", f"服务内部异常: {exc}"
            )

    def _read_json_object(self) -> dict[str, Any]:
        length_header = self.headers.get("Content-Length")
        try:
            length = int(length_header) if length_header is not None else 0
        except (TypeError, ValueError):
            raise GuardError("INVALID_ARGUMENT", "Content-Length 无效", 400)
        if length < 0:
            raise GuardError("INVALID_ARGUMENT", "Content-Length 无效", 400)
        if length > MAX_BODY_BYTES:
            raise GuardError("PAYLOAD_TOO_LARGE", "请求体超过 1 MiB 限制", 413)
        raw = self.rfile.read(length) if length else b""
        if not raw:
            return {}
        try:
            payload = json.loads(raw.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise GuardError("INVALID_JSON", f"JSON 解析失败: {exc}", 400)
        if not isinstance(payload, dict):
            raise GuardError("INVALID_ARGUMENT", "JSON 请求体必须是对象", 400)
        return payload

    def do_POST(self) -> None:
        path = self._route_path()
        raw_path = urlsplit(self.path).path or "/"
        if raw_path == "/" or raw_path.startswith("/web/") or raw_path == "/favicon.ico":
            self._send_error(
                405,
                "METHOD_NOT_ALLOWED",
                "静态资源仅支持 GET",
                extra_headers={"Allow": "GET, OPTIONS"},
            )
            return
        if path not in POST_ROUTES:
            if path in GET_ROUTES:
                self._send_error(
                    405,
                    "METHOD_NOT_ALLOWED",
                    "该接口仅支持 GET",
                    extra_headers={"Allow": "GET, OPTIONS"},
                )
            else:
                self._send_error(404, "NOT_FOUND", "接口不存在")
            return
        try:
            payload = self._read_json_object()
            data = self.app.handle_control(path, payload)
            self._send_json(200, ok=True, data=data)
        except GuardError as exc:
            self._send_error(exc.status_code, exc.code, exc.message)
        except EcBusError as exc:
            self._send_error(503, "DRIVER_ERROR", str(exc))
        except Exception as exc:
            self._send_error(
                500, "INTERNAL_ERROR", f"服务内部异常: {exc}"
            )

    def _unsupported_method(self) -> None:
        self._send_error(
            405,
            "METHOD_NOT_ALLOWED",
            "仅支持 GET / POST / OPTIONS",
            extra_headers={"Allow": "GET, POST, OPTIONS"},
        )

    do_PUT = _unsupported_method
    do_DELETE = _unsupported_method
    do_PATCH = _unsupported_method
    do_HEAD = _unsupported_method


def create_server(
    host: str = "127.0.0.1",
    port: int = 18765,
    *,
    mock: bool = False,
    allow_write: bool = False,
    **app_kwargs: Any,
) -> PrototypeHTTPServer:
    app = build_app(mock=mock, allow_write=allow_write, **app_kwargs)
    try:
        return PrototypeHTTPServer((host, port), PrototypeRequestHandler, app)
    except Exception:
        app.close()
        raise


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="GM5HG0A 阶段 A 纯标准库硬件控制原型（默认只读）"
    )
    parser.add_argument(
        "--host", default="127.0.0.1", help="监听地址（默认 127.0.0.1）"
    )
    parser.add_argument(
        "--port", type=int, default=18765, help="监听端口（默认 18765）"
    )
    parser.add_argument(
        "--mock", action="store_true", help="使用 MockEcBus 离线模式"
    )
    parser.add_argument(
        "--allow-write",
        action="store_true",
        help="启动时显式解除只读锁（仍受白名单/ProjectID/冲突进程/参数护栏约束）",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = _build_parser().parse_args(argv)
    server = create_server(
        host=args.host,
        port=args.port,
        mock=args.mock,
        allow_write=args.allow_write,
    )
    mode = server.app.bus.mode_name
    print(
        f"GM5HG0A prototype listening on http://{args.host}:{args.port} "
        f"mode={mode} read_only={not args.allow_write}",
        flush=True,
    )
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.shutdown()
        server.server_close()
        server.app.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
