"""NVML 只读 GPU 遥测（纯 ctypes，失败时优雅降级）。"""

from __future__ import annotations

import ctypes
from typing import Any


DEFAULT_NVML_PATH = r"C:\Windows\System32\nvml.dll"


class NvmlUtilization(ctypes.Structure):
    _fields_ = [("gpu", ctypes.c_uint), ("memory", ctypes.c_uint)]


class NvmlMemory(ctypes.Structure):
    _fields_ = [
        ("total", ctypes.c_ulonglong),
        ("free", ctypes.c_ulonglong),
        ("used", ctypes.c_ulonglong),
    ]


class NvmlError(RuntimeError):
    """NVML 返回非 0 状态或调用失败。"""


class NvmlReader:
    """读取单块 NVIDIA GPU 的只读遥测；任何失败都不向调用方抛异常。"""

    NVML_SUCCESS = 0
    NVML_TEMPERATURE_GPU = 0
    NVML_CLOCK_GRAPHICS = 0

    def __init__(
        self,
        path: str | None = None,
        *,
        library: Any | None = None,
        device_index: int | None = None,
    ) -> None:
        self.path = path or DEFAULT_NVML_PATH
        self._lib: Any | None = library
        self._initialized = False
        self._shutdown_bound = False
        self._handle: ctypes.c_void_p | None = None
        self._device_name: str | None = None
        self._last_error: str | None = None
        self._funcs: dict[str, Any] = {}
        try:
            if self._lib is None:
                loader = getattr(ctypes, "WinDLL", ctypes.CDLL)
                self._lib = loader(self.path)
            self._configure()
            self._initialize(device_index=device_index)
        except Exception as exc:  # 优雅降级
            self._last_error = self._format_error(exc)
            self._initialized = False
            self._handle = None

    # ------------------------------------------------------------------
    @property
    def available(self) -> bool:
        return bool(
            self._initialized
            and self._handle is not None
            and self._last_error is None
        )

    @property
    def error(self) -> str | None:
        return self._last_error

    @property
    def device_name(self) -> str | None:
        return self._device_name

    @staticmethod
    def _format_error(exc: Exception) -> str:
        return str(exc) or exc.__class__.__name__

    def _bind(self, *names: str, argtypes=None, restype=ctypes.c_int, optional=False):
        assert self._lib is not None
        fn = None
        selected_name = None
        for name in names:
            try:
                fn = getattr(self._lib, name)
                selected_name = name
                break
            except AttributeError:
                continue
        if fn is None:
            if optional:
                return None
            raise NvmlError(f"nvml 缺少入口: {'/'.join(names)}")
        # 真实 ctypes 函数可设原型；测试替身（Python 方法）跳过即可。
        if argtypes is not None:
            try:
                fn.argtypes = argtypes
                fn.restype = restype
            except (AttributeError, TypeError):
                pass
        assert selected_name is not None
        self._funcs[names[0]] = fn
        return fn

    def _configure(self) -> None:
        self._bind("nvmlInit_v2", "nvmlInit", argtypes=[], restype=ctypes.c_int)
        self._bind("nvmlShutdown", argtypes=[], restype=ctypes.c_int, optional=True)
        self._bind(
            "nvmlDeviceGetCount_v2",
            "nvmlDeviceGetCount",
            argtypes=[ctypes.POINTER(ctypes.c_uint)],
        )
        self._bind(
            "nvmlDeviceGetHandleByIndex_v2",
            "nvmlDeviceGetHandleByIndex",
            argtypes=[ctypes.c_uint, ctypes.POINTER(ctypes.c_void_p)],
        )
        self._bind(
            "nvmlDeviceGetName",
            argtypes=[ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint],
        )
        self._bind(
            "nvmlDeviceGetTemperature",
            argtypes=[
                ctypes.c_void_p,
                ctypes.c_uint,
                ctypes.POINTER(ctypes.c_uint),
            ],
        )
        self._bind(
            "nvmlDeviceGetPowerUsage",
            argtypes=[ctypes.c_void_p, ctypes.POINTER(ctypes.c_uint)],
        )
        self._bind(
            "nvmlDeviceGetUtilizationRates",
            argtypes=[ctypes.c_void_p, ctypes.POINTER(NvmlUtilization)],
        )
        self._bind(
            "nvmlDeviceGetMemoryInfo",
            argtypes=[ctypes.c_void_p, ctypes.POINTER(NvmlMemory)],
        )
        self._bind(
            "nvmlDeviceGetClockInfo",
            argtypes=[
                ctypes.c_void_p,
                ctypes.c_uint,
                ctypes.POINTER(ctypes.c_uint),
            ],
        )
        self._bind(
            "nvmlErrorString",
            argtypes=[ctypes.c_int],
            restype=ctypes.c_char_p,
            optional=True,
        )

    def _error_string(self, code: int) -> str:
        fn = self._funcs.get("nvmlErrorString")
        if fn is None:
            return f"nvml error {code}"
        try:
            raw = fn(code)
            if isinstance(raw, bytes):
                return raw.decode("utf-8", errors="replace")
            if isinstance(raw, str):
                return raw
            if isinstance(raw, ctypes.Array):
                return bytes(raw).split(b"\x00", 1)[0].decode(
                    "utf-8", errors="replace"
                )
        except Exception:
            pass
        return f"nvml error {code}"

    def _check(self, code: Any, operation: str) -> None:
        if int(code) != self.NVML_SUCCESS:
            raise NvmlError(f"{operation} 失败: {self._error_string(int(code))} ({code})")

    def _read_name(self, handle: ctypes.c_void_p) -> str:
        buf = ctypes.create_string_buffer(128)
        self._check(
            self._funcs["nvmlDeviceGetName"](handle, buf, len(buf)),
            "nvmlDeviceGetName",
        )
        raw = bytes(buf.value)
        return raw.decode("utf-8", errors="replace").strip() or "NVIDIA GPU"

    def _initialize(self, device_index: int | None = None) -> None:
        self._check(self._funcs["nvmlInit_v2"](), "nvmlInit")
        self._initialized = True
        self._shutdown_bound = "nvmlShutdown" in self._funcs
        count = ctypes.c_uint(0)
        self._check(
            self._funcs["nvmlDeviceGetCount_v2"](ctypes.byref(count)),
            "nvmlDeviceGetCount",
        )
        candidates: list[tuple[int, ctypes.c_void_p, str]] = []
        for idx in range(int(count.value)):
            handle = ctypes.c_void_p()
            rc = self._funcs["nvmlDeviceGetHandleByIndex_v2"](
                idx, ctypes.byref(handle)
            )
            if int(rc) != self.NVML_SUCCESS:
                continue
            try:
                name = self._read_name(handle)
            except Exception:
                name = f"NVIDIA GPU {idx}"
            candidates.append((idx, handle, name))
        if device_index is not None:
            chosen = next((c for c in candidates if c[0] == device_index), None)
        else:
            chosen = next(
                (c for c in candidates if "RTX 4060" in c[2].upper()), None
            ) or next((c for c in candidates if "NVIDIA" in c[2].upper()), None)
            if chosen is None and candidates:
                chosen = candidates[0]
        if chosen is None:
            raise NvmlError("未发现可用的 NVIDIA GPU 设备")
        _, self._handle, self._device_name = chosen
        self._last_error = None

    # ------------------------------------------------------------------
    def unavailable_report(self, error: str | None = None) -> dict[str, Any]:
        return {
            "available": False,
            "error": error or self._last_error or "NVML 不可用",
            "name": self._device_name,
            "temperature_c": None,
            "power_w": None,
            "power_mw": None,
            "utilization_gpu_pct": None,
            "utilization_memory_pct": None,
            "memory_used_mb": None,
            "memory_total_mb": None,
            "memory_free_mb": None,
            "core_clock_mhz": None,
        }

    def read(self) -> dict[str, Any]:
        # 仅用初始化状态/句柄判断；即使上次读失败（如独显 D3Cold），
        # 后续轮询仍必须重新尝试，唤醒成功后自动恢复 available=True。
        if not self._initialized or self._handle is None:
            return self.unavailable_report()
        try:
            handle = self._handle
            temp = ctypes.c_uint(0)
            self._check(
                self._funcs["nvmlDeviceGetTemperature"](
                    handle, self.NVML_TEMPERATURE_GPU, ctypes.byref(temp)
                ),
                "nvmlDeviceGetTemperature",
            )
            power_mw = ctypes.c_uint(0)
            self._check(
                self._funcs["nvmlDeviceGetPowerUsage"](
                    handle, ctypes.byref(power_mw)
                ),
                "nvmlDeviceGetPowerUsage",
            )
            util = NvmlUtilization()
            self._check(
                self._funcs["nvmlDeviceGetUtilizationRates"](
                    handle, ctypes.byref(util)
                ),
                "nvmlDeviceGetUtilizationRates",
            )
            mem = NvmlMemory()
            self._check(
                self._funcs["nvmlDeviceGetMemoryInfo"](handle, ctypes.byref(mem)),
                "nvmlDeviceGetMemoryInfo",
            )
            clock = ctypes.c_uint(0)
            self._check(
                self._funcs["nvmlDeviceGetClockInfo"](
                    handle, self.NVML_CLOCK_GRAPHICS, ctypes.byref(clock)
                ),
                "nvmlDeviceGetClockInfo",
            )
            mib = 1024.0 * 1024.0
            self._last_error = None
            return {
                "available": True,
                "error": None,
                "name": self._device_name or "NVIDIA GPU",
                "temperature_c": int(temp.value),
                "power_w": round(int(power_mw.value) / 1000.0, 2),
                "power_mw": int(power_mw.value),
                "utilization_gpu_pct": int(util.gpu),
                "utilization_memory_pct": int(util.memory),
                "memory_used_mb": round(int(mem.used) / mib, 1),
                "memory_total_mb": round(int(mem.total) / mib, 1),
                "memory_free_mb": round(int(mem.free) / mib, 1),
                "core_clock_mhz": int(clock.value),
            }
        except Exception as exc:
            message = self._format_error(exc)
            self._last_error = message
            return self.unavailable_report(message)

    def close(self) -> None:
        if self._initialized and self._shutdown_bound:
            fn = self._funcs.get("nvmlShutdown")
            if fn is not None:
                try:
                    fn()
                except Exception:
                    pass
        self._initialized = False
        self._handle = None

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()
