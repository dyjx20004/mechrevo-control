"""EC 总线访问层：真实 ACPIDriver（默认软件只读护栏）与 MockEcBus。

安全约束（同时适用于真实与 Mock 总线）：
- 进程内所有总线实例共用同一把全局互斥锁；
- 任意两次底层访问之间至少间隔 10 ms（持有锁完成节流）；
- 驱动要求以 GENERIC_READ|GENERIC_WRITE 打开才能执行 EC IOCTL（仅
  GENERIC_READ 时本机实测 DeviceIoControl 返回 WinError=5）；即使句柄具备
  读写访问，write_byte 在 allow_write=False 时仍于任何 DeviceIoControl
  调用之前直接抛出 EcWriteDisabledError，绝不发出写 IOCTL；
- 真实总线还强制写入白名单（纵深防御，控制器/护栏之外再加一层）。
"""

from __future__ import annotations

import ctypes
from ctypes import wintypes
import struct
import threading
import time
from typing import Callable, Iterable, Mapping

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
    ADDR_FAN_TABLE_CTRL,
    ADDR_FAN_TABLE_STATUS1,
    ADDR_FAN_TABLE_STATUS2,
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
    DEFAULT_FAN_TABLES,
    DRIVER_PATH,
    EC_MIN_INTERVAL_S,
    FAN_TABLE_DEFAULT_ID_TO_MODE,
    FAN_TABLE_MAGIC1,
    FAN_TABLE_MAGIC2,
    FAN_TABLE_SLOTS,
    FAN_UNUSED_TEMP,
    IOCTL_EC_READ,
    IOCTL_EC_WRITE,
    PROJECT_ID_GM5HG0A,
    RAMFAN1P5_ENABLE_MASK,
    RAMFAN1P5_SUPPORT_MASK,
    WRITABLE_REGISTERS,
    duty_percent_to_raw,
)


class EcBusError(RuntimeError):
    """EC 总线基类异常。"""


class EcAccessError(EcBusError):
    """驱动未打开或 DeviceIoControl 失败。"""


class EcWriteDisabledError(EcBusError):
    """真实总线未显式启用 allow_write，写请求在 ioctl 前被拒绝。"""


class EcRegisterNotAllowed(EcBusError):
    """地址不在已验证写入白名单内。"""


# 进程内全局互斥锁与全局节流时间戳；所有 AcpiEcBus / MockEcBus 共享。
EC_GLOBAL_LOCK = threading.Lock()
_last_io_done: float | None = None

Clock = Callable[[], float]
Sleeper = Callable[[float], None]


def _reset_bus_timing_for_tests() -> None:
    """仅供单测在每个用例 setUp 时重置全局节流时间戳。"""

    global _last_io_done
    _last_io_done = None


class _SerializedEcBus:
    mode_name = "unknown"
    driver_ok = False
    allow_write = False

    def __init__(
        self,
        *,
        min_interval: float = EC_MIN_INTERVAL_S,
        clock: Clock | None = None,
        sleeper: Sleeper | None = None,
    ) -> None:
        if min_interval < EC_MIN_INTERVAL_S:
            raise ValueError("min_interval 不得低于 10ms 安全下限")
        self.min_interval = float(min_interval)
        self._clock = clock if clock is not None else time.monotonic
        self._sleeper = sleeper if sleeper is not None else time.sleep

    @property
    def is_mock(self) -> bool:
        return False

    @property
    def write_capable(self) -> bool:
        return bool(self.allow_write)

    def _pace_before(self) -> None:
        global _last_io_done
        if _last_io_done is not None:
            wait = (_last_io_done + self.min_interval) - self._clock()
            if wait > 0:
                self._sleeper(wait)

    def _pace_after(self) -> None:
        global _last_io_done
        _last_io_done = self._clock()
        # 持锁睡满最小间隔，保证即使下一次访问来自另一实例也不能紧贴。
        self._sleeper(self.min_interval)

    def _read_locked(self, addr: int) -> int:
        raise NotImplementedError

    def _write_locked(self, addr: int, value: int) -> int:
        raise NotImplementedError

    @staticmethod
    def _validate_addr(addr: int) -> None:
        if isinstance(addr, bool) or not isinstance(addr, int) or not 0 <= addr <= 0xFFFF:
            raise ValueError("EC 地址必须是 0..0xFFFF 的整数")

    @staticmethod
    def _validate_value(value: int) -> None:
        if isinstance(value, bool) or not isinstance(value, int) or not 0 <= value <= 0xFF:
            raise ValueError("EC 写入值必须是 0..255 的整数")

    def read_byte(self, addr: int) -> int:
        self._validate_addr(addr)
        with EC_GLOBAL_LOCK:
            self._pace_before()
            try:
                return int(self._read_locked(addr)) & 0xFF
            finally:
                self._pace_after()

    def write_byte(self, addr: int, value: int) -> int:
        self._validate_addr(addr)
        self._validate_value(value)
        if not self.allow_write:
            raise EcWriteDisabledError("总线未启用写入（allow_write=False）")
        with EC_GLOBAL_LOCK:
            self._pace_before()
            try:
                return int(self._write_locked(addr, value)) & 0xFF
            finally:
                self._pace_after()

    def read_block(self, addrs: Iterable[int]) -> dict[int, int]:
        """在同一个全局锁临界区中按给定顺序读取多个字节。

        每个字节之间仍严格执行 >= 10ms 节流，但其它线程不能插进该块内部。
        """

        addr_list = list(addrs)
        for addr in addr_list:
            self._validate_addr(addr)
        out: dict[int, int] = {}
        with EC_GLOBAL_LOCK:
            for addr in addr_list:
                self._pace_before()
                try:
                    out[addr] = int(self._read_locked(addr)) & 0xFF
                finally:
                    self._pace_after()
        return out

    def close(self) -> None:
        return None

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()


class AcpiEcBus(_SerializedEcBus):
    """通过 kernel32 CreateFileW / DeviceIoControl 直连 ``\\\\.\\ACPIDriver``。"""

    mode_name = "live"

    GENERIC_READ = 0x80000000
    GENERIC_WRITE = 0x40000000
    FILE_SHARE_READ = 0x00000001
    FILE_SHARE_WRITE = 0x00000002
    OPEN_EXISTING = 3
    FILE_ATTRIBUTE_NORMAL = 0x80
    INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value

    def __init__(
        self,
        path: str = DRIVER_PATH,
        *,
        allow_write: bool = False,
        auto_open: bool = True,
        min_interval: float = EC_MIN_INTERVAL_S,
        clock: Clock | None = None,
        sleeper: Sleeper | None = None,
        kernel32=None,
    ) -> None:
        super().__init__(min_interval=min_interval, clock=clock, sleeper=sleeper)
        self.path = path
        self.allow_write = bool(allow_write)
        self._handle = None
        self.open_error: str | None = None
        self._k32 = kernel32 if kernel32 is not None else self._load_kernel32()
        if auto_open:
            self.open()

    @staticmethod
    def _load_kernel32():
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        k32.CreateFileW.argtypes = [
            wintypes.LPCWSTR,
            wintypes.DWORD,
            wintypes.DWORD,
            wintypes.LPVOID,
            wintypes.DWORD,
            wintypes.DWORD,
            wintypes.HANDLE,
        ]
        k32.CreateFileW.restype = wintypes.HANDLE
        k32.DeviceIoControl.argtypes = [
            wintypes.HANDLE,
            wintypes.DWORD,
            wintypes.LPVOID,
            wintypes.DWORD,
            wintypes.LPVOID,
            wintypes.DWORD,
            ctypes.POINTER(wintypes.DWORD),
            wintypes.LPVOID,
        ]
        k32.DeviceIoControl.restype = wintypes.BOOL
        k32.CloseHandle.argtypes = [wintypes.HANDLE]
        k32.CloseHandle.restype = wintypes.BOOL
        return k32

    @classmethod
    def _is_valid_handle(cls, handle) -> bool:
        if handle is None:
            return False
        try:
            value = int(handle)
        except (TypeError, ValueError):
            return False
        return value not in (0, cls.INVALID_HANDLE_VALUE)

    @property
    def driver_ok(self) -> bool:
        return self._is_valid_handle(self._handle)

    def _last_error_text(self, prefix: str) -> str:
        code = getattr(self._k32, "last_error", None)
        if code is None:
            try:
                code = ctypes.get_last_error()
            except Exception:
                code = None
        return f"{prefix} (winerror={code})" if code is not None else prefix

    def open(self) -> bool:
        if self.driver_ok:
            return True
        # 本机 UWACPIDriver 即使只读 EC 也要求 RW 打开权限；写保护由
        # allow_write=False + write_byte 的 ioctl 前硬拦截实现。
        access = self.GENERIC_READ | self.GENERIC_WRITE
        try:
            handle = self._k32.CreateFileW(
                self.path,
                access,
                self.FILE_SHARE_READ | self.FILE_SHARE_WRITE,
                None,
                self.OPEN_EXISTING,
                0,
                None,
            )
        except Exception as exc:  # pragma: no cover - host defensive
            self._handle = None
            self.open_error = f"CreateFileW 调用异常: {exc}"
            return False
        if not self._is_valid_handle(handle):
            self._handle = None
            self.open_error = self._last_error_text(
                f"无法打开 {self.path}（可尝试确认 UWACPIDriver 服务运行）"
            )
            return False
        self._handle = handle
        self.open_error = None
        return True

    def close(self) -> None:
        handle = self._handle
        self._handle = None
        if self._is_valid_handle(handle):
            try:
                self._k32.CloseHandle(handle)
            except Exception:
                pass

    def _read_locked(self, addr: int) -> int:
        if not self.driver_ok:
            raise EcAccessError(self.open_error or "ACPIDriver 尚未打开")
        in_buf = ctypes.create_string_buffer(struct.pack("<i", addr), 4)
        out_buf = ctypes.create_string_buffer(4)
        returned = wintypes.DWORD(0)
        ok = self._k32.DeviceIoControl(
            self._handle,
            IOCTL_EC_READ,
            in_buf,
            4,
            out_buf,
            4,
            ctypes.byref(returned),
            None,
        )
        if not ok:
            raise EcAccessError(self._last_error_text(f"EC 读失败 addr=0x{addr:04X}"))
        value = struct.unpack("<i", out_buf.raw)[0]
        return value & 0xFF

    def _write_locked(self, addr: int, value: int) -> int:
        if not self.driver_ok:
            raise EcAccessError(self.open_error or "ACPIDriver 尚未打开")
        in_buf = ctypes.create_string_buffer(struct.pack("<ii", addr, value), 8)
        out_buf = ctypes.create_string_buffer(4)
        returned = wintypes.DWORD(0)
        ok = self._k32.DeviceIoControl(
            self._handle,
            IOCTL_EC_WRITE,
            in_buf,
            8,
            out_buf,
            4,
            ctypes.byref(returned),
            None,
        )
        if not ok:
            raise EcAccessError(
                self._last_error_text(
                    f"EC 写失败 addr=0x{addr:04X} value=0x{value:02X}"
                )
            )
        return value & 0xFF

    def write_byte(self, addr: int, value: int) -> int:
        # 纵深防御：任何检查失败都不能触达 _write_locked / DeviceIoControl。
        self._validate_addr(addr)
        self._validate_value(value)
        if not self.allow_write:
            raise EcWriteDisabledError(
                "真实 EC 总线只读（allow_write=False），已在 ioctl 前拦截写入"
            )
        if addr not in WRITABLE_REGISTERS:
            raise EcRegisterNotAllowed(
                f"地址 0x{addr:04X} 不在已验证写入白名单，真实总线拒绝写入"
            )
        return super().write_byte(addr, value)


class MockEcBus(_SerializedEcBus):
    """与实机初始镜像一致的离线 Mock 总线；仅此总线可执行写入逻辑单测。"""

    mode_name = "mock"

    def __init__(
        self,
        registers: Mapping[int, int] | None = None,
        *,
        min_interval: float = EC_MIN_INTERVAL_S,
        clock: Clock | None = None,
        sleeper: Sleeper | None = None,
        enforce_whitelist: bool = False,
    ) -> None:
        super().__init__(min_interval=min_interval, clock=clock, sleeper=sleeper)
        self.allow_write = True
        self.enforce_whitelist = bool(enforce_whitelist)
        self.write_log: list[tuple[int, int]] = []
        self._reset_mode: int | None = None
        self._reset_saw_magic1 = False
        self.registers: dict[int, int] = self._default_mirror()
        if registers:
            for addr, value in registers.items():
                self.registers[int(addr)] = int(value) & 0xFF
        # 初始当前风扇表使用官方 Gaming 表（经与原厂相同的移位规则铺入 EC 镜像）。
        self._load_fan_table_to_registers(DEFAULT_FAN_TABLES["gaming"])

    @property
    def driver_ok(self) -> bool:
        return True

    @property
    def is_mock(self) -> bool:
        return True

    @staticmethod
    def _default_mirror() -> dict[int, int]:
        regs: dict[int, int] = {}
        # 基础识别 / 实机只读观测镜像
        regs[ADDR_PROJECT_ID] = PROJECT_ID_GM5HG0A
        regs[ADDR_CPU_TEMP_CANDIDATE] = 59
        regs[ADDR_GPU_TEMP_CANDIDATE] = 52
        regs[ADDR_CPU_FAN_RPM_HI] = 0x08
        regs[ADDR_CPU_FAN_RPM_LO] = 0xFA  # 0x08FA = 2298 RPM
        regs[ADDR_GPU_FAN_RPM_HI] = 0x09  # 高字节在 0x046C
        regs[ADDR_GPU_FAN_RPM_LO] = 0x41  # 低字节在 0x046B => 0x0941 = 2369 RPM
        regs[ADDR_BATTERY_RSOC] = 80
        regs[ADDR_BATTERY_TEMP] = 30
        regs[ADDR_SUPPORT_BYTE6] = RAMFAN1P5_SUPPORT_MASK
        # 模式 / 当前功耗墙 / 曲线开关 / 电池保护 / 键盘镜像
        regs[ADDR_MAFAN_CONTROL_BYTE] = 0x00  # Gaming
        regs[ADDR_CUSTOM_MODE_FLAG] = 0x00
        regs[ADDR_MYFANCCI_MODE_INDEX] = 0x00
        regs[ADDR_PL1] = 65
        regs[ADDR_PL2] = 65
        regs[ADDR_PL4] = 100
        regs[ADDR_AP_OEM_BYTE6] = 0x00
        regs[ADDR_AP_OEM_BYTE4] = 0x00
        regs[ADDR_SINGLEKBL_ENABLE] = 0x62  # A0 实机只读观测值（UNVERIFIED）
        regs[ADDR_RGB_R] = 50
        regs[ADDR_RGB_G] = 40
        regs[ADDR_RGB_B] = 40
        regs[ADDR_TRIGGER_BYTE] = 0x00
        # 官方默认表（只读参考寄存器）
        defaults = {
            "gaming": (65, 65, 100, 0),
            "office": (35, 35, 70, 0),
            "turbo": (90, 90, 100, 0),
        }
        for mode, addrs in ADDR_DEFAULT_PL_TABLES.items():
            for addr, value in zip(addrs, defaults[mode]):
                regs[addr] = value
        return regs

    def _load_fan_table_to_registers(self, table: Mapping[str, object]) -> None:
        """模拟 EC 固件按原厂布局填充 16 档表；不产生外部 write_log。"""

        cpu = table["cpu"]
        gpu = table["gpu"]
        assert isinstance(cpu, list) and isinstance(gpu, list)
        # CPU
        for i in range(FAN_TABLE_SLOTS):
            if i < FAN_TABLE_SLOTS - 1:
                self.registers[0x0F00 + i] = int(cpu[i + 1]["up_t"])
                self.registers[0x0F10 + i + 1] = int(cpu[i]["down_t"])
            else:
                self.registers[0x0F00 + i] = FAN_UNUSED_TEMP
            self.registers[0x0F20 + i] = duty_percent_to_raw(int(cpu[i]["duty"]))
        # GPU
        for i in range(FAN_TABLE_SLOTS):
            if i < FAN_TABLE_SLOTS - 1:
                self.registers[0x0F30 + i] = int(gpu[i + 1]["up_t"])
                self.registers[0x0F40 + i + 1] = int(gpu[i]["down_t"])
            else:
                self.registers[0x0F30 + i] = FAN_UNUSED_TEMP
            self.registers[0x0F50 + i] = duty_percent_to_raw(int(gpu[i]["duty"]))

    def set_register(self, addr: int, value: int) -> None:
        """测试夹具直接预置镜像，不记入 write_log，也不受节流影响。"""

        self._validate_addr(addr)
        self._validate_value(value)
        self.registers[addr] = value

    def _read_locked(self, addr: int) -> int:
        return int(self.registers.get(addr, 0)) & 0xFF

    def _write_locked(self, addr: int, value: int) -> int:
        self.registers[addr] = value
        self.write_log.append((addr, value))

        # 模拟原厂默认表刷新状态机：仅当 CTRL=mode 后依次收到 FD、C9 才生效。
        if addr == ADDR_FAN_TABLE_CTRL and value in (1, 2, 3):
            self._reset_mode = value
            self._reset_saw_magic1 = False
        elif addr == ADDR_FAN_TABLE_STATUS1 and value == FAN_TABLE_MAGIC1:
            if self._reset_mode is not None:
                self._reset_saw_magic1 = True
        elif (
            addr == ADDR_FAN_TABLE_STATUS2
            and value == FAN_TABLE_MAGIC2
            and self._reset_mode is not None
            and self._reset_saw_magic1
        ):
            mode = FAN_TABLE_DEFAULT_ID_TO_MODE.get(self._reset_mode)
            if mode in DEFAULT_FAN_TABLES:
                self._load_fan_table_to_registers(DEFAULT_FAN_TABLES[mode])
            self._reset_mode = None
            self._reset_saw_magic1 = False
        return value

    def write_byte(self, addr: int, value: int) -> int:
        self._validate_addr(addr)
        self._validate_value(value)
        if self.enforce_whitelist and addr not in WRITABLE_REGISTERS:
            raise EcRegisterNotAllowed(
                f"地址 0x{addr:04X} 不在已验证写入白名单"
            )
        return super().write_byte(addr, value)
