#!/usr/bin/env python3
"""实机零写入只读冒烟验收。

运行：python prototype/smoke_readonly.py

本脚本创建一个 allow_write=False 的 AcpiEcBus（驱动 IOCTL 要求 RW 句柄
权限，但软件层在任何写 ioctl 前硬拦截），并在回环地址启动默认
read_only=True 的原型服务；仅执行 GET 与预期被 403 READ_ONLY_LOCKED 拦截的
POST。不会调用 unlock 成功路径，也不会向真实 EC 写入任何字节。
"""

from __future__ import annotations

import http.client
import json
from pathlib import Path
import sys
import threading
from typing import Any

# 在 PowerShell / DSH 管道下保持中文输出可读。
for _stream in (sys.stdout, sys.stderr):
    try:
        _stream.reconfigure(encoding="utf-8", errors="replace")
    except Exception:
        pass

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from prototype.hw.controller import HardwareController
from prototype.hw.ec_bus import AcpiEcBus
from prototype.hw.guard import DEFAULT_AUDIT_PATH, SafetyGuard
from prototype.hw.nvml_reader import NvmlReader
from prototype.hw.registers import clone_default_fan_table
from prototype.hw.sys_reader import OEM_CONFLICT_PROCESS_NAMES, SystemReader
from prototype.hw.telemetry import TelemetryService
from prototype.server import create_server


class SmokeFailure(AssertionError):
    pass


def require(condition: bool, message: str) -> None:
    if not condition:
        raise SmokeFailure(message)


def request_json(
    port: int,
    method: str,
    path: str,
    payload: Any | None = None,
) -> tuple[int, dict[str, Any]]:
    data = None
    headers = {"Connection": "close"}
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
    try:
        conn.request(method, path, body=data, headers=headers)
        resp = conn.getresponse()
        raw = resp.read()
        try:
            body = json.loads(raw.decode("utf-8")) if raw else {}
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise SmokeFailure(
                f"{method} {path} 返回非 JSON（HTTP {resp.status}）: {exc}"
            ) from exc
        return resp.status, body
    finally:
        conn.close()


def pass_line(label: str, detail: str = "") -> None:
    suffix = f" — {detail}" if detail else ""
    print(f"[PASS] {label}{suffix}", flush=True)


def main() -> int:
    audit_path = Path(DEFAULT_AUDIT_PATH)
    try:
        audit_before = (
            len(audit_path.read_text(encoding="utf-8").splitlines())
            if audit_path.exists()
            else 0
        )
    except OSError:
        audit_before = 0

    bus = AcpiEcBus(allow_write=False)
    nvml = NvmlReader()
    sys_reader = SystemReader()
    guard = SafetyGuard(
        bus,
        read_only=True,
        conflict_detector=sys_reader.detect_conflicts,
        audit_path=audit_path,
    )
    controller = HardwareController(bus, guard, poll_interval=0.5)
    telemetry = TelemetryService(bus, nvml, sys_reader)
    server = None
    thread = None
    try:
        if not bus.driver_ok:
            raise SmokeFailure(f"ACPIDriver 打开失败: {bus.open_error}")
        require(bus.allow_write is False, "实机总线必须以 allow_write=False 打开")
        require(bus.write_capable is False, "实机总线不得具备写能力")
        pass_line(
            "只读 ACPIDriver 句柄",
            f"open=True, write_capable={bus.write_capable}, min_interval={bus.min_interval*1000:.0f}ms",
        )

        server = create_server(
            "127.0.0.1",
            0,
            mock=False,
            allow_write=False,
            bus=bus,
            guard=guard,
            controller=controller,
            telemetry=telemetry,
            nvml=nvml,
            sys_reader=sys_reader,
            conflict_detector=sys_reader.detect_conflicts,
        )
        port = int(server.server_address[1])
        thread = threading.Thread(
            target=server.serve_forever,
            kwargs={"poll_interval": 0.02},
            daemon=True,
        )
        thread.start()

        # 1. health / ProjectID / 冲突检测
        status, health_env = request_json(port, "GET", "/api/health")
        require(status == 200 and health_env.get("ok") is True, "GET /api/health 失败")
        health = health_env["data"]
        require(health["mode"] == "live", f"mode 应为 live，实际 {health['mode']}")
        require(health["read_only"] is True, "默认 read_only 必须为 True")
        require(health["project_id"] == 0x19, f"ProjectID 应为 0x19，实际 {health['project_id']!r}")
        require(health["driver_ok"] is True, "driver_ok 应为 True")
        require(health["nvml_ok"] is True, f"nvml_ok 应为 True，实际 {health['nvml_ok']!r}")
        conflicts = health["conflicts"]
        require(isinstance(conflicts, list), "conflicts 必须是列表")
        require(
            all(name in OEM_CONFLICT_PROCESS_NAMES for name in conflicts),
            f"冲突进程列表包含未知项: {conflicts}",
        )
        expected_conflicts = sys_reader.detect_conflicts()
        require(
            conflicts == expected_conflicts,
            f"health conflicts={conflicts} 与独立检测={expected_conflicts} 不一致",
        )
        pass_line(
            "ProjectID 与默认只读状态",
            f"ProjectID=0x{health['project_id']:02X} (25), mode=live, read_only=True",
        )
        pass_line(
            "原厂冲突进程检测",
            ("检测到 " + ", ".join(conflicts)) if conflicts else "检测正常，当前未检测到原厂进程",
        )

        # 2. 实时遥测：EC 双风扇、候选温度、NVML RTX 4060、内存、电池
        status, tel_env = request_json(port, "GET", "/api/telemetry")
        require(status == 200 and tel_env.get("ok") is True, "GET /api/telemetry 失败")
        tel = tel_env["data"]
        cpu_rpm = tel["cpu_fan_rpm"]
        gpu_rpm = tel["gpu_fan_rpm"]
        require(
            isinstance(cpu_rpm, int) and 0 <= cpu_rpm <= 12000,
            f"CPU 主风扇 RPM 不合理: {cpu_rpm!r}",
        )
        require(
            isinstance(gpu_rpm, int) and 0 <= gpu_rpm <= 12000,
            f"GPU 副风扇 RPM 不合理: {gpu_rpm!r}",
        )
        require(max(cpu_rpm, gpu_rpm) > 0, "双风扇读数均为 0，传感器可能未工作")
        pass_line(
            "双风扇 RPM（CPU 高/低 0x0464/5，GPU 高/低 0x046C/0x046B）",
            f"CPU={cpu_rpm} RPM, GPU={gpu_rpm} RPM",
        )

        require(tel["cpu_temp_verified"] is False, "CPU 候选温度不得标为已验证")
        require(
            tel["ec_temperature_candidates"]["status"] == "UNVERIFIED",
            "温度协议状态必须为 UNVERIFIED",
        )
        pass_line(
            "EC 温度只读候选（UNVERIFIED）",
            f"0x043E={tel['ec_temperature_candidates']['cpu_0x043E']}°C, "
            f"0x044F={tel['ec_temperature_candidates']['gpu_0x044F']}°C",
        )

        require(tel["gpu_available"] is True, f"NVML 不可用: {tel.get('gpu_error')}")
        gpu_name = tel.get("gpu_name") or ""
        require("RTX 4060" in gpu_name.upper(), f"NVML GPU 名称异常: {gpu_name!r}")
        require(
            isinstance(tel["gpu_temp"], int) and 0 < tel["gpu_temp"] <= 110,
            f"GPU 温度异常: {tel['gpu_temp']!r}",
        )
        require(
            isinstance(tel["gpu_power_w"], (int, float))
            and 0 <= tel["gpu_power_w"] <= 200,
            f"GPU 功耗异常: {tel['gpu_power_w']!r}",
        )
        require(
            isinstance(tel["gpu_memory_total_mb"], (int, float))
            and 7000 <= tel["gpu_memory_total_mb"] <= 9000,
            f"GPU 显存总量异常: {tel['gpu_memory_total_mb']!r} MB",
        )
        require(
            isinstance(tel["gpu_memory_used_mb"], (int, float))
            and 0 <= tel["gpu_memory_used_mb"] <= tel["gpu_memory_total_mb"],
            f"GPU 显存已用异常: {tel['gpu_memory_used_mb']!r} MB",
        )
        require(
            isinstance(tel["gpu_core_clock_mhz"], int)
            and tel["gpu_core_clock_mhz"] > 0,
            f"GPU 核心频率异常: {tel['gpu_core_clock_mhz']!r} MHz",
        )
        require(
            isinstance(tel["gpu_usage"], int) and 0 <= tel["gpu_usage"] <= 100,
            f"GPU 利用率异常: {tel['gpu_usage']!r}",
        )
        pass_line(
            "NVML GPU 遥测",
            f"{gpu_name}, temp={tel['gpu_temp']}°C, power={tel['gpu_power_w']}W, "
            f"util={tel['gpu_usage']}%, mem={tel['gpu_memory_used_mb']}/"
            f"{tel['gpu_memory_total_mb']}MB, clock={tel['gpu_core_clock_mhz']}MHz",
        )

        mem_total = tel["memory_total_mb"]
        mem_used = tel["memory_used_mb"]
        mem_pct = tel["memory_percent"]
        require(
            isinstance(mem_total, (int, float)) and mem_total > 0,
            f"内存总量异常: {mem_total!r}",
        )
        require(
            isinstance(mem_used, (int, float)) and 0 <= mem_used <= mem_total,
            f"内存已用异常: {mem_used!r}",
        )
        require(
            isinstance(mem_pct, (int, float)) and 0 <= mem_pct <= 100,
            f"内存占比异常: {mem_pct!r}",
        )
        battery_pct = tel["battery_percent"]
        require(
            isinstance(battery_pct, int) and 0 <= battery_pct <= 100,
            f"电池电量异常: {battery_pct!r}",
        )
        require(isinstance(tel["ac_online"], bool), f"AC 在线状态异常: {tel['ac_online']!r}")
        pass_line(
            "内存与电池/供电",
            f"内存 {mem_used}/{mem_total} MB ({mem_pct}%), "
            f"电量={battery_pct}% ({tel['battery_source']}), AC在线={tel['ac_online']}",
        )

        # 3. GET /api/state 与只读审计
        status, state_env = request_json(port, "GET", "/api/state")
        require(status == 200 and state_env.get("ok") is True, "GET /api/state 失败")
        state = state_env["data"]
        require(state["read_only"] is True, "state.read_only 应为 True")
        require(len(state["fan_table"]["cpu"]) == 16, "当前 CPU 风扇表不是 16 档")
        require(len(state["fan_table"]["gpu"]) == 16, "当前 GPU 风扇表不是 16 档")
        require(
            state["keyboard"]["protocol_status"] == "UNVERIFIED",
            "键盘协议状态必须保持 UNVERIFIED",
        )
        pass_line(
            "配置快照只读读取",
            f"mode={state['mode']}, fan_boost={state['fan_boost']}, "
            f"keyboard_raw=0x{state['keyboard']['raw_0x078C']:02X} (UNVERIFIED)",
        )

        # 4. 默认只读锁必须拦截全部控制写接口，且零 EC 写入
        gaming = clone_default_fan_table("gaming")
        attempts = [
            ("/api/control/mode", {"mode": "gaming"}),
            ("/api/control/fan-boost", {"enabled": True}),
            (
                "/api/control/fan-curve",
                {"cpu_points": gaming["cpu"], "gpu_points": gaming["gpu"], "enable": True},
            ),
            ("/api/control/fan-curve", {"action": "reset_default", "mode": "gaming"}),
            ("/api/control/battery-mode", {"mode": "middle"}),
            ("/api/control/keyboard", {"enabled": True, "brightness": 2, "rgb": [255, 0, 0]}),
        ]
        for path, payload in attempts:
            status, env = request_json(port, "POST", path, payload)
            require(status == 403, f"POST {path} 应为 403，实际 {status}")
            require(env.get("ok") is False, f"POST {path} ok 应为 false")
            error = env.get("error") or {}
            require(
                error.get("code") == "READ_ONLY_LOCKED",
                f"POST {path} 错误码应为 READ_ONLY_LOCKED，实际 {error.get('code')!r}",
            )
        pass_line(
            "默认只读锁拦截",
            f"{len(attempts)} 个写接口全部返回 403 READ_ONLY_LOCKED",
        )

        # 5. 错误确认口令必须被拒且锁状态不变；不发送正确口令。
        status, env = request_json(
            port,
            "POST",
            "/api/safety/write-lock",
            {"read_only": False, "confirm": "WRONG_CONFIRM"},
        )
        require(status == 400, f"错误解锁口令应返回 400，实际 {status}")
        require(
            (env.get("error") or {}).get("code") == "CONFIRMATION_REQUIRED",
            "错误解锁口令错误码应为 CONFIRMATION_REQUIRED",
        )
        status, health_env2 = request_json(port, "GET", "/api/health")
        require(status == 200 and health_env2["data"]["read_only"] is True, "只读锁被意外解除")
        pass_line("解锁保护", "错误确认口令返回 400 CONFIRMATION_REQUIRED，read_only 仍为 True")

        # 6. 检查本次冒烟新增审计记录全部为被拦截，无成功寄存器写入。
        status, audit_env = request_json(port, "GET", "/api/audit?limit=500")
        require(status == 200 and audit_env.get("ok") is True, "GET /api/audit 失败")
        entries = audit_env["data"]
        try:
            all_lines = (
                audit_path.read_text(encoding="utf-8").splitlines()
                if audit_path.exists()
                else []
            )
        except OSError as exc:
            raise SmokeFailure(f"读取审计文件失败: {exc}") from exc
        new_lines = all_lines[audit_before:]
        new_entries = [json.loads(line) for line in new_lines if line.strip()]
        require(len(new_entries) == len(attempts) + 1, "新增审计条数不符")
        for entry in new_entries:
            require(entry.get("status") == "denied", f"出现非 denied 审计: {entry}")
            require(
                entry.get("code") in ("READ_ONLY_LOCKED", "CONFIRMATION_REQUIRED"),
                f"新增审计错误码异常: {entry.get('code')}",
            )
            if entry.get("register") is not None:
                require(
                    entry.get("after") is None,
                    f"寄存器写入拦截记录不应有写后回读值: {entry}",
                )
        require(
            len(entries) >= len(new_entries) and entries[-len(new_entries):] == new_entries,
            "GET /api/audit 返回与本次新增审计不一致",
        )
        pass_line(
            "零写入审计证据",
            f"本次新增 {len(new_entries)} 条均为 denied，无成功写/回读记录",
        )

        print("\n只读冒烟验收全部通过（实机 EC 写入 0 次）。", flush=True)
        return 0
    except SmokeFailure as exc:
        print(f"[FAIL] {exc}", file=sys.stderr, flush=True)
        return 1
    except Exception as exc:
        print(f"[FAIL] 未预期异常: {exc!r}", file=sys.stderr, flush=True)
        return 1
    finally:
        if server is not None:
            server.shutdown()
            server.server_close()
            server.app.close()
        if thread is not None:
            thread.join(timeout=3)
        try:
            bus.close()
        except Exception:
            pass
        try:
            nvml.close()
        except Exception:
            pass


if __name__ == "__main__":
    raise SystemExit(main())
