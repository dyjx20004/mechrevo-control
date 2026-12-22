"""GM5HG0A EC 寄存器、位掩码、白名单与官方默认表参考。

所有协议结论均来自 docs/gm5hg0a-hardware-protocol.md 的 A0 核实记录。
任何未 100% 实证的写入寄存器都只放在 UNVERIFIED_WRITE_REGISTERS，
绝不能加入 WRITABLE_REGISTERS。
"""

from __future__ import annotations

from typing import Iterable, Mapping, Sequence

# ---------------------------------------------------------------------------
# 设备 / IOCTL
# ---------------------------------------------------------------------------

DRIVER_PATH = r"\\.\ACPIDriver"
IOCTL_EC_READ = 0x9C40A488
IOCTL_EC_WRITE = 0x9C40A48C
EC_INDEX_BYTE = 0x04
EC_DATA_BYTE = 0x05
EC_MIN_INTERVAL_S = 0.010

# ---------------------------------------------------------------------------
# 基础识别 / 传感器只读地址
# ---------------------------------------------------------------------------

ADDR_PROJECT_ID = 0x0740
PROJECT_ID_GM5HG0A = 0x19
ADDR_AP_EXIST = 0x0741

# 温度候选地址：A0 未能在 GCUService 中实证，只读展示且标记 UNVERIFIED。
ADDR_CPU_TEMP_CANDIDATE = 0x043E
ADDR_GPU_TEMP_CANDIDATE = 0x044F
TEMPERATURE_PROTOCOL_STATUS = "UNVERIFIED"

# CPU 主风扇高/低字节；GPU 副风扇为非连续降序地址（高 0x046C，低 0x046B）。
ADDR_CPU_FAN_RPM_HI = 0x0464
ADDR_CPU_FAN_RPM_LO = 0x0465
ADDR_GPU_FAN_RPM_HI = 0x046C
ADDR_GPU_FAN_RPM_LO = 0x046B

ADDR_BATTERY_RSOC = 0x04AB
ADDR_BATTERY_TEMP = 0x04A2

# 特性支持字节
ADDR_SUPPORT_BYTE2 = 0x0766
ADDR_SUPPORT_BYTE6 = 0x078E
RAMFAN1P5_SUPPORT_MASK = 0x40

# ---------------------------------------------------------------------------
# 性能模式 / 功耗墙 / 强冷
# ---------------------------------------------------------------------------

ADDR_MAFAN_CONTROL_BYTE = 0x0751
ADDR_CUSTOM_MODE_FLAG = 0x0726  # 原厂 SetFanMode 读改写 Bit7；十进制 1830

FAN_HARDWARE_MODES = ("office", "gaming", "turbo", "custom")
MODE_BASE_0751 = {
    "office": 0xA0,  # Bit7 | Bit5：User_Fan_HiMode
    "gaming": 0x00,
    "turbo": 0x10,  # Bit4
    "custom": 0x00,  # 原厂 OC=1 时才为 0x10；阶段 A 不改 OC 位
}
FAN_MODE_MASK_0751 = 0xF0
FAN_BOOST_MASK = 0x40
FAN_BOOST_BIT = 6
CUSTOM_MODE_FLAG_MASK = 0x80  # 0x0726 Bit7

# 0x07AB 只出现在旧版 MyFanManager_Intel/QC 路径，本机 RamFan1p5 路径不用。
ADDR_MYFANCCI_MODE_INDEX = 0x07AB
MYFANCCI_MODE_INDEX_STATUS = "UNVERIFIED"

ADDR_PL1 = 0x0783
ADDR_PL2 = 0x0784
ADDR_PL4 = 0x0785
PL_REGISTERS = {"pl1": ADDR_PL1, "pl2": ADDR_PL2, "pl4": ADDR_PL4}
PL_MIN_W = 15
PL1_MAX_W = 90
PL2_MAX_W = 90
PL4_MAX_W = 100

# 默认表四元组：PL1, PL2, PL4, DState
ADDR_DEFAULT_PL_TABLES = {
    "gaming": (0x0730, 0x0731, 0x0732, 0x0733),
    "office": (0x0734, 0x0735, 0x0736, 0x0737),
    "turbo": (0x07A7, 0x07A8, 0x07A9, 0x07AA),
}
DEFAULT_POWER_LIMITS = {
    "office": {"pl1": 35, "pl2": 35, "pl4": 70},
    "gaming": {"pl1": 65, "pl2": 65, "pl4": 100},
    "turbo": {"pl1": 90, "pl2": 90, "pl4": 100},
}

# ---------------------------------------------------------------------------
# RamFan1p5 16 档曲线 / 默认表刷新
# ---------------------------------------------------------------------------

FAN_TABLE_SLOTS = 16
FAN_UNUSED_TEMP = 255
FAN_DUTY_SCALE = 2
FAN_HIGH_TEMP_C = 85
FAN_HIGH_TEMP_MIN_DUTY = 75

ADDR_CPU_FAN_UP_BASE = 0x0F00
ADDR_CPU_FAN_DOWN_BASE = 0x0F10
ADDR_CPU_FAN_DUTY_BASE = 0x0F20
ADDR_GPU_FAN_UP_BASE = 0x0F30
ADDR_GPU_FAN_DOWN_BASE = 0x0F40
ADDR_GPU_FAN_DUTY_BASE = 0x0F50

ADDR_FAN_TABLE_STATUS1 = 0x0F5D
ADDR_FAN_TABLE_STATUS2 = 0x0F5E
ADDR_FAN_TABLE_CTRL = 0x0F5F
FAN_TABLE_MAGIC1 = 0xFD
FAN_TABLE_MAGIC2 = 0xC9
FAN_TABLE_RESET_MODE = {"turbo": 1, "gaming": 2, "office": 3}
FAN_TABLE_DEFAULT_ID_TO_MODE = {v: k for k, v in FAN_TABLE_RESET_MODE.items()}
FAN_TABLE_POLL_INTERVAL_S = 0.5
FAN_TABLE_POLL_ATTEMPTS = 10

ADDR_AP_OEM_BYTE6 = 0x07C6
RAMFAN1P5_ENABLE_MASK = 0x04  # Bit2；低两位属于 Whisper Mode
RAMFAN1P5_ENABLE_BIT = 2

# ---------------------------------------------------------------------------
# 电池保护、键盘（键盘写入 UNVERIFIED）
# ---------------------------------------------------------------------------

ADDR_AP_OEM_BYTE4 = 0x07A6
BATTERY_MODE_MASK = 0x30  # Bit4 | Bit5
BATTERY_BIT_MIDDLE = 0x10
BATTERY_BIT_LOW = 0x20
BATTERY_MODES = ("high", "middle", "low")

ADDR_SINGLEKBL_ENABLE = 0x078C
ADDR_TRIGGER_BYTE = 0x0767
ADDR_RGB_R = 0x0769
ADDR_RGB_G = 0x076A
ADDR_RGB_B = 0x076B
ADDR_RGB_DEFAULT_R = 0x076C
ADDR_RGB_DEFAULT_G = 0x076D
ADDR_RGB_DEFAULT_B = 0x076E
KEYBOARD_TRIGGER_RGB_MASK = 0x20  # Bit5
KEYBOARD_POWER_DISABLE_MASK = 0x02  # Bit1：1=Off
KEYBOARD_BRIGHTNESS_MASK = 0xE0  # Bits7:5
KEYBOARD_BRIGHTNESS_SHIFT = 5
KEYBOARD_VALID_FLAG_MASK = 0x10  # Bit4：原厂 setter 强制置 1
KEYBOARD_LOW_BITS_MASK = 0x1F  # 保留 Bit0、Bit1、Bits3:2、Bit4 原状态
KEYBOARD_RGB_LEVEL_MAX = 50
KEYBOARD_RGB_LEVEL_DIVISOR_R = 5
KEYBOARD_RGB_LEVEL_DIVISOR_GB = 6
KEYBOARD_PROTOCOL_STATUS = "UNVERIFIED"

# 原厂 SingleZone 亮度 setter 对应的高 5 位（保留低 5 位）。
KEYBOARD_ENCODE_HIGH_NIBBLE = {
    0: 0x10,
    1: 0x30,
    2: 0x50,
    3: 0x70,
    4: 0x90,
}

# 实机观测 0x078C=0x62 与静态 setter 输出的差异记录（供状态展示）。
OBSERVED_KEYBOARD_REGISTER_0X078C = 0x62

# ---------------------------------------------------------------------------
# 写白名单 / 未验证写入拦截
# ---------------------------------------------------------------------------

FAN_TABLE_WRITE_REGISTERS = frozenset(range(0x0F00, 0x0F60))

WRITABLE_REGISTERS = frozenset(
    {
        ADDR_MAFAN_CONTROL_BYTE,
        ADDR_CUSTOM_MODE_FLAG,
        ADDR_PL1,
        ADDR_PL2,
        ADDR_PL4,
        ADDR_AP_OEM_BYTE6,
        ADDR_AP_OEM_BYTE4,
        *FAN_TABLE_WRITE_REGISTERS,
    }
)

UNVERIFIED_WRITE_REGISTERS = frozenset(
    {
        ADDR_MYFANCCI_MODE_INDEX,
        ADDR_SINGLEKBL_ENABLE,
        ADDR_TRIGGER_BYTE,
        ADDR_RGB_R,
        ADDR_RGB_G,
        ADDR_RGB_B,
        ADDR_CPU_TEMP_CANDIDATE,
        ADDR_GPU_TEMP_CANDIDATE,
    }
)

READ_ONLY_TELEMETRY_REGISTERS = (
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
    ADDR_MYFANCCI_MODE_INDEX,
    ADDR_PL1,
    ADDR_PL2,
    ADDR_PL4,
    ADDR_AP_OEM_BYTE6,
    ADDR_AP_OEM_BYTE4,
    ADDR_SINGLEKBL_ENABLE,
    ADDR_RGB_R,
    ADDR_RGB_G,
    ADDR_RGB_B,
    ADDR_SUPPORT_BYTE6,
    *ADDR_DEFAULT_PL_TABLES["gaming"],
    *ADDR_DEFAULT_PL_TABLES["office"],
    *ADDR_DEFAULT_PL_TABLES["turbo"],
)

# ---------------------------------------------------------------------------
# 官方 DefaultFanTable_*.json 参考数据（逐项来自原厂 JSON）
# ---------------------------------------------------------------------------


def _make_curve(rows: Sequence[tuple[int, int, int]]) -> list[dict[str, int]]:
    return [
        {"id": i, "up_t": int(up_t), "down_t": int(down_t), "duty": int(duty)}
        for i, (up_t, down_t, duty) in enumerate(rows)
    ]


def _with_tail(
    active: Sequence[tuple[int, int, int]], total: int = FAN_TABLE_SLOTS
) -> list[tuple[int, int, int]]:
    tail = active + [(255, 255, active[-1][2])] * (total - len(active))
    return list(tail)


_OFFICE_CPU = _with_tail(
    [
        (0, 48, 0), (47, 52, 30), (51, 56, 35), (55, 60, 40), (59, 64, 45),
        (63, 68, 50), (67, 72, 52), (71, 77, 52), (76, 255, 55),
    ]
)
_OFFICE_GPU = _with_tail(
    [
        (0, 48, 0), (47, 52, 30), (51, 55, 35), (54, 58, 40), (57, 61, 45),
        (60, 64, 50), (63, 67, 52), (66, 73, 52), (72, 255, 55),
    ]
)
_GAMING_CPU = _with_tail(
    [
        (0, 48, 0), (48, 58, 30), (57, 61, 30), (60, 65, 35), (64, 69, 45),
        (68, 73, 55), (72, 76, 65), (75, 79, 75), (78, 82, 85), (81, 255, 95),
    ]
)
_GAMING_GPU = _with_tail(
    [
        (0, 48, 0), (53, 48, 0), (53, 57, 30), (56, 60, 35), (59, 63, 45),
        (62, 66, 55), (65, 69, 65), (68, 72, 75), (71, 75, 85), (74, 255, 95),
    ]
)
_TURBO_CPU = _with_tail(
    [
        (0, 48, 0), (48, 58, 30), (57, 61, 30), (60, 65, 35), (64, 69, 40),
        (68, 73, 50), (72, 76, 60), (75, 79, 70), (78, 82, 80), (81, 85, 90),
        (84, 255, 100),
    ]
)
_TURBO_GPU = _with_tail(
    [
        (0, 48, 0), (53, 48, 0), (53, 57, 30), (56, 60, 35), (59, 63, 40),
        (62, 66, 50), (65, 69, 60), (68, 72, 70), (71, 75, 80), (74, 78, 90),
        (77, 255, 100),
    ]
)

DEFAULT_FAN_TABLES: dict[str, dict[str, object]] = {
    "office": {
        "activated": False,
        "name": "DefaultFanTable_Office",
        "fan_control_respective": False,
        "cpu_temp_default_max_level": 9,
        "gpu_temp_default_max_level": 9,
        "cpu": _make_curve(_OFFICE_CPU),
        "gpu": _make_curve(_OFFICE_GPU),
        "source": "DefaultFanTable_Office.json",
    },
    "gaming": {
        "activated": False,
        "name": "DefaultFanTable_Gaming",
        "fan_control_respective": False,
        "cpu_temp_default_max_level": 10,
        "gpu_temp_default_max_level": 10,
        "cpu": _make_curve(_GAMING_CPU),
        "gpu": _make_curve(_GAMING_GPU),
        "source": "DefaultFanTable_Gaming.json",
    },
    "turbo": {
        "activated": False,
        "name": "DefaultFanTable_Turbo",
        "fan_control_respective": False,
        "cpu_temp_default_max_level": 11,
        "gpu_temp_default_max_level": 11,
        "cpu": _make_curve(_TURBO_CPU),
        "gpu": _make_curve(_TURBO_GPU),
        "source": "DefaultFanTable_Turbo.json",
    },
}


def clone_default_fan_table(mode: str) -> dict[str, object]:
    """返回官方默认表的深拷贝（元素均为 dict/list/int/bool/str）。"""

    template = DEFAULT_FAN_TABLES[mode]
    return {
        "activated": bool(template["activated"]),
        "name": str(template["name"]),
        "fan_control_respective": bool(template["fan_control_respective"]),
        "cpu_temp_default_max_level": int(template["cpu_temp_default_max_level"]),
        "gpu_temp_default_max_level": int(template["gpu_temp_default_max_level"]),
        "cpu": [dict(row) for row in template["cpu"]],  # type: ignore[union-attr]
        "gpu": [dict(row) for row in template["gpu"]],  # type: ignore[union-attr]
        "source": str(template["source"]),
    }


def combine_rpm(high: int, low: int) -> int:
    """按大端（高字节在前）拼合 16 位转速。"""

    if not (0 <= high <= 255 and 0 <= low <= 255):
        raise ValueError("RPM 字节必须在 0..255 范围内")
    return (int(high) << 8) | int(low)


def duty_percent_to_raw(duty: int) -> int:
    """将 0..100% 占空比转换为 EC 原始值（percent * 2，0..200）。"""

    if isinstance(duty, bool) or not isinstance(duty, int) or not 0 <= duty <= 100:
        raise ValueError("duty 必须是 0..100 的整数")
    return duty * FAN_DUTY_SCALE


def duty_raw_to_percent(raw: int) -> int:
    """EC 原始占空比转回百分比（原厂回读使用整除 / 2）。"""

    if isinstance(raw, bool) or not isinstance(raw, int) or not 0 <= raw <= 255:
        raise ValueError("占空比原始值必须是 0..255 的整数")
    return raw // FAN_DUTY_SCALE


def fan_curve_to_ec_plan(
    cpu: Sequence[Mapping[str, int]],
    gpu: Sequence[Mapping[str, int]],
) -> list[tuple[int, int]]:
    """按原厂 FanTable_Manager1p5.SetEcFanTable 的移位规则生成写序列。

    顺序：CPU 16 档（每档 Up/Down/Duty 交错，Down[0] 不写）→ GPU 相同。
    """

    if len(cpu) != FAN_TABLE_SLOTS or len(gpu) != FAN_TABLE_SLOTS:
        raise ValueError("CPU/GPU 曲线必须各有 16 档")
    plan: list[tuple[int, int]] = []
    for i in range(FAN_TABLE_SLOTS):
        if i < FAN_TABLE_SLOTS - 1:
            plan.append((ADDR_CPU_FAN_UP_BASE + i, int(cpu[i + 1]["up_t"])))
        else:
            plan.append((ADDR_CPU_FAN_UP_BASE + i, FAN_UNUSED_TEMP))
        if i < FAN_TABLE_SLOTS - 1:
            plan.append((ADDR_CPU_FAN_DOWN_BASE + i + 1, int(cpu[i]["down_t"])))
        plan.append(
            (ADDR_CPU_FAN_DUTY_BASE + i, duty_percent_to_raw(int(cpu[i]["duty"])))
        )
    for i in range(FAN_TABLE_SLOTS):
        if i < FAN_TABLE_SLOTS - 1:
            plan.append((ADDR_GPU_FAN_UP_BASE + i, int(gpu[i + 1]["up_t"])))
        else:
            plan.append((ADDR_GPU_FAN_UP_BASE + i, FAN_UNUSED_TEMP))
        if i < FAN_TABLE_SLOTS - 1:
            plan.append((ADDR_GPU_FAN_DOWN_BASE + i + 1, int(gpu[i]["down_t"])))
        plan.append(
            (ADDR_GPU_FAN_DUTY_BASE + i, duty_percent_to_raw(int(gpu[i]["duty"])))
        )
    return plan


def decode_fan_curve_from_ec(registers: Mapping[int, int]) -> dict[str, list[dict[str, int]]]:
    """按原厂 GetEcFanTable 的逆映射把 EC 字节还原成 JSON 风格 16 档。"""

    def side(up_base: int, down_base: int, duty_base: int) -> list[dict[str, int]]:
        rows: list[dict[str, int]] = []
        for i in range(FAN_TABLE_SLOTS):
            up_t = 0 if i == 0 else int(registers.get(up_base + i - 1, 0))
            if i < FAN_TABLE_SLOTS - 1:
                down_t = int(registers.get(down_base + i + 1, 0))
            else:
                down_t = int(registers.get(down_base + i, 0))
            raw_duty = int(registers.get(duty_base + i, 0))
            rows.append(
                {
                    "id": i,
                    "up_t": up_t,
                    "down_t": down_t,
                    "duty": duty_raw_to_percent(raw_duty),
                }
            )
        return rows

    return {
        "cpu": side(ADDR_CPU_FAN_UP_BASE, ADDR_CPU_FAN_DOWN_BASE, ADDR_CPU_FAN_DUTY_BASE),
        "gpu": side(ADDR_GPU_FAN_UP_BASE, ADDR_GPU_FAN_DOWN_BASE, ADDR_GPU_FAN_DUTY_BASE),
    }


def build_singlezone_enable(raw: int, enabled: bool, brightness: int) -> int:
    """构造 SingleZone 0x078C 目标值（原厂静态编码，实机仍 UNVERIFIED）。

    原厂亮度 setter：保留低 5 位 -> 置 Bit4 -> 清 Bits7:5 -> 写入 level<<5。
    开关：Bit1=1 表示熄灭/关闭，Bit1=0 表示点亮。
    """

    if isinstance(raw, bool) or not isinstance(raw, int) or not 0 <= raw <= 255:
        raise ValueError("raw 必须是 0..255 的整数")
    if not isinstance(enabled, bool):
        raise ValueError("enabled 必须是 bool")
    if isinstance(brightness, bool) or not isinstance(brightness, int) or not 0 <= brightness <= 4:
        raise ValueError("brightness 必须是 0..4 的整数")
    value = (raw & KEYBOARD_LOW_BITS_MASK) | KEYBOARD_VALID_FLAG_MASK
    value = (value & ~KEYBOARD_BRIGHTNESS_MASK) | (brightness << KEYBOARD_BRIGHTNESS_SHIFT)
    if enabled:
        value &= ~KEYBOARD_POWER_DISABLE_MASK
    else:
        value |= KEYBOARD_POWER_DISABLE_MASK
    return value & 0xFF


def rgb_to_singlezone_levels(rgb: Mapping[str, int] | Sequence[int]) -> tuple[int, int, int]:
    """原厂 SingleZone 非预设色路径的近似等级换算（0..255 -> 0..50）。"""

    if isinstance(rgb, Mapping):
        try:
            r, g, b = int(rgb["r"]), int(rgb["g"]), int(rgb["b"])
        except (KeyError, TypeError, ValueError) as exc:
            raise ValueError("rgb 必须包含 r/g/b 三个 0..255 整数") from exc
    elif isinstance(rgb, (list, tuple)) and len(rgb) == 3:
        r, g, b = rgb
    else:
        raise ValueError("rgb 必须是 [r, g, b] 或 {r, g, b}")
    values = (r, g, b)
    for value in values:
        if isinstance(value, bool) or not isinstance(value, int) or not 0 <= value <= 255:
            raise ValueError("rgb 通道值必须是 0..255 的整数")

    def to_level(value: int, divisor: int) -> int:
        return max(1, min(KEYBOARD_RGB_LEVEL_MAX, value // divisor))

    return (
        to_level(r, KEYBOARD_RGB_LEVEL_DIVISOR_R),
        to_level(g, KEYBOARD_RGB_LEVEL_DIVISOR_GB),
        to_level(b, KEYBOARD_RGB_LEVEL_DIVISOR_GB),
    )


def registers_as_hex(addrs: Iterable[int]) -> list[str]:
    return [f"0x{a:04X}" for a in addrs]
