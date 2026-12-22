"""Windows 系统遥测与原厂冲突进程检测（纯 ctypes，零第三方依赖）。"""

from __future__ import annotations

import ctypes
from ctypes import wintypes
import os
import sys
import threading
from typing import Callable, Iterable

OEM_CONFLICT_PROCESS_NAMES = (
    "GCUService.exe",
    "GamingCenter3_Cross.exe",
    "GCUBridge.exe",
)


class FILETIME(ctypes.Structure):
    _fields_ = [
        ("dwLowDateTime", wintypes.DWORD),
        ("dwHighDateTime", wintypes.DWORD),
    ]


class MEMORYSTATUSEX(ctypes.Structure):
    _fields_ = [
        ("dwLength", wintypes.DWORD),
        ("dwMemoryLoad", wintypes.DWORD),
        ("ullTotalPhys", ctypes.c_ulonglong),
        ("ullAvailPhys", ctypes.c_ulonglong),
        ("ullTotalPageFile", ctypes.c_ulonglong),
        ("ullAvailPageFile", ctypes.c_ulonglong),
        ("ullTotalVirtual", ctypes.c_ulonglong),
        ("ullAvailVirtual", ctypes.c_ulonglong),
        ("ullAvailExtendedVirtual", ctypes.c_ulonglong),
    ]


class SYSTEM_POWER_STATUS(ctypes.Structure):
    _fields_ = [
        ("ACLineStatus", wintypes.BYTE),
        ("BatteryFlag", wintypes.BYTE),
        ("BatteryLifePercent", wintypes.BYTE),
        ("SystemStatusFlag", wintypes.BYTE),
        ("BatteryLifeTime", wintypes.DWORD),
        ("BatteryFullLifeTime", wintypes.DWORD),
    ]


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [
        ("dwSize", wintypes.DWORD),
        ("cntUsage", wintypes.DWORD),
        ("th32ProcessID", wintypes.DWORD),
        ("th32DefaultHeapID", ctypes.c_size_t),
        ("th32ModuleID", wintypes.DWORD),
        ("cntThreads", wintypes.DWORD),
        ("th32ParentProcessID", wintypes.DWORD),
        ("pcPriClassBase", wintypes.LONG),
        ("dwFlags", wintypes.DWORD),
        ("szExeFile", wintypes.WCHAR * 260),
    ]


def _filetime_to_int(ft: FILETIME) -> int:
    return (int(ft.dwHighDateTime) << 32) | int(ft.dwLowDateTime)


class SystemReader:
    """Windows CPU / 内存 / 供电读取与原厂进程名扫描。"""

    TH32CS_SNAPPROCESS = 0x00000002
    INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value

    def __init__(
        self,
        *,
        process_lister: Callable[[], Iterable[str]] | None = None,
    ) -> None:
        self._process_lister = process_lister
        self._prev_cpu_times: tuple[int, int, int] | None = None
        self._cpu_lock = threading.Lock()
        self._k32 = None
        if sys.platform == "win32":
            try:
                self._k32 = ctypes.WinDLL("kernel32", use_last_error=True)
                self._configure_kernel32(self._k32)
            except Exception:
                self._k32 = None

    @staticmethod
    def _configure_kernel32(k32) -> None:
        k32.GetSystemTimes.argtypes = [
            ctypes.POINTER(FILETIME),
            ctypes.POINTER(FILETIME),
            ctypes.POINTER(FILETIME),
        ]
        k32.GetSystemTimes.restype = wintypes.BOOL
        k32.GetSystemPowerStatus.argtypes = [ctypes.POINTER(SYSTEM_POWER_STATUS)]
        k32.GetSystemPowerStatus.restype = wintypes.BOOL
        k32.GlobalMemoryStatusEx.argtypes = [ctypes.POINTER(MEMORYSTATUSEX)]
        k32.GlobalMemoryStatusEx.restype = wintypes.BOOL
        k32.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
        k32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
        k32.Process32FirstW.argtypes = [
            wintypes.HANDLE,
            ctypes.POINTER(PROCESSENTRY32W),
        ]
        k32.Process32FirstW.restype = wintypes.BOOL
        k32.Process32NextW.argtypes = [
            wintypes.HANDLE,
            ctypes.POINTER(PROCESSENTRY32W),
        ]
        k32.Process32NextW.restype = wintypes.BOOL
        k32.CloseHandle.argtypes = [wintypes.HANDLE]
        k32.CloseHandle.restype = wintypes.BOOL

    @property
    def logical_cpus(self) -> int:
        return int(os.cpu_count() or 0)

    # ------------------------------------------------------------------
    # CPU
    # ------------------------------------------------------------------
    def read_cpu_times(self) -> tuple[int, int, int]:
        if self._k32 is None:
            return (0, 0, 0)
        idle = FILETIME()
        kernel = FILETIME()
        user = FILETIME()
        ok = self._k32.GetSystemTimes(
            ctypes.byref(idle), ctypes.byref(kernel), ctypes.byref(user)
        )
        if not ok:
            return (0, 0, 0)
        return (
            _filetime_to_int(idle),
            _filetime_to_int(kernel),
            _filetime_to_int(user),
        )

    def cpu_usage(self) -> float:
        """基于 GetSystemTimes 差分计算总 CPU 利用率；首次调用返回 0.0。"""

        with self._cpu_lock:
            sample = self.read_cpu_times()
            previous = self._prev_cpu_times
            self._prev_cpu_times = sample
            if previous is None:
                return 0.0
            d_idle = sample[0] - previous[0]
            d_kernel = sample[1] - previous[1]
            d_user = sample[2] - previous[2]
            if d_idle < 0 or d_kernel < 0 or d_user < 0:
                return 0.0
            # kernel 时间包含 idle，因此总时间 = delta(kernel + user)。
            total = d_kernel + d_user
            if total <= 0:
                return 0.0
            usage = 100.0 * (1.0 - (d_idle / total))
            return round(max(0.0, min(100.0, usage)), 2)

    # ------------------------------------------------------------------
    # 内存
    # ------------------------------------------------------------------
    def memory_info(self) -> dict[str, float | int | None]:
        status = MEMORYSTATUSEX()
        status.dwLength = ctypes.sizeof(MEMORYSTATUSEX)
        if self._k32 is None or not self._k32.GlobalMemoryStatusEx(
            ctypes.byref(status)
        ):
            return {
                "total_mb": None,
                "used_mb": None,
                "available_mb": None,
                "percent": None,
            }
        total = int(status.ullTotalPhys)
        available = int(status.ullAvailPhys)
        used = max(0, total - available)
        mib = 1024.0 * 1024.0
        percent = round((used / total) * 100.0, 1) if total else 0.0
        return {
            "total_mb": round(total / mib, 1),
            "used_mb": round(used / mib, 1),
            "available_mb": round(available / mib, 1),
            "percent": percent,
        }

    # ------------------------------------------------------------------
    # 供电 / 电池
    # ------------------------------------------------------------------
    def power_status(self) -> dict[str, object]:
        status = SYSTEM_POWER_STATUS()
        ok = False
        if self._k32 is not None:
            try:
                ok = bool(self._k32.GetSystemPowerStatus(ctypes.byref(status)))
            except Exception:
                ok = False
        if not ok:
            return {
                "ac_online": None,
                "battery_flag": None,
                "charging": None,
                "battery_life_percent_windows": None,
                "battery_life_time_s": None,
            }
        ac_raw = int(status.ACLineStatus)
        flag_raw = int(status.BatteryFlag)
        return {
            "ac_online": True if ac_raw == 1 else False if ac_raw == 0 else None,
            "battery_flag": flag_raw,
            "charging": bool(flag_raw & 0x08) if flag_raw != 255 else None,
            "battery_life_percent_windows": (
                int(status.BatteryLifePercent)
                if int(status.BatteryLifePercent) <= 100
                else None
            ),
            "battery_life_time_s": (
                int(status.BatteryLifeTime)
                if int(status.BatteryLifeTime) != 0xFFFFFFFF
                else None
            ),
        }

    def battery_status(self, ec_percent: int | None = None) -> dict[str, object]:
        power = self.power_status()
        percent: int | None = None
        source: str | None = None
        if (
            isinstance(ec_percent, int)
            and not isinstance(ec_percent, bool)
            and 0 <= ec_percent <= 100
        ):
            percent = ec_percent
            source = "ec:0x04AB"
        else:
            win_pct = power.get("battery_life_percent_windows")
            if isinstance(win_pct, int) and 0 <= win_pct <= 100:
                percent = win_pct
                source = "GetSystemPowerStatus"
        return {
            "percent": percent,
            "source": source,
            "ac_online": power.get("ac_online"),
            "charging": power.get("charging"),
            "battery_flag": power.get("battery_flag"),
            "battery_life_time_s": power.get("battery_life_time_s"),
        }

    # ------------------------------------------------------------------
    # 原厂进程冲突检测
    # ------------------------------------------------------------------
    def iter_process_names(self) -> list[str]:
        if self._process_lister is not None:
            try:
                return [str(name) for name in self._process_lister()]
            except Exception:
                return []
        if self._k32 is None:
            return []
        names: list[str] = []
        snapshot = None
        try:
            snapshot = self._k32.CreateToolhelp32Snapshot(
                self.TH32CS_SNAPPROCESS, 0
            )
            try:
                snapshot_value = int(snapshot)
            except (TypeError, ValueError):
                snapshot_value = 0
            if snapshot_value in (0, self.INVALID_HANDLE_VALUE):
                return []
            entry = PROCESSENTRY32W()
            entry.dwSize = ctypes.sizeof(PROCESSENTRY32W)
            ok = self._k32.Process32FirstW(snapshot, ctypes.byref(entry))
            while ok:
                name = str(entry.szExeFile)
                if name:
                    names.append(name)
                ok = self._k32.Process32NextW(snapshot, ctypes.byref(entry))
        except Exception:
            return names
        finally:
            if snapshot is not None:
                try:
                    value = int(snapshot)
                except (TypeError, ValueError):
                    value = 0
                if value not in (0, self.INVALID_HANDLE_VALUE):
                    try:
                        self._k32.CloseHandle(snapshot)
                    except Exception:
                        pass
        return names

    def detect_conflicts(
        self, names: Iterable[str] = OEM_CONFLICT_PROCESS_NAMES
    ) -> list[str]:
        running = self.iter_process_names()
        running_lower = {name.casefold() for name in running}
        conflicts: list[str] = []
        for canonical in names:
            if canonical.casefold() in running_lower and canonical not in conflicts:
                conflicts.append(canonical)
        return conflicts

