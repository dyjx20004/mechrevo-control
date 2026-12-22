"""Mock 单测夹具：假时钟、假内核、假 NVML 与假系统读取器。"""

from __future__ import annotations

import ctypes
import struct
import threading
from typing import Any

from prototype.hw import ec_bus
from prototype.hw.ec_bus import MockEcBus


class FakeClock:
    """逻辑时钟：sleep 推进时间并记录，不真实等待。"""

    def __init__(self, start: float = 0.0) -> None:
        self._now = float(start)
        self.sleep_calls: list[float] = []
        self._lock = threading.Lock()

    def time(self) -> float:
        with self._lock:
            return self._now

    def sleep(self, seconds: float) -> None:
        with self._lock:
            self.sleep_calls.append(float(seconds))
            self._now += float(seconds)

    def advance(self, seconds: float) -> None:
        with self._lock:
            self._now += float(seconds)


def make_mock_bus(
    registers: dict[int, int] | None = None,
    *,
    clock: FakeClock | None = None,
    enforce_whitelist: bool = False,
) -> tuple[MockEcBus, FakeClock]:
    ec_bus._reset_bus_timing_for_tests()
    clk = clock if clock is not None else FakeClock()
    bus = MockEcBus(
        registers,
        clock=clk.time,
        sleeper=clk.sleep,
        enforce_whitelist=enforce_whitelist,
    )
    return bus, clk


class FakeNvmlReader:
    def __init__(
        self,
        *,
        available: bool = True,
        name: str = "NVIDIA GeForce RTX 4060 Laptop GPU",
        temperature_c: int = 52,
        power_w: float = 18.5,
        utilization_gpu_pct: int = 12,
        utilization_memory_pct: int = 3,
        memory_used_mb: float = 512.0,
        memory_total_mb: float = 8188.0,
        core_clock_mhz: int = 900,
        error: str | None = None,
    ) -> None:
        self._available = available
        self._report = {
            "available": available,
            "error": error if not available else None,
            "name": name if available else None,
            "temperature_c": temperature_c if available else None,
            "power_w": power_w if available else None,
            "power_mw": int(power_w * 1000) if available else None,
            "utilization_gpu_pct": utilization_gpu_pct if available else None,
            "utilization_memory_pct": utilization_memory_pct if available else None,
            "memory_used_mb": memory_used_mb if available else None,
            "memory_total_mb": memory_total_mb if available else None,
            "memory_free_mb": (
                memory_total_mb - memory_used_mb if available else None
            ),
            "core_clock_mhz": core_clock_mhz if available else None,
        }
        self.closed = False

    @property
    def available(self) -> bool:
        return self._available

    @property
    def error(self) -> str | None:
        return self._report["error"]

    def read(self) -> dict[str, Any]:
        return dict(self._report)

    def close(self) -> None:
        self.closed = True


class FakeSystemReader:
    def __init__(
        self,
        *,
        cpu_usage: float = 23.5,
        logical_cpus: int = 16,
        memory: dict[str, Any] | None = None,
        conflicts: list[str] | None = None,
        ac_online: bool = True,
    ) -> None:
        self.cpu_usage_value = cpu_usage
        self.logical_cpus = logical_cpus
        self.memory = memory or {
            "total_mb": 16384.0,
            "used_mb": 8000.0,
            "available_mb": 8384.0,
            "percent": 48.8,
        }
        self.conflicts = list(conflicts or [])
        self.ac_online = ac_online

    def cpu_usage(self) -> float:
        return self.cpu_usage_value

    def memory_info(self) -> dict[str, Any]:
        return dict(self.memory)

    def battery_status(self, ec_percent: int | None = None) -> dict[str, Any]:
        percent = (
            ec_percent if isinstance(ec_percent, int) and 0 <= ec_percent <= 100 else 88
        )
        return {
            "percent": percent,
            "source": "ec:0x04AB",
            "ac_online": self.ac_online,
            "charging": False,
            "battery_flag": 1,
            "battery_life_time_s": None,
        }

    def power_status(self) -> dict[str, Any]:
        return {
            "ac_online": self.ac_online,
            "battery_flag": 1,
            "charging": False,
            "battery_life_percent_windows": 88,
            "battery_life_time_s": None,
        }

    def detect_conflicts(self) -> list[str]:
        return list(self.conflicts)

    def iter_process_names(self) -> list[str]:
        return list(self.conflicts)


class FakeKernel32:
    """只用于测试 AcpiEcBus 的 ctypes 调用编排与只读硬拦截，不接触真实驱动。"""

    def __init__(
        self,
        *,
        fail_open: bool = False,
        mirror: dict[int, int] | None = None,
    ) -> None:
        self.fail_open = fail_open
        self.last_error = 0
        self.mirror = dict(mirror or {})
        self.create_calls: list[dict[str, Any]] = []
        self.ioctl_calls: list[tuple[int, bytes]] = []
        self.closed_handles: list[Any] = []
        self._next_handle = 100

    def CreateFileW(
        self,
        path,
        access,
        share,
        security,
        creation,
        attributes,
        template,
    ):
        self.create_calls.append(
            {
                "path": path,
                "access": access,
                "share": share,
                "creation": creation,
                "attributes": attributes,
            }
        )
        if self.fail_open:
            self.last_error = 2
            return 0
        self._next_handle += 1
        return self._next_handle

    def DeviceIoControl(
        self,
        handle,
        code,
        in_buf,
        in_size,
        out_buf,
        out_size,
        returned_ref,
        overlapped,
    ):
        raw = ctypes.string_at(in_buf, int(in_size)) if in_size else b""
        self.ioctl_calls.append((int(code), raw))
        if int(code) == 0x9C40A488:
            addr = struct.unpack("<i", raw)[0]
            value = int(self.mirror.get(addr, 0))
            ctypes.memmove(out_buf, struct.pack("<i", value), 4)
        elif int(code) == 0x9C40A48C:
            addr, value = struct.unpack("<ii", raw)
            self.mirror[addr] = value & 0xFF
            ctypes.memmove(out_buf, struct.pack("<i", 0), 4)
        else:
            return 0
        try:
            returned_ref._obj.value = int(out_size)
        except Exception:
            pass
        return 1

    def CloseHandle(self, handle):
        self.closed_handles.append(handle)
        return 1

