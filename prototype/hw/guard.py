"""安全护栏：门禁、参数/曲线校验、只读锁与 JSONL 审计。"""

from __future__ import annotations

import json
from pathlib import Path
import threading
import time
from typing import Any, Callable, Mapping, Sequence

from .ec_bus import EcBusError
from .registers import (
    ADDR_PROJECT_ID,
    BATTERY_MODES,
    FAN_HIGH_TEMP_C,
    FAN_HIGH_TEMP_MIN_DUTY,
    FAN_TABLE_SLOTS,
    FAN_UNUSED_TEMP,
    PL1_MAX_W,
    PL2_MAX_W,
    PL4_MAX_W,
    PL_MIN_W,
    PROJECT_ID_GM5HG0A,
    UNVERIFIED_WRITE_REGISTERS,
    WRITABLE_REGISTERS,
)
from .sys_reader import SystemReader

UNLOCK_CONFIRMATION = "UNLOCK_EC_WRITE"
DEFAULT_AUDIT_PATH = Path(__file__).resolve().parents[1] / "logs" / "audit.jsonl"


class GuardError(Exception):
    """带 HTTP 状态码与稳定机器错误码的护栏/校验异常。"""

    def __init__(
        self,
        code: str,
        message: str,
        status_code: int = 400,
        *,
        action: str | None = None,
    ) -> None:
        super().__init__(message)
        self.code = code
        self.message = message
        self.status_code = int(status_code)
        self.action = action

    def to_dict(self) -> dict[str, str]:
        return {"code": self.code, "message": self.message}


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def validate_power_limits(pl1: Any, pl2: Any, pl4: Any) -> tuple[int, int, int]:
    """校验 15 <= pl1 <= pl2 <= pl4 <= 100，且 pl1/pl2 <= 90。"""

    values = (pl1, pl2, pl4)
    if not all(_is_int(value) for value in values):
        raise GuardError(
            "INVALID_POWER_LIMITS", "pl1/pl2/pl4 必须全部为整数（单位 W）"
        )
    pl1_i, pl2_i, pl4_i = int(pl1), int(pl2), int(pl4)
    if not (
        PL_MIN_W <= pl1_i <= pl2_i <= pl4_i <= PL4_MAX_W
        and pl1_i <= PL1_MAX_W
        and pl2_i <= PL2_MAX_W
    ):
        raise GuardError(
            "INVALID_POWER_LIMITS",
            "功耗墙必须满足 15 <= pl1 <= pl2 <= pl4 <= 100，且 pl1 <= 90、pl2 <= 90（W）",
        )
    return pl1_i, pl2_i, pl4_i


def _curve_field(
    row: Mapping[str, Any], names: Sequence[str], index: int, label: str
) -> int:
    if not isinstance(row, Mapping):
        raise GuardError(
            "INVALID_FAN_CURVE", f"{label} 第 {index} 档必须是对象"
        )
    raw: Any = None
    found = False
    for name in names:
        if name in row:
            raw = row[name]
            found = True
            break
    if not found:
        raise GuardError(
            "INVALID_FAN_CURVE",
            f"{label} 第 {index} 档缺少字段 {names[0]}",
        )
    if not _is_int(raw):
        raise GuardError(
            "INVALID_FAN_CURVE", f"{label} 第 {index} 档 {names[0]} 必须是整数"
        )
    return int(raw)


def validate_fan_curve(
    points: Any, label: str = "CPU"
) -> list[dict[str, int]]:
    """校验 16 档 RamFan1p5 曲线并返回规范化副本。

    结构规则来自 A0 官方 JSON / GetEcFanTable / SetEcFanTable 实证：
    - 恰好 16 档，字段 up_t/down_t 0..255、duty 0..100；
    - up_t[0] == 0；尾部从首个 up_t==255 起全部 up_t/down_t==255；
    - up_t / down_t / duty 非递减；最高有效档 down_t==255；
    - 对 duty>0 的有效档，保守要求 down_t >= up_t（官方六张表均满足；
      固件内部比较方向未动态实证，不据此宣称物理迟滞方向）；
    - 高温红线：up_t >= 85°C 的有效档，以及最高有效温档，duty >= 75%。
    """

    if not isinstance(points, (list, tuple)):
        raise GuardError("INVALID_FAN_CURVE", f"{label} 曲线必须是 16 项数组")
    if len(points) != FAN_TABLE_SLOTS:
        raise GuardError(
            "INVALID_FAN_CURVE",
            f"{label} 曲线必须恰好 {FAN_TABLE_SLOTS} 档，实际 {len(points)}",
        )
    ups: list[int] = []
    downs: list[int] = []
    duties: list[int] = []
    for i, row in enumerate(points):
        up_t = _curve_field(row, ("up_t", "UpT"), i, label)
        down_t = _curve_field(row, ("down_t", "DownT"), i, label)
        duty = _curve_field(row, ("duty", "Duty"), i, label)
        if not 0 <= up_t <= FAN_UNUSED_TEMP:
            raise GuardError(
                "INVALID_FAN_CURVE",
                f"{label} 第 {i} 档 up_t 必须在 0..255",
            )
        if not 0 <= down_t <= FAN_UNUSED_TEMP:
            raise GuardError(
                "INVALID_FAN_CURVE",
                f"{label} 第 {i} 档 down_t 必须在 0..255",
            )
        if not 0 <= duty <= 100:
            raise GuardError(
                "INVALID_FAN_CURVE", f"{label} 第 {i} 档 duty 必须在 0..100"
            )
        ups.append(up_t)
        downs.append(down_t)
        duties.append(duty)

    if ups[0] != 0:
        raise GuardError("INVALID_FAN_CURVE", f"{label} 第 0 档 up_t 必须为 0")

    first_unused: int | None = None
    for i, value in enumerate(ups):
        if value == FAN_UNUSED_TEMP:
            first_unused = i
            break
    if first_unused is None:
        raise GuardError(
            "INVALID_FAN_CURVE",
            f"{label} 曲线尾部必须使用 255 标记未用槽位",
        )
    if first_unused < 1:
        raise GuardError("INVALID_FAN_CURVE", f"{label} 至少需要一个有效档位")
    for i in range(first_unused, FAN_TABLE_SLOTS):
        if ups[i] != FAN_UNUSED_TEMP or downs[i] != FAN_UNUSED_TEMP:
            raise GuardError(
                "INVALID_FAN_CURVE",
                f"{label} 第 {i} 档起为未用尾部，up_t/down_t 必须全部为 255",
            )
    for i in range(first_unused, FAN_TABLE_SLOTS):
        if duties[i] < duties[i - 1]:
            raise GuardError(
                "INVALID_FAN_CURVE",
                f"{label} 曲线 duty 必须随档位单调非递减（第 {i} 档违规）",
            )

    active = first_unused
    last_active = active - 1
    if downs[last_active] != FAN_UNUSED_TEMP:
        raise GuardError(
            "INVALID_FAN_CURVE",
            f"{label} 最高有效档 down_t 必须为 255",
        )
    for i in range(1, active):
        if ups[i] < ups[i - 1]:
            raise GuardError(
                "INVALID_FAN_CURVE",
                f"{label} 曲线 up_t 必须单调非递减（第 {i} 档违规）",
            )
        if downs[i] < downs[i - 1]:
            raise GuardError(
                "INVALID_FAN_CURVE",
                f"{label} 曲线 down_t 必须单调非递减（第 {i} 档违规）",
            )
        if duties[i] < duties[i - 1]:
            raise GuardError(
                "INVALID_FAN_CURVE",
                f"{label} 曲线 duty 必须单调非递减（第 {i} 档违规）",
            )
    for i in range(active):
        if duties[i] > 0 and downs[i] < ups[i]:
            raise GuardError(
                "INVALID_FAN_CURVE",
                f"{label} 第 {i} 档迟滞关系不合法：duty>0 时要求 down_t >= up_t",
            )
        if (ups[i] >= FAN_HIGH_TEMP_C or i == last_active) and (
            duties[i] < FAN_HIGH_TEMP_MIN_DUTY
        ):
            raise GuardError(
                "INVALID_FAN_CURVE",
                f"{label} 第 {i} 档触碰高温保底红线：达到 {FAN_HIGH_TEMP_C}°C 档位"
                f"及最高有效温档占空比必须 >= {FAN_HIGH_TEMP_MIN_DUTY}%",
            )

    return [
        {
            "id": i,
            "up_t": ups[i],
            "down_t": downs[i],
            "duty": duties[i],
        }
        for i in range(FAN_TABLE_SLOTS)
    ]


class SafetyGuard:
    """四重写门禁、只读锁与审计日志。"""

    def __init__(
        self,
        bus,
        *,
        read_only: bool = True,
        conflict_detector: Callable[[], Sequence[str]] | None = None,
        audit_path: str | Path | None = None,
        time_fn: Callable[[], float] | None = None,
    ) -> None:
        self.bus = bus
        self._read_only = bool(read_only)
        self._lock = threading.RLock()
        self._audit_lock = threading.Lock()
        self._time_fn = time_fn if time_fn is not None else time.time
        self.audit_path = Path(audit_path) if audit_path is not None else DEFAULT_AUDIT_PATH
        self._conflict_detector = (
            conflict_detector
            if conflict_detector is not None
            else SystemReader().detect_conflicts
        )
        try:
            self.audit_path.parent.mkdir(parents=True, exist_ok=True)
        except OSError:
            pass

    @property
    def read_only(self) -> bool:
        with self._lock:
            return self._read_only

    def _audit(self, entry: dict[str, Any]) -> None:
        with self._audit_lock:
            try:
                self.audit_path.parent.mkdir(parents=True, exist_ok=True)
                with self.audit_path.open("a", encoding="utf-8", newline="\n") as fp:
                    fp.write(json.dumps(entry, ensure_ascii=False, separators=(",", ":")))
                    fp.write("\n")
            except OSError:
                # 日志失败不改变已发生的硬件结果，但保留审计目录供后续检查。
                pass

    def _audit_record(
        self,
        *,
        action: str,
        status: str,
        register: int | None = None,
        value: int | None = None,
        before: int | None = None,
        after: int | None = None,
        reason: str | None = None,
        code: str | None = None,
    ) -> None:
        timestamp = time.strftime(
            "%Y-%m-%dT%H:%M:%SZ", time.gmtime(self._time_fn())
        )
        entry: dict[str, Any] = {
            "timestamp": timestamp,
            "action": action,
            "register": f"0x{register:04X}" if register is not None else None,
            "addr": register,
            "value": value,
            "before": before,
            "after": after,
            "status": status,
            "reason": reason,
            "code": code,
        }
        self._audit(entry)

    def set_read_only(self, value: bool, confirm: str | None = None) -> bool:
        if not isinstance(value, bool):
            raise GuardError("INVALID_ARGUMENT", "read_only 必须是布尔值")
        with self._lock:
            old = self._read_only
            if value:
                self._read_only = True
                self._audit_record(
                    action="write_lock",
                    status="ok",
                    before=int(old),
                    after=1,
                    reason="只读锁已启用",
                )
                return True
            if confirm != UNLOCK_CONFIRMATION:
                reason = f"解锁确认口令必须为 {UNLOCK_CONFIRMATION}"
                self._audit_record(
                    action="write_lock",
                    status="denied",
                    before=int(old),
                    after=int(old),
                    reason=reason,
                    code="CONFIRMATION_REQUIRED",
                )
                raise GuardError("CONFIRMATION_REQUIRED", reason, 400)
            if not bool(getattr(self.bus, "write_capable", False)):
                reason = (
                    "底层 EC 总线为硬只读；需以 --allow-write 重启服务后才可解锁"
                )
                self._read_only = True
                self._audit_record(
                    action="write_lock",
                    status="denied",
                    before=int(old),
                    after=1,
                    reason=reason,
                    code="BUS_READ_ONLY",
                )
                raise GuardError("BUS_READ_ONLY", reason, 403)
            self._read_only = False
            self._audit_record(
                action="write_lock",
                status="ok",
                before=int(old),
                after=0,
                reason="显式确认解锁 EC 写入",
            )
            return False

    def _safe_read(self, addr: int) -> int | None:
        try:
            return int(self.bus.read_byte(addr)) & 0xFF
        except Exception:
            return None

    def _conflicts(self) -> list[str]:
        try:
            result = self._conflict_detector()
            if result is None:
                raise RuntimeError("conflict_detector 返回 None")
            return [str(name) for name in result]
        except Exception as exc:
            raise GuardError(
                "CONFLICT_CHECK_FAILED", f"原厂进程冲突检测失败: {exc}", 503
            ) from exc

    def check_write_allowed(self, addr: int, action: str = "ec_write") -> None:
        """四重门禁：只读锁 → 未验证/白名单 → ProjectID → 原厂进程冲突。"""

        if isinstance(addr, bool) or not isinstance(addr, int):
            raise GuardError("INVALID_ARGUMENT", "寄存器地址必须是整数")
        with self._lock:
            # 只读锁优先，确保只读状态绝不继续进入型号/冲突/写入路径。
            if self._read_only:
                raise GuardError(
                    "READ_ONLY_LOCKED",
                    "EC 写入处于只读锁保护中；请先显式 POST /api/safety/write-lock 解锁",
                    403,
                    action=action,
                )
            if addr in UNVERIFIED_WRITE_REGISTERS:
                raise GuardError(
                    "UNVERIFIED_PROTOCOL",
                    f"寄存器 0x{addr:04X} 的写入协议尚未 100% 实证，保持拦截",
                    403,
                    action=action,
                )
            if addr not in WRITABLE_REGISTERS:
                raise GuardError(
                    "REGISTER_NOT_ALLOWED",
                    f"寄存器 0x{addr:04X} 不在允许写入白名单",
                    403,
                    action=action,
                )
            try:
                project_id = self.bus.read_byte(ADDR_PROJECT_ID)
            except Exception as exc:
                raise GuardError(
                    "DRIVER_ERROR", f"无法读取 ProjectID: {exc}", 503
                ) from exc
            if project_id != PROJECT_ID_GM5HG0A:
                raise GuardError(
                    "WRONG_MODEL",
                    f"ProjectID=0x{project_id:02X}，仅允许 GM5HG0A (0x19)",
                    409,
                    action=action,
                )
            conflicts = self._conflicts()
            if conflicts:
                raise GuardError(
                    "OEM_CONFLICT",
                    "检测到原厂控制进程正在运行，禁止抢写 EC: " + ", ".join(conflicts),
                    409,
                    action=action,
                )

    def write_byte(
        self,
        addr: int,
        value: int,
        *,
        action: str = "ec_write",
        verify: bool = True,
    ) -> int:
        """门禁通过后写单字节并（默认）回读验证，所有结果写审计。"""

        if not _is_int(addr) or not 0 <= addr <= 0xFFFF:
            raise GuardError("INVALID_ARGUMENT", "寄存器地址必须是 0..0xFFFF 整数")
        if not _is_int(value) or not 0 <= value <= 0xFF:
            raise GuardError("INVALID_ARGUMENT", "写入值必须是 0..255 整数")

        with self._lock:
            try:
                self.check_write_allowed(addr, action=action)
            except GuardError as exc:
                before = None
                if addr in WRITABLE_REGISTERS or addr in UNVERIFIED_WRITE_REGISTERS:
                    before = self._safe_read(addr)
                self._audit_record(
                    action=action,
                    status="denied",
                    register=addr,
                    value=value,
                    before=before,
                    after=None,
                    reason=exc.message,
                    code=exc.code,
                )
                raise

            before = self._safe_read(addr)
            try:
                self.bus.write_byte(addr, value)
                after = self._safe_read(addr)
                if verify and after != value:
                    reason = (
                        f"回读不一致: 写入 0x{value:02X}，回读 "
                        + (f"0x{after:02X}" if after is not None else "失败")
                    )
                    self._audit_record(
                        action=action,
                        status="error",
                        register=addr,
                        value=value,
                        before=before,
                        after=after,
                        reason=reason,
                        code="READBACK_MISMATCH",
                    )
                    raise GuardError("READBACK_MISMATCH", reason, 500)
                self._audit_record(
                    action=action,
                    status="ok",
                    register=addr,
                    value=value,
                    before=before,
                    after=after,
                    reason=None,
                    code=None,
                )
                return int(value if after is None else after)
            except GuardError:
                raise
            except EcBusError as exc:
                after = self._safe_read(addr)
                self._audit_record(
                    action=action,
                    status="error",
                    register=addr,
                    value=value,
                    before=before,
                    after=after,
                    reason=str(exc),
                    code="DRIVER_ERROR",
                )
                raise GuardError("DRIVER_ERROR", str(exc), 503) from exc
            except Exception as exc:
                after = self._safe_read(addr)
                self._audit_record(
                    action=action,
                    status="error",
                    register=addr,
                    value=value,
                    before=before,
                    after=after,
                    reason=str(exc),
                    code="EC_WRITE_FAILED",
                )
                raise GuardError(
                    "EC_WRITE_FAILED", f"EC 写入异常: {exc}", 500
                ) from exc

    def read_audit(self, limit: int = 50) -> list[dict[str, Any]]:
        if not _is_int(limit) or not 1 <= limit <= 500:
            raise GuardError("INVALID_ARGUMENT", "limit 必须是 1..500 的整数")
        try:
            lines = self.audit_path.read_text(encoding="utf-8").splitlines()
        except FileNotFoundError:
            return []
        entries: list[dict[str, Any]] = []
        for line in lines[-limit:]:
            line = line.strip()
            if not line:
                continue
            try:
                item = json.loads(line)
            except json.JSONDecodeError:
                continue
            if isinstance(item, dict):
                entries.append(item)
        return entries

    @staticmethod
    def validate_battery_mode(mode: Any) -> str:
        if not isinstance(mode, str) or mode not in BATTERY_MODES:
            raise GuardError(
                "INVALID_ARGUMENT", "电池模式必须是 high / middle / low"
            )
        return mode
