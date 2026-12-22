"""聚合实时遥测与当前 EC 可控配置状态快照。"""

from __future__ import annotations

from datetime import datetime, timezone
from typing import Any

from .registers import (
    ADDR_AP_OEM_BYTE4,
    ADDR_AP_OEM_BYTE6,
    ADDR_BATTERY_RSOC,
    ADDR_BATTERY_TEMP,
    ADDR_CPU_FAN_RPM_HI,
    ADDR_CPU_FAN_RPM_LO,
    ADDR_CPU_TEMP_CANDIDATE,
    ADDR_CUSTOM_MODE_FLAG,
    ADDR_DEFAULT_PL_TABLES,
    ADDR_GPU_FAN_RPM_HI,
    ADDR_GPU_FAN_RPM_LO,
    ADDR_GPU_TEMP_CANDIDATE,
    ADDR_MAFAN_CONTROL_BYTE,
    ADDR_MYFANCCI_MODE_INDEX,
    ADDR_PL1,
    ADDR_PL2,
    ADDR_PL4,
    ADDR_PROJECT_ID,
    ADDR_RGB_B,
    ADDR_RGB_G,
    ADDR_RGB_R,
    ADDR_SINGLEKBL_ENABLE,
    ADDR_SUPPORT_BYTE6,
    ADDR_TRIGGER_BYTE,
    CUSTOM_MODE_FLAG_MASK,
    DEFAULT_FAN_TABLES,
    DEFAULT_POWER_LIMITS,
    FAN_BOOST_MASK,
    FAN_TABLE_WRITE_REGISTERS,
    KEYBOARD_BRIGHTNESS_MASK,
    KEYBOARD_BRIGHTNESS_SHIFT,
    KEYBOARD_POWER_DISABLE_MASK,
    KEYBOARD_PROTOCOL_STATUS,
    KEYBOARD_VALID_FLAG_MASK,
    OBSERVED_KEYBOARD_REGISTER_0X078C,
    RAMFAN1P5_ENABLE_MASK,
    RAMFAN1P5_SUPPORT_MASK,
    TEMPERATURE_PROTOCOL_STATUS,
    combine_rpm,
    decode_fan_curve_from_ec,
    clone_default_fan_table,
)


TELEMETRY_ADDRS: tuple[int, ...] = (
    ADDR_PROJECT_ID,
    ADDR_CPU_TEMP_CANDIDATE,
    ADDR_GPU_TEMP_CANDIDATE,
    ADDR_CPU_FAN_RPM_HI,
    ADDR_CPU_FAN_RPM_LO,
    ADDR_GPU_FAN_RPM_HI,
    ADDR_GPU_FAN_RPM_LO,
    ADDR_BATTERY_RSOC,
    ADDR_BATTERY_TEMP,
    ADDR_MAFAN_CONTROL_BYTE,
    ADDR_CUSTOM_MODE_FLAG,
    ADDR_PL1,
    ADDR_PL2,
    ADDR_PL4,
    ADDR_AP_OEM_BYTE6,
    ADDR_AP_OEM_BYTE4,
    ADDR_SINGLEKBL_ENABLE,
    ADDR_RGB_R,
    ADDR_RGB_G,
    ADDR_RGB_B,
    ADDR_TRIGGER_BYTE,
    ADDR_SUPPORT_BYTE6,
)

STATE_ADDRS: tuple[int, ...] = tuple(
    dict.fromkeys(
        (
            *TELEMETRY_ADDRS,
            ADDR_MYFANCCI_MODE_INDEX,
            *ADDR_DEFAULT_PL_TABLES["gaming"],
            *ADDR_DEFAULT_PL_TABLES["office"],
            *ADDR_DEFAULT_PL_TABLES["turbo"],
            *sorted(FAN_TABLE_WRITE_REGISTERS),
        )
    )
)


def _now_iso() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace(
        "+00:00", "Z"
    )


def decode_mode(raw_0751: int, raw_0726: int = 0) -> str:
    """依据 0x0751 模式位与 0x0726 Bit7 自定义标志解码当前模式。"""

    if raw_0726 & CUSTOM_MODE_FLAG_MASK:
        return "custom"
    # 先剔除 Bit6 FanBoost，否则 0xE0/0x50/0x40 会误判为 unknown。
    base = raw_0751 & 0xF0 & ~FAN_BOOST_MASK
    if base == 0xA0:
        return "office"
    if base == 0x10:
        return "turbo"
    if base == 0x00:
        return "gaming"
    return "unknown"


def decode_battery_mode(raw: int) -> str:
    bits = raw & 0x30
    if bits == 0x00:
        return "high"
    if bits == 0x10:
        return "middle"
    if bits == 0x20:
        return "low"
    return "unknown"


def decode_keyboard(raw: int) -> dict[str, Any]:
    """解码 0x078C 只读快照；写入协议保持 UNVERIFIED。"""

    brightness_code = (raw & KEYBOARD_BRIGHTNESS_MASK) >> KEYBOARD_BRIGHTNESS_SHIFT
    valid_flag = bool(raw & KEYBOARD_VALID_FLAG_MASK)
    power_disabled = bool(raw & KEYBOARD_POWER_DISABLE_MASK)
    return {
        "raw_0x078C": raw,
        "raw_hex": f"0x{raw:02X}",
        "enabled": not power_disabled,
        "power_disabled": power_disabled,
        "brightness": brightness_code,
        "brightness_in_range_0_4": 0 <= brightness_code <= 4,
        "setter_valid_flag_bit4": valid_flag,
        "protocol_status": KEYBOARD_PROTOCOL_STATUS,
        "write_blocked": True,
        "observed_register_0x078C": OBSERVED_KEYBOARD_REGISTER_0X078C,
        "note": (
            "0x078C 实机观测与 SingleZone 静态 setter 输出不一致；"
            "写入寄存器保持 UNVERIFIED 拦截"
        ),
    }


class TelemetryService:
    def __init__(self, bus, nvml=None, sys_reader=None) -> None:
        self.bus = bus
        self.nvml = nvml
        self.sys_reader = sys_reader

    def _nvml_report(self) -> dict[str, Any]:
        if self.nvml is None:
            return {
                "available": False,
                "error": "NVML 读取器未初始化",
                "name": None,
                "temperature_c": None,
                "power_w": None,
                "utilization_gpu_pct": None,
                "utilization_memory_pct": None,
                "memory_used_mb": None,
                "memory_total_mb": None,
                "core_clock_mhz": None,
            }
        try:
            report = self.nvml.read()
            return dict(report) if isinstance(report, dict) else {
                "available": False,
                "error": "NVML 返回格式异常",
            }
        except Exception as exc:  # 防御非内置 reader
            return {
                "available": False,
                "error": str(exc) or exc.__class__.__name__,
                "name": None,
                "temperature_c": None,
                "power_w": None,
                "utilization_gpu_pct": None,
                "utilization_memory_pct": None,
                "memory_used_mb": None,
                "memory_total_mb": None,
                "core_clock_mhz": None,
            }

    def get_telemetry(self) -> dict[str, Any]:
        ec = self.bus.read_block(TELEMETRY_ADDRS)
        cpu_fan_rpm = combine_rpm(
            ec[ADDR_CPU_FAN_RPM_HI], ec[ADDR_CPU_FAN_RPM_LO]
        )
        # 特别注意：GPU 副风扇高字节在 0x046C，低字节在 0x046B。
        gpu_fan_rpm = combine_rpm(
            ec[ADDR_GPU_FAN_RPM_HI], ec[ADDR_GPU_FAN_RPM_LO]
        )
        cpu_candidate = ec[ADDR_CPU_TEMP_CANDIDATE]
        gpu_candidate = ec[ADDR_GPU_TEMP_CANDIDATE]
        nv = self._nvml_report()
        nvml_available = bool(nv.get("available"))
        gpu_temp = (
            nv.get("temperature_c")
            if nvml_available and nv.get("temperature_c") is not None
            else gpu_candidate
        )
        cpu_usage = (
            float(self.sys_reader.cpu_usage()) if self.sys_reader is not None else 0.0
        )
        logical_cpus = (
            int(self.sys_reader.logical_cpus) if self.sys_reader is not None else 0
        )
        memory = (
            dict(self.sys_reader.memory_info())
            if self.sys_reader is not None
            else {"total_mb": None, "used_mb": None, "available_mb": None, "percent": None}
        )
        battery = (
            dict(self.sys_reader.battery_status(ec[ADDR_BATTERY_RSOC]))
            if self.sys_reader is not None
            else {
                "percent": ec[ADDR_BATTERY_RSOC],
                "source": "ec:0x04AB",
                "ac_online": None,
                "charging": None,
            }
        )
        return {
            "timestamp": _now_iso(),
            "bus_mode": self.bus.mode_name,
            "cpu_temp": cpu_candidate,
            "cpu_temp_verified": False,
            "cpu_temp_source": "ec_candidate:0x043E",
            "cpu_temp_protocol_status": TEMPERATURE_PROTOCOL_STATUS,
            "cpu_usage": cpu_usage,
            "cpu_logical_cores": logical_cpus,
            "gpu_temp": gpu_temp,
            "gpu_temp_verified": bool(nvml_available),
            "gpu_temp_source": "nvml" if nvml_available else "ec_candidate:0x044F",
            "gpu_available": nvml_available,
            "gpu_name": nv.get("name"),
            "gpu_power_w": nv.get("power_w"),
            "gpu_usage": nv.get("utilization_gpu_pct"),
            "gpu_memory_utilization_pct": nv.get("utilization_memory_pct"),
            "gpu_memory_used_mb": nv.get("memory_used_mb"),
            "gpu_memory_total_mb": nv.get("memory_total_mb"),
            "gpu_core_clock_mhz": nv.get("core_clock_mhz"),
            "gpu_error": nv.get("error"),
            "cpu_fan_rpm": cpu_fan_rpm,
            "gpu_fan_rpm": gpu_fan_rpm,
            "memory_total_mb": memory.get("total_mb"),
            "memory_used_mb": memory.get("used_mb"),
            "memory_available_mb": memory.get("available_mb"),
            "memory_percent": memory.get("percent"),
            "battery_percent": battery.get("percent"),
            "battery_source": battery.get("source"),
            "ac_online": battery.get("ac_online"),
            "battery_charging": battery.get("charging"),
            "battery_ec_temp_c": ec[ADDR_BATTERY_TEMP],
            "ec_temperature_candidates": {
                "cpu_0x043E": cpu_candidate,
                "gpu_0x044F": gpu_candidate,
                "verified": False,
                "status": TEMPERATURE_PROTOCOL_STATUS,
                "note": "A0 未在 GCUService 中实证 EC 温度寄存器；仅作只读候选值展示",
            },
            "fans": {"cpu_rpm": cpu_fan_rpm, "gpu_rpm": gpu_fan_rpm},
            "memory": memory,
            "battery": battery,
            "nvml": nv,
        }

    def get_state(self) -> dict[str, Any]:
        ec = self.bus.read_block(STATE_ADDRS)
        raw_0751 = ec[ADDR_MAFAN_CONTROL_BYTE]
        raw_0726 = ec[ADDR_CUSTOM_MODE_FLAG]
        default_power_limits: dict[str, dict[str, int]] = {}
        for mode, addrs in ADDR_DEFAULT_PL_TABLES.items():
            default_power_limits[mode] = {
                "pl1": ec[addrs[0]],
                "pl2": ec[addrs[1]],
                "pl4": ec[addrs[2]],
                "dstate": ec[addrs[3]],
            }
        keyboard_raw = ec[ADDR_SINGLEKBL_ENABLE]
        keyboard = decode_keyboard(keyboard_raw)
        keyboard["rgb_levels"] = {
            "r": ec[ADDR_RGB_R],
            "g": ec[ADDR_RGB_G],
            "b": ec[ADDR_RGB_B],
        }
        keyboard["trigger_raw_0x0767"] = ec[ADDR_TRIGGER_BYTE]
        current_curve = decode_fan_curve_from_ec(ec)
        return {
            "project_id": ec[ADDR_PROJECT_ID],
            "mode": decode_mode(raw_0751, raw_0726),
            "mode_register_0x0751": raw_0751,
            "custom_mode_flag_0x0726": raw_0726,
            "fan_boost": bool(raw_0751 & FAN_BOOST_MASK),
            "fan_boost_register_bit": FAN_BOOST_MASK,
            "power_limits": {
                "pl1": ec[ADDR_PL1],
                "pl2": ec[ADDR_PL2],
                "pl4": ec[ADDR_PL4],
                "unit": "W",
            },
            "default_power_limits": default_power_limits,
            "official_power_limit_reference": {
                key: dict(value) for key, value in DEFAULT_POWER_LIMITS.items()
            },
            "battery_mode": decode_battery_mode(ec[ADDR_AP_OEM_BYTE4]),
            "battery_register_0x07A6": ec[ADDR_AP_OEM_BYTE4],
            "keyboard": keyboard,
            "ramfan1p5": {
                "enabled": bool(ec[ADDR_AP_OEM_BYTE6] & RAMFAN1P5_ENABLE_MASK),
                "raw_0x07C6": ec[ADDR_AP_OEM_BYTE6],
                "enable_mask": RAMFAN1P5_ENABLE_MASK,
                "support": bool(ec[ADDR_SUPPORT_BYTE6] & RAMFAN1P5_SUPPORT_MASK),
            },
            "myfancci_mode_index_0x07AB": ec[ADDR_MYFANCCI_MODE_INDEX],
            "myfancci_mode_index_status": "UNVERIFIED",
            "fan_table": current_curve,
            "default_fan_tables": {
                key: clone_default_fan_table(key) for key in ("office", "gaming", "turbo")
            },
            "protocol_verification": {
                "temperature_registers": "UNVERIFIED",
                "keyboard_0x078C": "UNVERIFIED",
                "myfancci_0x07AB": "UNVERIFIED",
                "ramfan1p5_0x07C6_bit2": "VERIFIED",
                "fan_curve_duty_scale_2": "VERIFIED",
                "gpu_fan_high_0x046C_low_0x046B": "VERIFIED",
                "fan_table_hysteresis_physical_direction": "INFERRED_STATIC_ONLY",
            },
        }
