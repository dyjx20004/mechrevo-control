//! GM5HG0A EC 寄存器常量、位掩码、白名单、默认表与无副作用编解码函数。

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::EcBusError;

// ---------------------------------------------------------------------------
// 设备与 IOCTL 常量
// ---------------------------------------------------------------------------

pub const DRIVER_PATH: &str = r"\\.\ACPIDriver";
pub const IOCTL_EC_READ: u32 = 0x9C40_A488;
pub const IOCTL_EC_WRITE: u32 = 0x9C40_A48C;
pub const EC_MIN_INTERVAL: Duration = Duration::from_millis(10);

// ---------------------------------------------------------------------------
// 基础识别与只读传感器
// ---------------------------------------------------------------------------

pub const ADDR_PROJECT_ID: u16 = 0x0740;
pub const PROJECT_ID_GM5HG0A: u8 = 0x19;
pub const ADDR_AP_EXIST: u16 = 0x0741;

/// 温度候选地址（A0 未在 GCUService 中实证，只读观测且严禁写入）。
pub const ADDR_CPU_TEMP_CANDIDATE: u16 = 0x043E;
pub const ADDR_GPU_TEMP_CANDIDATE: u16 = 0x044F;

/// CPU 主风扇高/低字节；GPU 副风扇为非连续降序地址（高 0x046C，低 0x046B）。
pub const ADDR_CPU_FAN_RPM_HI: u16 = 0x0464;
pub const ADDR_CPU_FAN_RPM_LO: u16 = 0x0465;
pub const ADDR_GPU_FAN_RPM_HI: u16 = 0x046C;
pub const ADDR_GPU_FAN_RPM_LO: u16 = 0x046B;

pub const ADDR_BATTERY_RSOC: u16 = 0x04AB;
pub const ADDR_BATTERY_TEMP: u16 = 0x04A2;
pub const ADDR_BATTERY_TEMP_HI: u16 = 0x04A3;
pub const ADDR_BATTERY_CYCLE_LO: u16 = 0x04A6;
pub const ADDR_BATTERY_CYCLE_HI: u16 = 0x04A7;

pub const ADDR_SUPPORT_BYTE2: u16 = 0x0766;
pub const ADDR_SUPPORT_BYTE6: u16 = 0x078E;
pub const RAMFAN1P5_SUPPORT_MASK: u8 = 0x40;

// ---------------------------------------------------------------------------
// 性能模式、强冷与功耗墙
// ---------------------------------------------------------------------------

pub const ADDR_MAFAN_CONTROL_BYTE: u16 = 0x0751;
pub const ADDR_CUSTOM_MODE_FLAG: u16 = 0x0726;
pub const FAN_MODE_MASK_0751: u8 = 0xF0;
pub const FAN_BOOST_MASK: u8 = 0x40;
pub const CUSTOM_MODE_FLAG_MASK: u8 = 0x80;

/// 旧版平台模式索引，本机 RamFan1p5 路径不使用，严禁写入。
pub const ADDR_MYFANCCI_MODE_INDEX: u16 = 0x07AB;

pub const ADDR_PL1: u16 = 0x0783;
pub const ADDR_PL2: u16 = 0x0784;
pub const ADDR_PL4: u16 = 0x0785;
pub const PL_MIN_W: u8 = 15;
pub const PL1_MAX_W: u8 = 90;
pub const PL2_MAX_W: u8 = 90;
pub const PL4_MAX_W: u8 = 100;

pub const ADDR_DEFAULT_PL_GAMING: [u16; 4] = [0x0730, 0x0731, 0x0732, 0x0733];
pub const ADDR_DEFAULT_PL_OFFICE: [u16; 4] = [0x0734, 0x0735, 0x0736, 0x0737];
pub const ADDR_DEFAULT_PL_TURBO: [u16; 4] = [0x07A7, 0x07A8, 0x07A9, 0x07AA];

// ---------------------------------------------------------------------------
// RamFan1p5 16 档曲线与默认表刷新
// ---------------------------------------------------------------------------

pub const FAN_TABLE_SLOTS: usize = 16;
pub const FAN_UNUSED_TEMP: u8 = 255;
pub const FAN_DUTY_SCALE: u8 = 2;
pub const FAN_HIGH_TEMP_C: u8 = 85;
pub const FAN_HIGH_TEMP_MIN_DUTY: u8 = 75;

pub const ADDR_CPU_FAN_UP_BASE: u16 = 0x0F00;
pub const ADDR_CPU_FAN_DOWN_BASE: u16 = 0x0F10;
pub const ADDR_CPU_FAN_DUTY_BASE: u16 = 0x0F20;
pub const ADDR_GPU_FAN_UP_BASE: u16 = 0x0F30;
pub const ADDR_GPU_FAN_DOWN_BASE: u16 = 0x0F40;
pub const ADDR_GPU_FAN_DUTY_BASE: u16 = 0x0F50;

pub const ADDR_FAN_TABLE_STATUS1: u16 = 0x0F5D;
pub const ADDR_FAN_TABLE_STATUS2: u16 = 0x0F5E;
pub const ADDR_FAN_TABLE_CTRL: u16 = 0x0F5F;
pub const FAN_TABLE_MAGIC1: u8 = 0xFD;
pub const FAN_TABLE_MAGIC2: u8 = 0xC9;
pub const FAN_TABLE_POLL_INTERVAL: Duration = Duration::from_millis(500);
pub const FAN_TABLE_POLL_ATTEMPTS: usize = 10;

pub const ADDR_AP_OEM_BYTE6: u16 = 0x07C6;
pub const RAMFAN1P5_ENABLE_MASK: u8 = 0x04;

// ---------------------------------------------------------------------------
// 电池健康保护与单区键盘（0x078C 开关/亮度已开放，RGB 仍 UNVERIFIED）
// ---------------------------------------------------------------------------

pub const ADDR_AP_OEM_BYTE4: u16 = 0x07A6;
pub const BATTERY_MODE_MASK: u8 = 0x30;
pub const BATTERY_BIT_MIDDLE: u8 = 0x10;
pub const BATTERY_BIT_LOW: u8 = 0x20;

pub const ADDR_SINGLEKBL_ENABLE: u16 = 0x078C;
pub const ADDR_TRIGGER_BYTE: u16 = 0x0767;
pub const ADDR_RGB_R: u16 = 0x0769;
pub const ADDR_RGB_G: u16 = 0x076A;
pub const ADDR_RGB_B: u16 = 0x076B;
pub const KEYBOARD_TRIGGER_RGB_MASK: u8 = 0x20;
pub const KEYBOARD_POWER_DISABLE_MASK: u8 = 0x02;
pub const KEYBOARD_BRIGHTNESS_MASK: u8 = 0xE0;
pub const KEYBOARD_BRIGHTNESS_SHIFT: u8 = 5;
pub const KEYBOARD_VALID_FLAG_MASK: u8 = 0x10;
pub const KEYBOARD_LOW_BITS_MASK: u8 = 0x1F;
pub const KEYBOARD_RGB_LEVEL_MAX: u8 = 50;
pub const OBSERVED_KEYBOARD_REGISTER_0X078C: u8 = 0x62;

// ---------------------------------------------------------------------------
// 强类型枚举与结构体
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PerfMode {
    Office,
    Gaming,
    Turbo,
    Custom,
}

impl PerfMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Office => "office",
            Self::Gaming => "gaming",
            Self::Turbo => "turbo",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PresetMode {
    Office,
    Gaming,
    Turbo,
}

impl PresetMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Office => "office",
            Self::Gaming => "gaming",
            Self::Turbo => "turbo",
        }
    }

    pub const fn reset_code(self) -> u8 {
        match self {
            Self::Turbo => 1,
            Self::Gaming => 2,
            Self::Office => 3,
        }
    }

    pub const fn from_reset_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Turbo),
            2 => Some(Self::Gaming),
            3 => Some(Self::Office),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BatteryMode {
    High,
    Middle,
    Low,
}

impl BatteryMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Middle => "middle",
            Self::Low => "low",
        }
    }

    pub const fn bits(self) -> u8 {
        match self {
            Self::High => 0x00,
            Self::Middle => BATTERY_BIT_MIDDLE,
            Self::Low => BATTERY_BIT_LOW,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerLimits {
    pub pl1: u8,
    pub pl2: u8,
    pub pl4: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FanPoint {
    pub id: u8,
    pub up_t: u8,
    pub down_t: u8,
    pub duty: u8,
}

pub type FanCurve = [FanPoint; FAN_TABLE_SLOTS];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DualFanTable {
    pub cpu: FanCurve,
    pub gpu: FanCurve,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcWriteStep {
    pub addr: u16,
    pub value: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProtocolStatus {
    Verified,
    Unverified,
    InferredStaticOnly,
}

// ---------------------------------------------------------------------------
// 白名单 / 未验证拦截判定（const fn）
// ---------------------------------------------------------------------------

pub const fn is_fan_table_register(addr: u16) -> bool {
    addr >= 0x0F00 && addr <= 0x0F5F
}

pub const fn is_writable_register(addr: u16) -> bool {
    matches!(
        addr,
        ADDR_MAFAN_CONTROL_BYTE
            | ADDR_CUSTOM_MODE_FLAG
            | ADDR_PL1
            | ADDR_PL2
            | ADDR_PL4
            | ADDR_AP_OEM_BYTE6
            | ADDR_AP_OEM_BYTE4
            | ADDR_SINGLEKBL_ENABLE
    ) || is_fan_table_register(addr)
}

pub const fn is_unverified_write_register(addr: u16) -> bool {
    matches!(
        addr,
        ADDR_MYFANCCI_MODE_INDEX
            | ADDR_TRIGGER_BYTE
            | ADDR_RGB_R
            | ADDR_RGB_G
            | ADDR_RGB_B
            | ADDR_CPU_TEMP_CANDIDATE
            | ADDR_GPU_TEMP_CANDIDATE
    )
}

pub const fn mode_to_0751_base(mode: PerfMode) -> u8 {
    match mode {
        PerfMode::Office => 0xA0,
        PerfMode::Gaming => 0x00,
        PerfMode::Turbo => 0x10,
        PerfMode::Custom => 0x00,
    }
}

pub const DEFAULT_PL_OFFICE: PowerLimits = PowerLimits {
    pl1: 35,
    pl2: 35,
    pl4: 70,
};
pub const DEFAULT_PL_GAMING: PowerLimits = PowerLimits {
    pl1: 65,
    pl2: 65,
    pl4: 100,
};
pub const DEFAULT_PL_TURBO: PowerLimits = PowerLimits {
    pl1: 90,
    pl2: 90,
    pl4: 100,
};

pub const fn default_power_limits(mode: PresetMode) -> PowerLimits {
    match mode {
        PresetMode::Office => DEFAULT_PL_OFFICE,
        PresetMode::Gaming => DEFAULT_PL_GAMING,
        PresetMode::Turbo => DEFAULT_PL_TURBO,
    }
}

// ---------------------------------------------------------------------------
// 官方 DefaultFanTable_*.json 静态默认表
// ---------------------------------------------------------------------------

fn build_curve_with_tail(active: &[(u8, u8, u8)]) -> FanCurve {
    let last_duty = active.last().map(|r| r.2).unwrap_or(0);
    std::array::from_fn(|i| {
        let (up_t, down_t, duty) = if i < active.len() {
            active[i]
        } else {
            (FAN_UNUSED_TEMP, FAN_UNUSED_TEMP, last_duty)
        };
        FanPoint {
            id: i as u8,
            up_t,
            down_t,
            duty,
        }
    })
}

pub fn default_fan_table(mode: PresetMode) -> DualFanTable {
    match mode {
        PresetMode::Office => DualFanTable {
            cpu: build_curve_with_tail(&[
                (0, 48, 0),
                (47, 52, 30),
                (51, 56, 35),
                (55, 60, 40),
                (59, 64, 45),
                (63, 68, 50),
                (67, 72, 52),
                (71, 77, 52),
                (76, 255, 55),
            ]),
            gpu: build_curve_with_tail(&[
                (0, 48, 0),
                (47, 52, 30),
                (51, 55, 35),
                (54, 58, 40),
                (57, 61, 45),
                (60, 64, 50),
                (63, 67, 52),
                (66, 73, 52),
                (72, 255, 55),
            ]),
        },
        PresetMode::Gaming => DualFanTable {
            cpu: build_curve_with_tail(&[
                (0, 48, 0),
                (48, 58, 30),
                (57, 61, 30),
                (60, 65, 35),
                (64, 69, 45),
                (68, 73, 55),
                (72, 76, 65),
                (75, 79, 75),
                (78, 82, 85),
                (81, 255, 95),
            ]),
            gpu: build_curve_with_tail(&[
                (0, 48, 0),
                (53, 48, 0),
                (53, 57, 30),
                (56, 60, 35),
                (59, 63, 45),
                (62, 66, 55),
                (65, 69, 65),
                (68, 72, 75),
                (71, 75, 85),
                (74, 255, 95),
            ]),
        },
        PresetMode::Turbo => DualFanTable {
            cpu: build_curve_with_tail(&[
                (0, 48, 0),
                (48, 58, 30),
                (57, 61, 30),
                (60, 65, 35),
                (64, 69, 40),
                (68, 73, 50),
                (72, 76, 60),
                (75, 79, 70),
                (78, 82, 80),
                (81, 85, 90),
                (84, 255, 100),
            ]),
            gpu: build_curve_with_tail(&[
                (0, 48, 0),
                (53, 48, 0),
                (53, 57, 30),
                (56, 60, 35),
                (59, 63, 40),
                (62, 66, 50),
                (65, 69, 60),
                (68, 72, 70),
                (71, 75, 80),
                (74, 78, 90),
                (77, 255, 100),
            ]),
        },
    }
}

// ---------------------------------------------------------------------------
// 编解码纯函数
// ---------------------------------------------------------------------------

pub const fn combine_rpm(high: u8, low: u8) -> u16 {
    ((high as u16) << 8) | (low as u16)
}

pub const fn combine_le_u16(low: u8, high: u8) -> u16 {
    u16::from_le_bytes([low, high])
}

/// SMBus/SBS 电池温度解码：16 位小端 0.1K -> 摄氏度（保留 1 位小数，超出 -20..=100°C 返回 None）。
pub fn decode_sbs_temp_c(low: u8, high: u8) -> Option<f64> {
    let raw = combine_le_u16(low, high);
    if raw == 0 || raw == u16::MAX {
        return None;
    }
    let c = (f64::from(raw) / 10.0) - 273.15;
    if (-20.0..=100.0).contains(&c) {
        Some((c * 10.0).round() / 10.0)
    } else {
        None
    }
}

pub fn duty_percent_to_raw(duty: u8) -> Result<u8, EcBusError> {
    if duty > 100 {
        return Err(EcBusError::InvalidInput(format!(
            "duty 必须在 0..=100 范围内，实际 {duty}"
        )));
    }
    Ok(duty * FAN_DUTY_SCALE)
}

pub const fn duty_raw_to_percent(raw: u8) -> u8 {
    raw / FAN_DUTY_SCALE
}

/// 按原厂 FanTable_Manager1p5.SetEcFanTable 移位规则生成 94 字节写序列。
pub fn fan_curve_to_ec_plan(table: &DualFanTable) -> Result<Vec<EcWriteStep>, EcBusError> {
    let mut plan = Vec::with_capacity(94);
    for (up_base, down_base, duty_base, curve) in [
        (
            ADDR_CPU_FAN_UP_BASE,
            ADDR_CPU_FAN_DOWN_BASE,
            ADDR_CPU_FAN_DUTY_BASE,
            &table.cpu,
        ),
        (
            ADDR_GPU_FAN_UP_BASE,
            ADDR_GPU_FAN_DOWN_BASE,
            ADDR_GPU_FAN_DUTY_BASE,
            &table.gpu,
        ),
    ] {
        for i in 0..FAN_TABLE_SLOTS {
            let up_val = if i < FAN_TABLE_SLOTS - 1 {
                curve[i + 1].up_t
            } else {
                FAN_UNUSED_TEMP
            };
            plan.push(EcWriteStep {
                addr: up_base + i as u16,
                value: up_val,
            });
            if i < FAN_TABLE_SLOTS - 1 {
                plan.push(EcWriteStep {
                    addr: down_base + (i as u16) + 1,
                    value: curve[i].down_t,
                });
            }
            plan.push(EcWriteStep {
                addr: duty_base + i as u16,
                value: duty_percent_to_raw(curve[i].duty)?,
            });
        }
    }
    Ok(plan)
}

pub fn decode_fan_curve_from_ec(regs: &BTreeMap<u16, u8>) -> DualFanTable {
    let decode_side = |up_base: u16, down_base: u16, duty_base: u16| -> FanCurve {
        std::array::from_fn(|i| {
            let up_t = if i == 0 {
                0
            } else {
                *regs.get(&(up_base + (i as u16) - 1)).unwrap_or(&0)
            };
            let down_t = if i < FAN_TABLE_SLOTS - 1 {
                *regs.get(&(down_base + (i as u16) + 1)).unwrap_or(&0)
            } else {
                *regs.get(&(down_base + (i as u16))).unwrap_or(&0)
            };
            let raw_duty = *regs.get(&(duty_base + (i as u16))).unwrap_or(&0);
            FanPoint {
                id: i as u8,
                up_t,
                down_t,
                duty: duty_raw_to_percent(raw_duty),
            }
        })
    };

    DualFanTable {
        cpu: decode_side(
            ADDR_CPU_FAN_UP_BASE,
            ADDR_CPU_FAN_DOWN_BASE,
            ADDR_CPU_FAN_DUTY_BASE,
        ),
        gpu: decode_side(
            ADDR_GPU_FAN_UP_BASE,
            ADDR_GPU_FAN_DOWN_BASE,
            ADDR_GPU_FAN_DUTY_BASE,
        ),
    }
}

pub fn build_singlezone_enable(raw: u8, enabled: bool, brightness: u8) -> Result<u8, EcBusError> {
    if brightness > 4 {
        return Err(EcBusError::InvalidInput(format!(
            "brightness 必须在 0..=4 范围内，实际 {brightness}"
        )));
    }
    let mut value = (raw & KEYBOARD_LOW_BITS_MASK) | KEYBOARD_VALID_FLAG_MASK;
    value = (value & !KEYBOARD_BRIGHTNESS_MASK) | (brightness << KEYBOARD_BRIGHTNESS_SHIFT);
    if enabled {
        value &= !KEYBOARD_POWER_DISABLE_MASK;
    } else {
        value |= KEYBOARD_POWER_DISABLE_MASK;
    }
    Ok(value)
}

pub fn rgb_to_singlezone_levels(rgb: RgbColor) -> (u8, u8, u8) {
    let to_level = |v: u8, div: u8| -> u8 { (v / div).clamp(1, KEYBOARD_RGB_LEVEL_MAX) };
    (to_level(rgb.r, 5), to_level(rgb.g, 6), to_level(rgb.b, 6))
}
