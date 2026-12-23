//! 受护栏保护的事务级 EC 写入控制器。

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::ec_bus::EcBus;
use crate::error::{CoreResult, ErrorCode, GuardError};
use crate::guard::{SafetyGuard, validate_fan_curve, validate_power_limits};
use crate::registers::{
    ADDR_AP_OEM_BYTE4, ADDR_AP_OEM_BYTE6, ADDR_CUSTOM_MODE_FLAG, ADDR_FAN_TABLE_CTRL,
    ADDR_FAN_TABLE_STATUS1, ADDR_FAN_TABLE_STATUS2, ADDR_MAFAN_CONTROL_BYTE, ADDR_PL1, ADDR_PL2,
    ADDR_PL4, ADDR_RGB_B, ADDR_RGB_G, ADDR_RGB_R, ADDR_SINGLEKBL_ENABLE, ADDR_TRIGGER_BYTE,
    BATTERY_MODE_MASK, BatteryMode, CUSTOM_MODE_FLAG_MASK, DualFanTable, FAN_BOOST_MASK,
    FAN_TABLE_MAGIC1, FAN_TABLE_MAGIC2, FAN_TABLE_POLL_ATTEMPTS, FAN_TABLE_POLL_INTERVAL, FanPoint,
    KEYBOARD_BRIGHTNESS_MASK, KEYBOARD_BRIGHTNESS_SHIFT, KEYBOARD_POWER_DISABLE_MASK,
    KEYBOARD_TRIGGER_RGB_MASK, KEYBOARD_VALID_FLAG_MASK, PerfMode, PowerLimits, PresetMode,
    RAMFAN1P5_ENABLE_MASK, RgbColor, build_singlezone_enable, decode_fan_curve_from_ec,
    fan_curve_to_ec_plan, mode_to_0751_base, rgb_to_singlezone_levels,
};
use crate::telemetry::decode_mode;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModeResult {
    pub mode: Option<PerfMode>,
    pub requested_mode: PerfMode,
    pub register_0x0751: u8,
    pub custom_flag_0x0726: u8,
    pub fan_boost: bool,
    pub power_limits_written: bool,
    pub power_limits: PowerLimits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FanBoostResult {
    pub enabled: bool,
    pub register_0x0751: u8,
    pub mode: Option<PerfMode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FanCurveResult {
    pub enabled: bool,
    pub enable_requested: bool,
    pub ramfan1p5_raw_0x07c6: u8,
    pub fan_table: DualFanTable,
    pub written_registers: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResetCurveResult {
    pub mode: PresetMode,
    pub mode_code: u8,
    pub reset: bool,
    pub fan_table: DualFanTable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryModeResult {
    pub mode: BatteryMode,
    pub register_0x07a6: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyboardResult {
    pub enabled: bool,
    pub brightness: u8,
    pub register_0x078c: u8,
    pub rgb_levels: RgbColor,
}

pub struct HardwareController {
    bus: Arc<dyn EcBus>,
    guard: Arc<SafetyGuard>,
    tx_lock: Mutex<()>,
    poll_interval: Duration,
}

impl HardwareController {
    pub fn new(bus: Arc<dyn EcBus>, guard: Arc<SafetyGuard>) -> Self {
        Self::with_poll_interval(bus, guard, FAN_TABLE_POLL_INTERVAL)
    }

    pub fn with_poll_interval(
        bus: Arc<dyn EcBus>,
        guard: Arc<SafetyGuard>,
        poll_interval: Duration,
    ) -> Self {
        Self {
            bus,
            guard,
            tx_lock: Mutex::new(()),
            poll_interval,
        }
    }

    /// 切换性能模式与可选功耗墙；顺序严格对齐原厂：`0x0751 -> 0x0726 -> PL1/PL2/PL4`。
    pub fn set_performance_mode(
        &self,
        mode: PerfMode,
        pls: Option<PowerLimits>,
    ) -> CoreResult<ModeResult> {
        let validated_pls = match pls {
            Some(p) => Some(validate_power_limits(p.pl1, p.pl2, p.pl4)?),
            None if mode == PerfMode::Custom => {
                return Err(GuardError::new(
                    ErrorCode::InvalidPowerLimits,
                    "custom 模式必须显式提供 pl1、pl2、pl4",
                    400,
                ));
            }
            None => None,
        };

        let _tx = self.tx_lock.lock();
        let current_0751 = self.bus.read_byte(ADDR_MAFAN_CONTROL_BYTE)?;
        let boost_bit = current_0751 & FAN_BOOST_MASK;
        let target_0751 = mode_to_0751_base(mode) | boost_bit;

        self.guard
            .write_byte(ADDR_MAFAN_CONTROL_BYTE, target_0751, "set_performance_mode", true)?;

        let current_0726 = self.bus.read_byte(ADDR_CUSTOM_MODE_FLAG)?;
        let target_0726 = if mode == PerfMode::Custom {
            current_0726 | CUSTOM_MODE_FLAG_MASK
        } else {
            current_0726 & !CUSTOM_MODE_FLAG_MASK
        };
        self.guard
            .write_byte(ADDR_CUSTOM_MODE_FLAG, target_0726, "set_performance_mode", true)?;

        if let Some(p) = validated_pls {
            for (addr, val) in [(ADDR_PL1, p.pl1), (ADDR_PL2, p.pl2), (ADDR_PL4, p.pl4)] {
                self.guard
                    .write_byte(addr, val, "set_performance_mode", true)?;
            }
        }

        let actual_0751 = self.bus.read_byte(ADDR_MAFAN_CONTROL_BYTE)?;
        let actual_0726 = self.bus.read_byte(ADDR_CUSTOM_MODE_FLAG)?;
        if (actual_0751 & !FAN_BOOST_MASK) != (target_0751 & !FAN_BOOST_MASK) {
            return Err(GuardError::new(
                ErrorCode::ReadbackMismatch,
                format!("模式寄存器回读不一致: 目标 0x{target_0751:02X}，实际 0x{actual_0751:02X}"),
                500,
            ));
        }
        if (actual_0726 & CUSTOM_MODE_FLAG_MASK) != (target_0726 & CUSTOM_MODE_FLAG_MASK) {
            return Err(GuardError::new(
                ErrorCode::ReadbackMismatch,
                "0x0726 Bit7 自定义标志回读不一致",
                500,
            ));
        }
        let actual_pls = PowerLimits {
            pl1: self.bus.read_byte(ADDR_PL1)?,
            pl2: self.bus.read_byte(ADDR_PL2)?,
            pl4: self.bus.read_byte(ADDR_PL4)?,
        };
        if let Some(expected) = validated_pls
            && actual_pls != expected
        {
            return Err(GuardError::new(
                ErrorCode::ReadbackMismatch,
                "功耗墙寄存器回读不一致",
                500,
            ));
        }

        Ok(ModeResult {
            mode: decode_mode(actual_0751, actual_0726),
            requested_mode: mode,
            register_0x0751: actual_0751,
            custom_flag_0x0726: actual_0726,
            fan_boost: (actual_0751 & FAN_BOOST_MASK) != 0,
            power_limits_written: validated_pls.is_some(),
            power_limits: actual_pls,
        })
    }

    pub fn set_fan_boost(&self, enabled: bool) -> CoreResult<FanBoostResult> {
        let _tx = self.tx_lock.lock();
        let current = self.bus.read_byte(ADDR_MAFAN_CONTROL_BYTE)?;
        let target = if enabled {
            current | FAN_BOOST_MASK
        } else {
            current & !FAN_BOOST_MASK
        };
        self.guard
            .write_byte(ADDR_MAFAN_CONTROL_BYTE, target, "set_fan_boost", true)?;
        let actual = self.bus.read_byte(ADDR_MAFAN_CONTROL_BYTE)?;
        let actual_0726 = self.bus.read_byte(ADDR_CUSTOM_MODE_FLAG)?;
        Ok(FanBoostResult {
            enabled: (actual & FAN_BOOST_MASK) != 0,
            register_0x0751: actual,
            mode: decode_mode(actual, actual_0726),
        })
    }

    pub fn set_fan_curve(
        &self,
        cpu_points: &[FanPoint],
        gpu_points: &[FanPoint],
        enable: bool,
    ) -> CoreResult<FanCurveResult> {
        let cpu = validate_fan_curve(cpu_points, "CPU")?;
        let gpu = validate_fan_curve(gpu_points, "GPU")?;
        let table = DualFanTable { cpu, gpu };
        let plan = fan_curve_to_ec_plan(&table)?;

        let _tx = self.tx_lock.lock();
        let raw_7c6 = self.bus.read_byte(ADDR_AP_OEM_BYTE6)?;
        self.guard.write_byte(
            ADDR_AP_OEM_BYTE6,
            raw_7c6 & !RAMFAN1P5_ENABLE_MASK,
            "set_fan_curve",
            true,
        )?;
        for step in &plan {
            self.guard
                .write_byte(step.addr, step.value, "set_fan_curve", true)?;
        }

        let should_enable = if enable {
            let first = self.bus.read_byte(0x0F00)?;
            let second = self.bus.read_byte(0x0F01)?;
            first != 0 || second != 0
        } else {
            false
        };
        let current_7c6 = self.bus.read_byte(ADDR_AP_OEM_BYTE6)?;
        let target_7c6 = (current_7c6 & !RAMFAN1P5_ENABLE_MASK)
            | if should_enable {
                RAMFAN1P5_ENABLE_MASK
            } else {
                0
            };
        self.guard
            .write_byte(ADDR_AP_OEM_BYTE6, target_7c6, "set_fan_curve", true)?;

        let actual_7c6 = self.bus.read_byte(ADDR_AP_OEM_BYTE6)?;
        let table_addrs: Vec<u16> = (0x0F00u16..=0x0F5Fu16).collect();
        let curve_regs = self.bus.read_block(&table_addrs)?;
        Ok(FanCurveResult {
            enabled: (actual_7c6 & RAMFAN1P5_ENABLE_MASK) != 0,
            enable_requested: enable,
            ramfan1p5_raw_0x07c6: actual_7c6,
            fan_table: decode_fan_curve_from_ec(&curve_regs),
            written_registers: plan.len(),
        })
    }

    pub fn reset_fan_curve_default(&self, mode: PresetMode) -> CoreResult<ResetCurveResult> {
        let mode_code = mode.reset_code();
        let _tx = self.tx_lock.lock();
        self.guard.write_byte(
            ADDR_FAN_TABLE_CTRL,
            mode_code,
            "reset_fan_curve_default",
            false,
        )?;
        self.guard.write_byte(
            ADDR_FAN_TABLE_STATUS1,
            FAN_TABLE_MAGIC1,
            "reset_fan_curve_default",
            false,
        )?;
        self.guard.write_byte(
            ADDR_FAN_TABLE_STATUS2,
            FAN_TABLE_MAGIC2,
            "reset_fan_curve_default",
            false,
        )?;

        let mut ready = false;
        for _ in 0..FAN_TABLE_POLL_ATTEMPTS {
            if !self.poll_interval.is_zero() {
                std::thread::sleep(self.poll_interval);
            }
            let s1 = self.bus.read_byte(ADDR_FAN_TABLE_STATUS1)?;
            let s2 = self.bus.read_byte(ADDR_FAN_TABLE_STATUS2)?;
            if s1 != FAN_TABLE_MAGIC1 && s2 != FAN_TABLE_MAGIC2 {
                ready = true;
                break;
            }
        }
        if !ready {
            return Err(GuardError::new(
                ErrorCode::FanTableTimeout,
                "默认风扇表刷新超时（EC 未退出魔法状态）",
                504,
            ));
        }

        let table_addrs: Vec<u16> = (0x0F00u16..=0x0F5Fu16).collect();
        let curve_regs = self.bus.read_block(&table_addrs)?;
        Ok(ResetCurveResult {
            mode,
            mode_code,
            reset: true,
            fan_table: decode_fan_curve_from_ec(&curve_regs),
        })
    }

    pub fn set_battery_mode(&self, mode: BatteryMode) -> CoreResult<BatteryModeResult> {
        let _tx = self.tx_lock.lock();
        let current = self.bus.read_byte(ADDR_AP_OEM_BYTE4)?;
        let target = (current & !BATTERY_MODE_MASK) | mode.bits();
        self.guard
            .write_byte(ADDR_AP_OEM_BYTE4, target, "set_battery_mode", true)?;
        let actual = self.bus.read_byte(ADDR_AP_OEM_BYTE4)?;
        Ok(BatteryModeResult {
            mode,
            register_0x07a6: actual,
        })
    }

    /// 分项开放的单区键盘基础控制：仅读写 `0x078C`（Bit1 开关 + Bits7:5 亮度档位，忽略 EC 自动清零的 Bit4）。
    pub fn set_keyboard_basic(&self, enabled: bool, brightness: u8) -> CoreResult<KeyboardResult> {
        if brightness > 4 {
            return Err(GuardError::new(
                ErrorCode::InvalidArgument,
                "brightness 必须是 0..=4 的整数",
                400,
            ));
        }
        let _tx = self.tx_lock.lock();
        let raw = self.bus.read_byte(ADDR_SINGLEKBL_ENABLE)?;
        let cur_brightness = (raw & KEYBOARD_BRIGHTNESS_MASK) >> KEYBOARD_BRIGHTNESS_SHIFT;
        let target = if cur_brightness == brightness {
            // 仅改开关且档位未变：纯读改写 Bit1（保留 Bits7:5、Bits3:2、Bit0）。
            if enabled {
                raw & !KEYBOARD_POWER_DISABLE_MASK
            } else {
                raw | KEYBOARD_POWER_DISABLE_MASK
            }
        } else {
            // 调整亮度档位：按原厂规则置 Bit4=1 触发 EC 生效并保留低位。
            build_singlezone_enable(raw, enabled, brightness)?
        };

        // 实机 EC 消费后会立即自动清零 Bit4，故关闭精确回读并改用忽略 Bit4 的掩码校验。
        self.guard
            .write_byte(ADDR_SINGLEKBL_ENABLE, target, "set_keyboard_basic", false)?;
        let actual = self.bus.read_byte(ADDR_SINGLEKBL_ENABLE)?;
        let verify_mask = !KEYBOARD_VALID_FLAG_MASK;
        if (actual & verify_mask) != (target & verify_mask) {
            return Err(GuardError::new(
                ErrorCode::ReadbackMismatch,
                format!(
                    "0x078C 回读不一致（忽略 Bit4 自动清零）: 写入 0x{target:02X}，回读 0x{actual:02X}"
                ),
                500,
            )
            .with_action("set_keyboard_basic"));
        }

        Ok(KeyboardResult {
            enabled,
            brightness,
            register_0x078c: actual,
            rgb_levels: RgbColor { r: 0, g: 0, b: 0 },
        })
    }

    /// 单区键盘完整背光写入（含 RGB）：当前 `0x0767` 与 `0x0769..=0x076B` 仍在 `UNVERIFIED` 列表，必被护栏拦截。
    pub fn set_keyboard_backlight(
        &self,
        enabled: bool,
        brightness: u8,
        rgb: RgbColor,
    ) -> CoreResult<KeyboardResult> {
        if brightness > 4 {
            return Err(GuardError::new(
                ErrorCode::InvalidArgument,
                "brightness 必须是 0..=4 的整数",
                400,
            ));
        }
        let levels = rgb_to_singlezone_levels(rgb);
        let _tx = self.tx_lock.lock();
        // 原子保护：RGB 通道未验证，先经 guard 校验并记录 Denied 审计，避免先写 0x078C 再半途失败。
        self.guard
            .write_byte(ADDR_RGB_R, levels.0, "set_keyboard_backlight", true)?;
        let raw = self.guard.safe_read(ADDR_SINGLEKBL_ENABLE).unwrap_or(0);
        let target = build_singlezone_enable(raw, enabled, brightness)?;
        self.guard
            .write_byte(ADDR_SINGLEKBL_ENABLE, target, "set_keyboard_backlight", true)?;
        for (addr, val) in [
            (ADDR_RGB_R, levels.0),
            (ADDR_RGB_G, levels.1),
            (ADDR_RGB_B, levels.2),
        ] {
            self.guard
                .write_byte(addr, val, "set_keyboard_backlight", true)?;
        }
        let trig_raw = self.guard.safe_read(ADDR_TRIGGER_BYTE).unwrap_or(0);
        self.guard.write_byte(
            ADDR_TRIGGER_BYTE,
            trig_raw | KEYBOARD_TRIGGER_RGB_MASK,
            "set_keyboard_backlight",
            true,
        )?;
        let actual = self.bus.read_byte(ADDR_SINGLEKBL_ENABLE)?;
        Ok(KeyboardResult {
            enabled,
            brightness,
            register_0x078c: actual,
            rgb_levels: RgbColor {
                r: levels.0,
                g: levels.1,
                b: levels.2,
            },
        })
    }

    /// 退出保护钩子：仅将软件写锁重新置回只读，绝不在退出/崩溃路径盲写 EC。
    pub fn try_safe_shutdown(&self) {
        if !self.guard.is_read_only() {
            let _ = self.guard.set_read_only(true, None);
        }
    }
}
