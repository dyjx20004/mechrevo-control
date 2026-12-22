//! Windows 原生系统遥测（CPU / 内存 / 电池）与原厂冲突进程检测。

use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

pub const OEM_CONFLICT_PROCESS_NAMES: &[&str] = &[
    "GCUService.exe",
    "GamingCenter3_Cross.exe",
    "GCUBridge.exe",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub total_mb: Option<f64>,
    pub used_mb: Option<f64>,
    pub available_mb: Option<f64>,
    pub percent: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PowerStatus {
    pub ac_online: Option<bool>,
    pub battery_flag: Option<u8>,
    pub charging: Option<bool>,
    pub battery_life_percent_windows: Option<u8>,
    pub battery_life_time_s: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatteryStatus {
    pub percent: Option<u8>,
    pub source: Option<String>,
    pub ac_online: Option<bool>,
    pub charging: Option<bool>,
    pub battery_flag: Option<u8>,
    pub battery_life_time_s: Option<u32>,
}

pub trait ProcessLister: Send + Sync {
    fn list_process_names(&self) -> Result<Vec<String>, String>;
}

#[cfg(windows)]
mod win_sys {
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::GetSystemTimes;

    use super::{MemoryInfo, PowerStatus};

    struct OwnedHandle(HANDLE);

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: 句柄由 CreateToolhelp32Snapshot 创建且仅在此释放一次。
                let _ = unsafe { CloseHandle(self.0) };
                self.0 = INVALID_HANDLE_VALUE;
            }
        }
    }

    fn ft_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    pub fn read_cpu_times() -> Option<(u64, u64, u64)> {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: 传入三个有效栈变量指针。
        let ok = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
        ok.ok()?;
        Some((ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user)))
    }

    pub fn memory_info() -> MemoryInfo {
        let mut st = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: dwLength 已设为结构体精确字节大小。
        if unsafe { GlobalMemoryStatusEx(&mut st) }.is_err() {
            return MemoryInfo::default();
        }
        let total = st.ullTotalPhys;
        let avail = st.ullAvailPhys;
        let used = total.saturating_sub(avail);
        let mib = 1024.0 * 1024.0;
        let pct = if total > 0 {
            (((used as f64 / total as f64) * 100.0) * 10.0).round() / 10.0
        } else {
            0.0
        };
        MemoryInfo {
            total_mb: Some(((total as f64 / mib) * 10.0).round() / 10.0),
            used_mb: Some(((used as f64 / mib) * 10.0).round() / 10.0),
            available_mb: Some(((avail as f64 / mib) * 10.0).round() / 10.0),
            percent: Some(pct),
        }
    }

    pub fn power_status() -> PowerStatus {
        let mut st = SYSTEM_POWER_STATUS::default();
        // SAFETY: 传入有效栈结构体指针。
        if unsafe { GetSystemPowerStatus(&mut st) }.is_err() {
            return PowerStatus::default();
        }
        let ac_online = match st.ACLineStatus {
            1 => Some(true),
            0 => Some(false),
            _ => None,
        };
        let charging = if st.BatteryFlag == 255 {
            None
        } else {
            Some((st.BatteryFlag & 0x08) != 0)
        };
        let win_pct = if st.BatteryLifePercent <= 100 {
            Some(st.BatteryLifePercent)
        } else {
            None
        };
        let life_time = if st.BatteryLifeTime != u32::MAX {
            Some(st.BatteryLifeTime)
        } else {
            None
        };
        PowerStatus {
            ac_online,
            battery_flag: Some(st.BatteryFlag),
            charging,
            battery_life_percent_windows: win_pct,
            battery_life_time_s: life_time,
        }
    }

    pub fn list_process_names() -> Result<Vec<String>, String> {
        // SAFETY: 无指针入参，成功返回有效快照句柄。
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
            .map_err(|e| format!("CreateToolhelp32Snapshot 失败: {e}"))?;
        if snap.is_invalid() {
            return Err("CreateToolhelp32Snapshot 返回无效句柄".to_string());
        }
        let owned = OwnedHandle(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut names = Vec::new();
        // SAFETY: entry.dwSize 已正确初始化，owned.0 为有效快照句柄。
        if unsafe { Process32FirstW(owned.0, &mut entry) }.is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                if len > 0 {
                    names.push(String::from_utf16_lossy(&entry.szExeFile[..len]));
                }
                // SAFETY: 同上。
                if unsafe { Process32NextW(owned.0, &mut entry) }.is_err() {
                    break;
                }
            }
        }
        Ok(names)
    }
}

pub struct SystemReader {
    prev_cpu_times: Mutex<Option<(u64, u64, u64)>>,
    process_lister: Option<Arc<dyn ProcessLister>>,
}

impl Default for SystemReader {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemReader {
    pub fn new() -> Self {
        Self {
            prev_cpu_times: Mutex::new(None),
            process_lister: None,
        }
    }

    pub fn with_process_lister(lister: Arc<dyn ProcessLister>) -> Self {
        Self {
            prev_cpu_times: Mutex::new(None),
            process_lister: Some(lister),
        }
    }

    pub fn logical_cpus(&self) -> usize {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(0)
    }

    pub fn cpu_usage(&self) -> f64 {
        #[cfg(windows)]
        {
            let Some(sample) = win_sys::read_cpu_times() else {
                return 0.0;
            };
            let mut prev_slot = self.prev_cpu_times.lock();
            let prev = *prev_slot;
            *prev_slot = Some(sample);
            let Some(prev) = prev else {
                return 0.0;
            };
            let Some(d_idle) = sample.0.checked_sub(prev.0) else {
                return 0.0;
            };
            let Some(d_kernel) = sample.1.checked_sub(prev.1) else {
                return 0.0;
            };
            let Some(d_user) = sample.2.checked_sub(prev.2) else {
                return 0.0;
            };
            let total = d_kernel.saturating_add(d_user);
            if total == 0 {
                return 0.0;
            }
            let usage = (100.0 * (1.0 - (d_idle as f64 / total as f64))).clamp(0.0, 100.0);
            (usage * 100.0).round() / 100.0
        }
        #[cfg(not(windows))]
        {
            0.0
        }
    }

    pub fn memory_info(&self) -> MemoryInfo {
        #[cfg(windows)]
        {
            win_sys::memory_info()
        }
        #[cfg(not(windows))]
        {
            MemoryInfo::default()
        }
    }

    pub fn power_status(&self) -> PowerStatus {
        #[cfg(windows)]
        {
            win_sys::power_status()
        }
        #[cfg(not(windows))]
        {
            PowerStatus::default()
        }
    }

    pub fn battery_status(&self, ec_percent: Option<u8>) -> BatteryStatus {
        let power = self.power_status();
        let (percent, source) = match ec_percent {
            Some(p) if p <= 100 => (Some(p), Some("ec:0x04AB".to_string())),
            _ => match power.battery_life_percent_windows {
                Some(p) if p <= 100 => (Some(p), Some("GetSystemPowerStatus".to_string())),
                _ => (None, None),
            },
        };
        BatteryStatus {
            percent,
            source,
            ac_online: power.ac_online,
            charging: power.charging,
            battery_flag: power.battery_flag,
            battery_life_time_s: power.battery_life_time_s,
        }
    }

    pub fn list_process_names(&self) -> Result<Vec<String>, String> {
        if let Some(lister) = &self.process_lister {
            return lister.list_process_names();
        }
        #[cfg(windows)]
        {
            win_sys::list_process_names()
        }
        #[cfg(not(windows))]
        {
            Ok(Vec::new())
        }
    }

    pub fn detect_conflicts(&self) -> Result<Vec<String>, String> {
        let running = self.list_process_names()?;
        let lower: std::collections::HashSet<String> =
            running.into_iter().map(|s| s.to_ascii_lowercase()).collect();
        let mut conflicts = Vec::new();
        for &canonical in OEM_CONFLICT_PROCESS_NAMES {
            if lower.contains(&canonical.to_ascii_lowercase()) {
                conflicts.push(canonical.to_string());
            }
        }
        Ok(conflicts)
    }
}
