"""受护栏保护的 EC 写入控制器（所有写入仅通过 SafetyGuard）。"""

from __future__ import annotations

import threading
import time
from typing import Any, Mapping, Sequence

from .guard import GuardError, SafetyGuard, validate_fan_curve, validate_power_limits
from .registers import (
    ADDR_AP_OEM_BYTE4,
    ADDR_AP_OEM_BYTE6,
    ADDR_CUSTOM_MODE_FLAG,
    ADDR_FAN_TABLE_CTRL,
    ADDR_FAN_TABLE_STATUS1,
    ADDR_FAN_TABLE_STATUS2,
    ADDR_MAFAN_CONTROL_BYTE,
    ADDR_PL1,
    ADDR_PL2,
    ADDR_PL4,
    ADDR_RGB_B,
    ADDR_RGB_G,
    ADDR_RGB_R,
    ADDR_SINGLEKBL_ENABLE,
    ADDR_TRIGGER_BYTE,
    BATTERY_BIT_LOW,
    BATTERY_BIT_MIDDLE,
    BATTERY_MODE_MASK,
    CUSTOM_MODE_FLAG_MASK,
    FAN_BOOST_MASK,
    FAN_HARDWARE_MODES,
    FAN_TABLE_MAGIC1,
    FAN_TABLE_MAGIC2,
    FAN_TABLE_POLL_ATTEMPTS,
    FAN_TABLE_POLL_INTERVAL_S,
    FAN_TABLE_RESET_MODE,
    FAN_TABLE_WRITE_REGISTERS,
    KEYBOARD_TRIGGER_RGB_MASK,
    MODE_BASE_0751,
    RAMFAN1P5_ENABLE_MASK,
    build_singlezone_enable,
    decode_fan_curve_from_ec,
    fan_curve_to_ec_plan,
    rgb_to_singlezone_levels,
)
from .telemetry import decode_mode


class HardwareController:
    """受护栏保护的写控制器；同一控制事务用 RLock 串行。"""

    def __init__(
        self,
        bus,
        guard: SafetyGuard,
        *,
        sleep_fn=time.sleep,
        poll_interval: float = FAN_TABLE_POLL_INTERVAL_S,
    ) -> None:
        if poll_interval < 0:
            raise ValueError("poll_interval 不得为负")
        self.bus = bus
        self.guard = guard
        self._lock = threading.RLock()
        self._sleep = sleep_fn
        self.poll_interval = float(poll_interval)

    # ------------------------------------------------------------------
    # 性能模式 / 功耗墙
    # ------------------------------------------------------------------
    def set_performance_mode(
        self,
        mode: str,
        pl1: int | None = None,
        pl2: int | None = None,
        pl4: int | None = None,
    ) -> dict[str, Any]:
        if not isinstance(mode, str) or mode not in FAN_HARDWARE_MODES:
            raise GuardError(
                "INVALID_MODE",
                "性能模式必须是 office / gaming / turbo / custom",
                400,
            )
        pls = (pl1, pl2, pl4)
        supplied_count = sum(value is not None for value in pls)
        if 0 < supplied_count < 3:
            raise GuardError(
                "INVALID_POWER_LIMITS",
                "pl1/pl2/pl4 必须同时提供或同时省略",
                400,
            )
        validated_pls: tuple[int, int, int] | None = None
        if supplied_count == 3:
            validated_pls = validate_power_limits(pl1, pl2, pl4)
        elif mode == "custom":
            raise GuardError(
                "INVALID_POWER_LIMITS",
                "custom 模式必须显式提供 pl1、pl2、pl4",
                400,
            )

        with self._lock:
            current_0751 = self.bus.read_byte(ADDR_MAFAN_CONTROL_BYTE)
            boost_bit = current_0751 & FAN_BOOST_MASK
            target_0751 = (MODE_BASE_0751[mode] | boost_bit) & 0xFF

            # 原厂顺序：先 0x0751，再 0x0726 Bit7，最后 Custom PL1→PL2→PL4。
            self.guard.write_byte(
                ADDR_MAFAN_CONTROL_BYTE, target_0751, action="set_performance_mode"
            )
            current_0726 = self.bus.read_byte(ADDR_CUSTOM_MODE_FLAG)
            target_0726 = (
                (current_0726 | CUSTOM_MODE_FLAG_MASK)
                if mode == "custom"
                else (current_0726 & ~CUSTOM_MODE_FLAG_MASK)
            ) & 0xFF
            self.guard.write_byte(
                ADDR_CUSTOM_MODE_FLAG, target_0726, action="set_performance_mode"
            )

            if validated_pls is not None:
                for addr, value in zip(
                    (ADDR_PL1, ADDR_PL2, ADDR_PL4), validated_pls
                ):
                    self.guard.write_byte(
                        addr, value, action="set_performance_mode"
                    )

            # 控制事务级回读（单字节写入另由 guard.write_byte 逐项校验）。
            actual_0751 = self.bus.read_byte(ADDR_MAFAN_CONTROL_BYTE)
            actual_0726 = self.bus.read_byte(ADDR_CUSTOM_MODE_FLAG)
            if (actual_0751 & ~FAN_BOOST_MASK) != (target_0751 & ~FAN_BOOST_MASK):
                raise GuardError(
                    "READBACK_MISMATCH",
                    f"模式寄存器回读不一致: 目标 0x{target_0751:02X}，"
                    f"实际 0x{actual_0751:02X}",
                    500,
                )
            if (actual_0726 & CUSTOM_MODE_FLAG_MASK) != (
                target_0726 & CUSTOM_MODE_FLAG_MASK
            ):
                raise GuardError(
                    "READBACK_MISMATCH",
                    "0x0726 Bit7 自定义标志回读不一致",
                    500,
                )
            actual_pl1 = self.bus.read_byte(ADDR_PL1)
            actual_pl2 = self.bus.read_byte(ADDR_PL2)
            actual_pl4 = self.bus.read_byte(ADDR_PL4)
            if validated_pls is not None and (
                actual_pl1,
                actual_pl2,
                actual_pl4,
            ) != validated_pls:
                raise GuardError(
                    "READBACK_MISMATCH", "功耗墙寄存器回读不一致", 500
                )
            return {
                "mode": decode_mode(actual_0751, actual_0726),
                "requested_mode": mode,
                "register_0x0751": actual_0751,
                "custom_flag_0x0726": actual_0726,
                "fan_boost": bool(actual_0751 & FAN_BOOST_MASK),
                "power_limits_written": validated_pls is not None,
                "power_limits": {
                    "pl1": actual_pl1,
                    "pl2": actual_pl2,
                    "pl4": actual_pl4,
                    "unit": "W",
                },
            }

    def set_fan_boost(self, enabled: bool) -> dict[str, Any]:
        if not isinstance(enabled, bool):
            raise GuardError("INVALID_ARGUMENT", "enabled 必须是布尔值", 400)
        with self._lock:
            current = self.bus.read_byte(ADDR_MAFAN_CONTROL_BYTE)
            target = (
                (current | FAN_BOOST_MASK)
                if enabled
                else (current & ~FAN_BOOST_MASK)
            ) & 0xFF
            self.guard.write_byte(
                ADDR_MAFAN_CONTROL_BYTE, target, action="set_fan_boost"
            )
            actual = self.bus.read_byte(ADDR_MAFAN_CONTROL_BYTE)
            actual_0726 = self.bus.read_byte(ADDR_CUSTOM_MODE_FLAG)
            return {
                "enabled": bool(actual & FAN_BOOST_MASK),
                "register_0x0751": actual,
                "mode": decode_mode(actual, actual_0726),
            }

    # ------------------------------------------------------------------
    # RamFan1p5 16 档自定义曲线
    # ------------------------------------------------------------------
    def set_fan_curve(
        self,
        cpu_points: Sequence[Mapping[str, Any]],
        gpu_points: Sequence[Mapping[str, Any]],
        enable: bool = True,
    ) -> dict[str, Any]:
        if not isinstance(enable, bool):
            raise GuardError("INVALID_ARGUMENT", "enable 必须是布尔值", 400)
        cpu = validate_fan_curve(cpu_points, "CPU")
        gpu = validate_fan_curve(gpu_points, "GPU")
        plan = fan_curve_to_ec_plan(cpu, gpu)

        with self._lock:
            # 原厂 SetFanTable 包裹：先关 Bit2，写完整表，再按原厂判据恢复。
            raw_7c6 = self.bus.read_byte(ADDR_AP_OEM_BYTE6)
            self.guard.write_byte(
                ADDR_AP_OEM_BYTE6,
                raw_7c6 & ~RAMFAN1P5_ENABLE_MASK,
                action="set_fan_curve",
            )
            for addr, value in plan:
                self.guard.write_byte(addr, value, action="set_fan_curve")

            should_enable = False
            if enable:
                first = self.bus.read_byte(0x0F00)
                second = self.bus.read_byte(0x0F01)
                should_enable = bool(first != 0 or second != 0)
            current_7c6 = self.bus.read_byte(ADDR_AP_OEM_BYTE6)
            target_7c6 = (
                (current_7c6 & ~RAMFAN1P5_ENABLE_MASK)
                | (RAMFAN1P5_ENABLE_MASK if should_enable else 0)
            ) & 0xFF
            self.guard.write_byte(
                ADDR_AP_OEM_BYTE6, target_7c6, action="set_fan_curve"
            )
            actual_7c6 = self.bus.read_byte(ADDR_AP_OEM_BYTE6)
            curve_regs = self.bus.read_block(sorted(FAN_TABLE_WRITE_REGISTERS))
            actual_curve = decode_fan_curve_from_ec(curve_regs)
            return {
                "enabled": bool(actual_7c6 & RAMFAN1P5_ENABLE_MASK),
                "enable_requested": enable,
                "ramfan1p5_raw_0x07C6": actual_7c6,
                "fan_table": actual_curve,
                "written_registers": len(plan),
            }

    def reset_fan_curve_default(self, mode: str) -> dict[str, Any]:
        if not isinstance(mode, str) or mode not in FAN_TABLE_RESET_MODE:
            raise GuardError(
                "INVALID_MODE",
                "刷新默认风扇表模式必须是 office / gaming / turbo",
                400,
            )
        mode_code = FAN_TABLE_RESET_MODE[mode]
        with self._lock:
            # 魔法寄存器由 EC 状态机消费，不要求回读等于魔法值。
            self.guard.write_byte(
                ADDR_FAN_TABLE_CTRL,
                mode_code,
                action="reset_fan_curve_default",
                verify=False,
            )
            self.guard.write_byte(
                ADDR_FAN_TABLE_STATUS1,
                FAN_TABLE_MAGIC1,
                action="reset_fan_curve_default",
                verify=False,
            )
            self.guard.write_byte(
                ADDR_FAN_TABLE_STATUS2,
                FAN_TABLE_MAGIC2,
                action="reset_fan_curve_default",
                verify=False,
            )
            ready = False
            for _ in range(FAN_TABLE_POLL_ATTEMPTS):
                if self.poll_interval > 0:
                    self._sleep(self.poll_interval)
                status1 = self.bus.read_byte(ADDR_FAN_TABLE_STATUS1)
                status2 = self.bus.read_byte(ADDR_FAN_TABLE_STATUS2)
                if status1 != FAN_TABLE_MAGIC1 and status2 != FAN_TABLE_MAGIC2:
                    ready = True
                    break
            if not ready:
                raise GuardError(
                    "FAN_TABLE_TIMEOUT",
                    "默认风扇表刷新超时（EC 未退出魔法状态）",
                    504,
                )
            curve_regs = self.bus.read_block(sorted(FAN_TABLE_WRITE_REGISTERS))
            actual_curve = decode_fan_curve_from_ec(curve_regs)
            return {
                "mode": mode,
                "mode_code": mode_code,
                "reset": True,
                "fan_table": actual_curve,
            }

    # ------------------------------------------------------------------
    # 电池健康保护 / 键盘
    # ------------------------------------------------------------------
    def set_battery_mode(self, mode: str) -> dict[str, Any]:
        mode = self.guard.validate_battery_mode(mode)
        bits = {
            "high": 0x00,
            "middle": BATTERY_BIT_MIDDLE,
            "low": BATTERY_BIT_LOW,
        }[mode]
        with self._lock:
            current = self.bus.read_byte(ADDR_AP_OEM_BYTE4)
            target = (current & ~BATTERY_MODE_MASK) | bits
            self.guard.write_byte(
                ADDR_AP_OEM_BYTE4, target & 0xFF, action="set_battery_mode"
            )
            actual = self.bus.read_byte(ADDR_AP_OEM_BYTE4)
            return {
                "mode": mode,
                "register_0x07A6": actual,
            }

    def set_keyboard_backlight(
        self, enabled: bool, brightness: int, rgb: Mapping[str, int] | Sequence[int]
    ) -> dict[str, Any]:
        if not isinstance(enabled, bool):
            raise GuardError("INVALID_ARGUMENT", "enabled 必须是布尔值", 400)
        if (
            isinstance(brightness, bool)
            or not isinstance(brightness, int)
            or not 0 <= brightness <= 4
        ):
            raise GuardError(
                "INVALID_ARGUMENT", "brightness 必须是 0..4 的整数", 400
            )
        try:
            levels = rgb_to_singlezone_levels(rgb)
        except ValueError as exc:
            raise GuardError("INVALID_ARGUMENT", str(exc), 400) from exc
        with self._lock:
            raw = self.guard._safe_read(ADDR_SINGLEKBL_ENABLE)
            target = build_singlezone_enable(
                raw if raw is not None else 0, enabled, brightness
            )
            # 当前 0x078C 在 UNVERIFIED_WRITE_REGISTERS，guard 在任何总线写之前
            # 返回 403 UNVERIFIED_PROTOCOL（只读时则返回 403 READ_ONLY_LOCKED）。
            self.guard.write_byte(
                ADDR_SINGLEKBL_ENABLE, target, action="set_keyboard_backlight"
            )
            # 仅当未来实机验证完成、寄存器升级为 verified 后才会执行以下写入。
            for addr, value in zip((ADDR_RGB_R, ADDR_RGB_G, ADDR_RGB_B), levels):
                self.guard.write_byte(
                    addr, value, action="set_keyboard_backlight"
                )
            trigger_raw = self.guard._safe_read(ADDR_TRIGGER_BYTE) or 0
            trigger_new = (trigger_raw | KEYBOARD_TRIGGER_RGB_MASK) & 0xFF
            self.guard.write_byte(
                ADDR_TRIGGER_BYTE, trigger_new, action="set_keyboard_backlight"
            )
            actual = self.bus.read_byte(ADDR_SINGLEKBL_ENABLE)
            return {
                "enabled": enabled,
                "brightness": brightness,
                "register_0x078C": actual,
                "rgb_levels": {"r": levels[0], "g": levels[1], "b": levels[2]},
            }

