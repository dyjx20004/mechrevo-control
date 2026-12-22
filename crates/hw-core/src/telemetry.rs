//! 实时遥测与当前 EC 可控状态聚合快照。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::ec_bus::EcBus;
use crate::error::CoreResult;
use crate::guard::SafetyGuard;
use crate::nvml::{GpuTelemetrySource, NvmlReport};
use crate::registers::{
    ADDR_AP_OEM_BYTE4, ADDR_AP_OEM_BYTE6, ADDR_BATTERY_CYCLE_HI, ADDR_BATTERY_CYCLE_LO,
    ADDR_BATTERY_RSOC, ADDR_BATTERY_TEMP, ADDR_BATTERY_TEMP_HI, ADDR_CPU_FAN_RPM_HI,
    ADDR_CPU_FAN_RPM_LO, ADDR_CPU_TEMP_CANDIDATE, ADDR_CUSTOM_MODE_FLAG, ADDR_DEFAULT_PL_GAMING,
    ADDR_DEFAULT_PL_OFFICE, ADDR_DEFAULT_PL_TURBO, ADDR_GPU_FAN_RPM_HI, ADDR_GPU_FAN_RPM_LO,
    ADDR_GPU_TEMP_CANDIDATE, ADDR_MAFAN_CONTROL_BYTE, ADDR_MYFANCCI_MODE_INDEX, ADDR_PL1, ADDR_PL2,
    ADDR_PL4, ADDR_PROJECT_ID, ADDR_RGB_B, ADDR_RGB_G, ADDR_RGB_R, ADDR_SINGLEKBL_ENABLE,
    ADDR_SUPPORT_BYTE6, ADDR_TRIGGER_BYTE, BatteryMode, CUSTOM_MODE_FLAG_MASK, DualFanTable,
    FAN_BOOST_MASK, KEYBOARD_BRIGHTNESS_MASK, KEYBOARD_BRIGHTNESS_SHIFT,
    KEYBOARD_POWER_DISABLE_MASK, KEYBOARD_VALID_FLAG_MASK, OBSERVED_KEYBOARD_REGISTER_0X078C,
    PerfMode, PowerLimits, PresetMode, ProtocolStatus, RAMFAN1P5_ENABLE_MASK,
    RAMFAN1P5_SUPPORT_MASK, RgbColor, combine_le_u16, combine_rpm, decode_fan_curve_from_ec,
    decode_sbs_temp_c, default_fan_table, default_power_limits,
};
use crate::sys::{
    BatteryDeepInfo, BatteryStatus, DiskTelemetry, MemoryInfo, SystemHardwareInfo, SystemReader,
};

pub const TELEMETRY_ADDRS: &[u16] = &[
    ADDR_PROJECT_ID,
    ADDR_CPU_TEMP_CANDIDATE,
    ADDR_GPU_TEMP_CANDIDATE,
    ADDR_CPU_FAN_RPM_HI,
    ADDR_CPU_FAN_RPM_LO,
    ADDR_GPU_FAN_RPM_HI,
    ADDR_GPU_FAN_RPM_LO,
    ADDR_BATTERY_RSOC,
    ADDR_BATTERY_TEMP,
    ADDR_BATTERY_TEMP_HI,
    ADDR_BATTERY_CYCLE_LO,
    ADDR_BATTERY_CYCLE_HI,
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
];

fn state_addrs() -> Vec<u16> {
    let mut addrs = Vec::with_capacity(TELEMETRY_ADDRS.len() + 1 + 12 + 96);
    addrs.extend_from_slice(TELEMETRY_ADDRS);
    addrs.push(ADDR_MYFANCCI_MODE_INDEX);
    addrs.extend_from_slice(&ADDR_DEFAULT_PL_GAMING);
    addrs.extend_from_slice(&ADDR_DEFAULT_PL_OFFICE);
    addrs.extend_from_slice(&ADDR_DEFAULT_PL_TURBO);
    addrs.extend(0x0F00u16..=0x0F5Fu16);
    addrs
}

/// 零第三方依赖 UTC ISO-8601 时间戳格式化（`YYYY-MM-DDTHH:MM:SSZ`）。
pub fn now_iso_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_unix_utc(secs)
}

pub fn format_unix_utc(secs: u64) -> String {
    // Howard Hinnant civil_from_days 算法
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let h = rem / 3600;
    let m = (rem % 3600) / 60;
    let s = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if mo <= 2 { 1 } else { 0 };
    format!("{year:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

pub fn decode_mode(raw_0751: u8, raw_0726: u8) -> Option<PerfMode> {
    if (raw_0726 & CUSTOM_MODE_FLAG_MASK) != 0 {
        return Some(PerfMode::Custom);
    }
    let base = (raw_0751 & 0xF0) & !FAN_BOOST_MASK;
    match base {
        0xA0 => Some(PerfMode::Office),
        0x10 => Some(PerfMode::Turbo),
        0x00 => Some(PerfMode::Gaming),
        _ => None,
    }
}

pub fn decode_battery_mode(raw: u8) -> Option<BatteryMode> {
    match raw & 0x30 {
        0x00 => Some(BatteryMode::High),
        0x10 => Some(BatteryMode::Middle),
        0x20 => Some(BatteryMode::Low),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyboardState {
    pub raw_0x078c: u8,
    pub raw_hex: String,
    pub enabled: bool,
    pub power_disabled: bool,
    pub brightness: u8,
    pub brightness_in_range_0_4: bool,
    pub setter_valid_flag_bit4: bool,
    pub rgb_levels: RgbColor,
    pub trigger_raw_0x0767: u8,
    pub protocol_status: ProtocolStatus,
    pub write_blocked: bool,
    pub observed_register_0x078c: u8,
}

pub fn decode_keyboard(raw: u8, rgb_levels: RgbColor, trigger_raw: u8) -> KeyboardState {
    let brightness = (raw & KEYBOARD_BRIGHTNESS_MASK) >> KEYBOARD_BRIGHTNESS_SHIFT;
    let power_disabled = (raw & KEYBOARD_POWER_DISABLE_MASK) != 0;
    KeyboardState {
        raw_0x078c: raw,
        raw_hex: format!("0x{raw:02X}"),
        enabled: !power_disabled,
        power_disabled,
        brightness,
        brightness_in_range_0_4: brightness <= 4,
        setter_valid_flag_bit4: (raw & KEYBOARD_VALID_FLAG_MASK) != 0,
        rgb_levels,
        trigger_raw_0x0767: trigger_raw,
        protocol_status: ProtocolStatus::Unverified,
        write_blocked: true,
        observed_register_0x078c: OBSERVED_KEYBOARD_REGISTER_0X078C,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefaultPlEntry {
    pub pl1: u8,
    pub pl2: u8,
    pub pl4: u8,
    pub dstate: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RamFan1p5State {
    pub enabled: bool,
    pub raw_0x07c6: u8,
    pub enable_mask: u8,
    pub support: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtocolVerification {
    pub temperature_registers: ProtocolStatus,
    pub keyboard_0x078c: ProtocolStatus,
    pub myfancci_0x07ab: ProtocolStatus,
    pub ramfan1p5_0x07c6_bit2: ProtocolStatus,
    pub fan_curve_duty_scale_2: ProtocolStatus,
    pub gpu_fan_high_0x046c_low_0x046b: ProtocolStatus,
    pub fan_table_hysteresis_physical_direction: ProtocolStatus,
}

impl Default for ProtocolVerification {
    fn default() -> Self {
        Self {
            temperature_registers: ProtocolStatus::Unverified,
            keyboard_0x078c: ProtocolStatus::Unverified,
            myfancci_0x07ab: ProtocolStatus::Unverified,
            ramfan1p5_0x07c6_bit2: ProtocolStatus::Verified,
            fan_curve_duty_scale_2: ProtocolStatus::Verified,
            gpu_fan_high_0x046c_low_0x046b: ProtocolStatus::Verified,
            fan_table_hysteresis_physical_direction: ProtocolStatus::InferredStaticOnly,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub timestamp: String,
    pub bus_mode: String,
    pub cpu_temp: u8,
    pub cpu_temp_c: Option<f64>,
    pub ec_cpu_temp_candidate: u8,
    pub cpu_temp_verified: bool,
    pub cpu_temp_source: String,
    pub cpu_usage: f64,
    pub cpu_logical_cores: usize,
    pub gpu_temp: u32,
    pub gpu_temp_verified: bool,
    pub gpu_temp_source: String,
    pub gpu_available: bool,
    pub nvml: NvmlReport,
    pub cpu_fan_rpm: u16,
    pub gpu_fan_rpm: u16,
    pub memory: MemoryInfo,
    pub battery: BatteryStatus,
    pub battery_deep: BatteryDeepInfo,
    pub battery_ec_temp_c: Option<f64>,
    pub battery_cycle_count: Option<u16>,
    pub disks: Vec<DiskTelemetry>,
    pub ec_gpu_temp_candidate: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceState {
    pub project_id: u8,
    pub mode: Option<PerfMode>,
    pub mode_register_0x0751: u8,
    pub custom_mode_flag_0x0726: u8,
    pub fan_boost: bool,
    pub power_limits: PowerLimits,
    pub default_power_limits: BTreeMap<String, DefaultPlEntry>,
    pub official_power_limit_reference: BTreeMap<String, PowerLimits>,
    pub battery_mode: Option<BatteryMode>,
    pub battery_register_0x07a6: u8,
    pub keyboard: KeyboardState,
    pub ramfan1p5: RamFan1p5State,
    pub myfancci_mode_index_0x07ab: u8,
    pub fan_table: DualFanTable,
    pub default_fan_tables: BTreeMap<String, DualFanTable>,
    pub protocol_verification: ProtocolVerification,
    pub read_only: bool,
    pub write_capable: bool,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthSnapshot {
    pub status: String,
    pub mode: String,
    pub read_only: bool,
    pub write_capable: bool,
    pub project_id: Option<u8>,
    pub driver_ok: bool,
    pub nvml_ok: bool,
    pub conflicts: Vec<String>,
    pub error: Option<String>,
}

pub struct TelemetryService {
    bus: Arc<dyn EcBus>,
    nvml: Option<Arc<dyn GpuTelemetrySource>>,
    sys_reader: Arc<SystemReader>,
    disk_cache: Mutex<Option<(Instant, Vec<DiskTelemetry>)>>,
}

const DISK_POLL_INTERVAL: Duration = Duration::from_secs(10);

impl TelemetryService {
    pub fn new(
        bus: Arc<dyn EcBus>,
        nvml: Option<Arc<dyn GpuTelemetrySource>>,
        sys_reader: Arc<SystemReader>,
    ) -> Self {
        Self {
            bus,
            nvml,
            sys_reader,
            disk_cache: Mutex::new(None),
        }
    }

    /// 获取静态系统硬件画像（Mock 模式返回 GM5HG0A 默认参考信息）。
    pub fn hardware_info(&self) -> SystemHardwareInfo {
        if self.bus.is_mock() {
            return SystemHardwareInfo {
                manufacturer: "MECHREVO".to_string(),
                product_name: "Yilong15Pro (GM5HG0A Mock)".to_string(),
                baseboard: "GM5HG0A".to_string(),
                bios_version: "N.1.14MRO00".to_string(),
                bios_date: "04/18/2024".to_string(),
                cpu_name: "AMD Ryzen 7 8845H w/ Radeon 780M Graphics".to_string(),
                cpu_base_mhz: Some(3801),
            };
        }
        self.sys_reader.hardware_info()
    }

    fn read_disks_cached(&self) -> Vec<DiskTelemetry> {
        if self.bus.is_mock() {
            return vec![
                DiskTelemetry {
                    index: 0,
                    model: "Mock NVMe SSD 1TB".to_string(),
                    temperature_c: Some(40),
                },
                DiskTelemetry {
                    index: 1,
                    model: "Mock NVMe SSD 2TB".to_string(),
                    temperature_c: None,
                },
            ];
        }
        let mut cache = self.disk_cache.lock();
        if let Some((ts, ref cached)) = *cache
            && ts.elapsed() < DISK_POLL_INTERVAL
        {
            return cached.clone();
        }
        let fresh = self.sys_reader.disk_telemetry();
        *cache = Some((Instant::now(), fresh.clone()));
        fresh
    }

    pub fn get_health(&self, guard: &SafetyGuard) -> HealthSnapshot {
        let mut driver_ok = self.bus.driver_ok();
        let mut project_id = None;
        let mut error = self.bus.open_error();
        if driver_ok {
            match self.bus.read_byte(ADDR_PROJECT_ID) {
                Ok(pid) => project_id = Some(pid),
                Err(e) => {
                    driver_ok = false;
                    error = Some(e.to_string());
                }
            }
        }
        let nvml_ok = self
            .nvml
            .as_ref()
            .map(|n| n.available())
            .unwrap_or(false);
        let conflicts = guard.detect_conflicts_best_effort();
        HealthSnapshot {
            status: if driver_ok {
                "ok".to_string()
            } else {
                "degraded".to_string()
            },
            mode: self.bus.mode_name().to_string(),
            read_only: guard.is_read_only(),
            write_capable: self.bus.write_capable(),
            project_id,
            driver_ok,
            nvml_ok,
            conflicts,
            error,
        }
    }

    pub fn get_telemetry(&self) -> CoreResult<TelemetrySnapshot> {
        let ec = self.bus.read_block(TELEMETRY_ADDRS)?;
        let cpu_fan_rpm = combine_rpm(ec[&ADDR_CPU_FAN_RPM_HI], ec[&ADDR_CPU_FAN_RPM_LO]);
        // GPU 副风扇地址为非连续降序：高字节 0x046C，低字节 0x046B。
        let gpu_fan_rpm = combine_rpm(ec[&ADDR_GPU_FAN_RPM_HI], ec[&ADDR_GPU_FAN_RPM_LO]);
        let cpu_candidate = ec[&ADDR_CPU_TEMP_CANDIDATE];
        let gpu_candidate = ec[&ADDR_GPU_TEMP_CANDIDATE];

        let nv = self
            .nvml
            .as_ref()
            .map(|n| n.read())
            .unwrap_or_else(|| NvmlReport::unavailable(None, "NVML 读取器未初始化"));
        let (gpu_temp, gpu_temp_verified, gpu_temp_source) = match nv.temperature_c {
            Some(t) if nv.available => (t, true, "nvml".to_string()),
            _ => (
                u32::from(gpu_candidate),
                false,
                "ec_candidate:0x044F".to_string(),
            ),
        };

        let (cpu_temp, cpu_temp_c, cpu_temp_verified, cpu_temp_source) = if !self.bus.is_mock()
            && let Some(c) = self.sys_reader.cpu_thermal_zone_temp_c()
        {
            (
                c.round().clamp(0.0, 255.0) as u8,
                Some(c),
                true,
                "pdh:thermal_zone".to_string(),
            )
        } else {
            (
                cpu_candidate,
                Some(f64::from(cpu_candidate)),
                false,
                "ec_candidate:0x043E".to_string(),
            )
        };

        let battery_deep = if self.bus.is_mock() {
            BatteryDeepInfo {
                designed_capacity_mwh: Some(80_080),
                full_charged_capacity_mwh: Some(77_200),
                health_percent: Some(96.4),
                voltage_mv: Some(17_120),
                rate_mw: Some(0),
            }
        } else {
            self.sys_reader.battery_deep_info()
        };

        let disks = self.read_disks_cached();

        Ok(TelemetrySnapshot {
            timestamp: now_iso_utc(),
            bus_mode: self.bus.mode_name().to_string(),
            cpu_temp,
            cpu_temp_c,
            ec_cpu_temp_candidate: cpu_candidate,
            cpu_temp_verified,
            cpu_temp_source,
            cpu_usage: self.sys_reader.cpu_usage(),
            cpu_logical_cores: self.sys_reader.logical_cpus(),
            gpu_temp,
            gpu_temp_verified,
            gpu_temp_source,
            gpu_available: nv.available,
            nvml: nv,
            cpu_fan_rpm,
            gpu_fan_rpm,
            memory: self.sys_reader.memory_info(),
            battery: self
                .sys_reader
                .battery_status(Some(ec[&ADDR_BATTERY_RSOC])),
            battery_deep,
            battery_ec_temp_c: decode_sbs_temp_c(
                ec[&ADDR_BATTERY_TEMP],
                ec[&ADDR_BATTERY_TEMP_HI],
            ),
            battery_cycle_count: {
                let c = combine_le_u16(
                    ec[&ADDR_BATTERY_CYCLE_LO],
                    ec[&ADDR_BATTERY_CYCLE_HI],
                );
                (c != u16::MAX).then_some(c)
            },
            disks,
            ec_gpu_temp_candidate: gpu_candidate,
        })
    }

    pub fn get_state(&self, guard: &SafetyGuard) -> CoreResult<DeviceState> {
        let addrs = state_addrs();
        let ec = self.bus.read_block(&addrs)?;
        let raw_0751 = ec[&ADDR_MAFAN_CONTROL_BYTE];
        let raw_0726 = ec[&ADDR_CUSTOM_MODE_FLAG];

        let mut default_pls = BTreeMap::new();
        for (name, arr) in [
            ("gaming", ADDR_DEFAULT_PL_GAMING),
            ("office", ADDR_DEFAULT_PL_OFFICE),
            ("turbo", ADDR_DEFAULT_PL_TURBO),
        ] {
            default_pls.insert(
                name.to_string(),
                DefaultPlEntry {
                    pl1: ec[&arr[0]],
                    pl2: ec[&arr[1]],
                    pl4: ec[&arr[2]],
                    dstate: ec[&arr[3]],
                },
            );
        }

        let mut official_pls = BTreeMap::new();
        let mut default_tables = BTreeMap::new();
        for preset in [PresetMode::Office, PresetMode::Gaming, PresetMode::Turbo] {
            official_pls.insert(preset.as_str().to_string(), default_power_limits(preset));
            default_tables.insert(preset.as_str().to_string(), default_fan_table(preset));
        }

        let keyboard = decode_keyboard(
            ec[&ADDR_SINGLEKBL_ENABLE],
            RgbColor {
                r: ec[&ADDR_RGB_R],
                g: ec[&ADDR_RGB_G],
                b: ec[&ADDR_RGB_B],
            },
            ec[&ADDR_TRIGGER_BYTE],
        );

        Ok(DeviceState {
            project_id: ec[&ADDR_PROJECT_ID],
            mode: decode_mode(raw_0751, raw_0726),
            mode_register_0x0751: raw_0751,
            custom_mode_flag_0x0726: raw_0726,
            fan_boost: (raw_0751 & FAN_BOOST_MASK) != 0,
            power_limits: PowerLimits {
                pl1: ec[&ADDR_PL1],
                pl2: ec[&ADDR_PL2],
                pl4: ec[&ADDR_PL4],
            },
            default_power_limits: default_pls,
            official_power_limit_reference: official_pls,
            battery_mode: decode_battery_mode(ec[&ADDR_AP_OEM_BYTE4]),
            battery_register_0x07a6: ec[&ADDR_AP_OEM_BYTE4],
            keyboard,
            ramfan1p5: RamFan1p5State {
                enabled: (ec[&ADDR_AP_OEM_BYTE6] & RAMFAN1P5_ENABLE_MASK) != 0,
                raw_0x07c6: ec[&ADDR_AP_OEM_BYTE6],
                enable_mask: RAMFAN1P5_ENABLE_MASK,
                support: (ec[&ADDR_SUPPORT_BYTE6] & RAMFAN1P5_SUPPORT_MASK) != 0,
            },
            myfancci_mode_index_0x07ab: ec[&ADDR_MYFANCCI_MODE_INDEX],
            fan_table: decode_fan_curve_from_ec(&ec),
            default_fan_tables: default_tables,
            protocol_verification: ProtocolVerification::default(),
            read_only: guard.is_read_only(),
            write_capable: self.bus.write_capable(),
            conflicts: guard.detect_conflicts_best_effort(),
        })
    }
}
