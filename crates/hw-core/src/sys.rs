//! Windows 原生系统遥测（CPU / 内存 / 电池 / Thermal Zone / NVMe 温度 / 硬件画像）与原厂冲突进程检测。

use std::sync::{Arc, OnceLock};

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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BatteryDeepInfo {
    pub designed_capacity_mwh: Option<u32>,
    pub full_charged_capacity_mwh: Option<u32>,
    pub health_percent: Option<f64>,
    pub voltage_mv: Option<u32>,
    pub rate_mw: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiskTelemetry {
    pub index: u32,
    pub model: String,
    pub temperature_c: Option<i16>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SystemHardwareInfo {
    pub manufacturer: String,
    pub product_name: String,
    pub baseboard: String,
    pub bios_version: String,
    pub bios_date: String,
    pub cpu_name: String,
    pub cpu_base_mhz: Option<u32>,
}

/// 将 PDH Thermal Zone 原始开尔文读数转换为保留 1 位小数的摄氏度（合法区间 `0.0..=115.0`）。
pub fn kelvin_to_celsius_checked(raw_k: f64) -> Option<f64> {
    if !raw_k.is_finite() {
        return None;
    }
    let c = raw_k - 273.15;
    if (0.0..=115.0).contains(&c) {
        Some((c * 10.0).round() / 10.0)
    } else {
        None
    }
}

/// 根据满充与设计容量计算电池健康度百分比（保留 1 位小数，限定 `0.0..=120.0`）。
pub fn compute_battery_health_pct(designed: u32, full: u32) -> Option<f64> {
    if designed == 0 || full == 0 || designed == u32::MAX || full == u32::MAX {
        return None;
    }
    let pct = (f64::from(full) / f64::from(designed)) * 100.0;
    if (0.0..=120.0).contains(&pct) {
        Some((pct * 10.0).round() / 10.0)
    } else {
        None
    }
}

pub trait ProcessLister: Send + Sync {
    fn list_process_names(&self) -> Result<Vec<String>, String>;
}

#[cfg(windows)]
mod win_sys {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO, SP_DEVICE_INTERFACE_DATA,
        SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList,
        SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    };
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::{
        IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
        STORAGE_PROPERTY_QUERY, STORAGE_TEMPERATURE_DATA_DESCRIPTOR, StorageDeviceProperty,
        StorageDeviceTemperatureProperty,
    };
    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW,
        PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW,
    };
    use windows::Win32::System::Power::{
        BATTERY_INFORMATION, BATTERY_QUERY_INFORMATION, BATTERY_STATUS, BATTERY_UNKNOWN_RATE,
        BATTERY_UNKNOWN_VOLTAGE, BATTERY_WAIT_STATUS, BatteryInformation, GUID_DEVICE_BATTERY,
        GetSystemPowerStatus, IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_STATUS,
        IOCTL_BATTERY_QUERY_TAG, SYSTEM_POWER_STATUS,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_SZ, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::GetSystemTimes;
    use windows::core::PCWSTR;

    use super::{
        BatteryDeepInfo, DiskTelemetry, MemoryInfo, PowerStatus, SystemHardwareInfo,
        compute_battery_health_pct, kelvin_to_celsius_checked,
    };

    const ERROR_SUCCESS_U32: u32 = 0;

    struct OwnedHandle(HANDLE);

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: 句柄由 Win32 创建函数返回且仅在此释放一次。
                let _ = unsafe { CloseHandle(self.0) };
                self.0 = INVALID_HANDLE_VALUE;
            }
        }
    }

    struct OwnedDevInfo(HDEVINFO);

    impl Drop for OwnedDevInfo {
        fn drop(&mut self) {
            // SAFETY: 由 SetupDiGetClassDevsW 创建且仅释放一次。
            let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }

    struct OwnedRegKey(HKEY);

    impl Drop for OwnedRegKey {
        fn drop(&mut self) {
            // SAFETY: 由 RegOpenKeyExW 打开且仅关闭一次。
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }

    /// 复用型 PDH 查询封装（外层由 `Mutex` 串行化访问）。
    pub struct PdhQuery {
        query: PDH_HQUERY,
        counter: PDH_HCOUNTER,
        scale_tenths: bool,
    }

    // SAFETY: `PdhQuery` 始终保存在 `Mutex<Option<PdhQuery>>` 内，仅单线程独占调用 PDH API。
    unsafe impl Send for PdhQuery {}

    impl Drop for PdhQuery {
        fn drop(&mut self) {
            if !self.query.is_invalid() {
                // SAFETY: 由 `PdhOpenQueryW` 打开且仅在析构时关闭一次。
                let _ = unsafe { PdhCloseQuery(self.query) };
            }
        }
    }

    impl PdhQuery {
        pub fn open_thermal_zone() -> Option<Self> {
            // Windows PDH 实例名大小写敏感，优先尝试 0.1K 高精度计数器，逐条实测可采样性后再返回。
            let candidates = [
                (r"\Thermal Zone Information(\_TZ.TZ01)\High Precision Temperature", true),
                (r"\Thermal Zone Information(\_SB.ECTZ)\High Precision Temperature", true),
                (r"\Thermal Zone Information(\_TZ.TZ01)\Temperature", false),
                (r"\Thermal Zone Information(\_SB.ECTZ)\Temperature", false),
            ];
            for (path, scale_tenths) in candidates {
                let mut query = PDH_HQUERY::default();
                // SAFETY: `query` 为有效输出指针，每次尝试独立开查询避免死计数器污染。
                let open_res = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
                if open_res != ERROR_SUCCESS_U32 || query.is_invalid() {
                    continue;
                }
                let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
                let mut counter = PDH_HCOUNTER::default();
                // SAFETY: `query` 有效，`wide` 以 NUL 结尾。
                let add_res =
                    unsafe { PdhAddEnglishCounterW(query, PCWSTR(wide.as_ptr()), 0, &mut counter) };
                if add_res == ERROR_SUCCESS_U32 && !counter.is_invalid() {
                    let instance = Self {
                        query,
                        counter,
                        scale_tenths,
                    };
                    if instance.read_temp_c().is_some() {
                        return Some(instance);
                    }
                    // 不可采样的计数器随 `instance` 析构自动关闭句柄，继续探测下一条。
                    drop(instance);
                } else {
                    // SAFETY: 添加计数器失败时立即释放查询句柄。
                    let _ = unsafe { PdhCloseQuery(query) };
                }
            }
            None
        }

        fn collect_raw_k(&self) -> Option<f64> {
            // SAFETY: `self.query` 与 `self.counter` 均有效且受外部 Mutex 独占保护。
            if unsafe { PdhCollectQueryData(self.query) } != ERROR_SUCCESS_U32 {
                return None;
            }
            let mut val = PDH_FMT_COUNTERVALUE::default();
            let status = unsafe {
                PdhGetFormattedCounterValue(self.counter, PDH_FMT_DOUBLE, None, &mut val)
            };
            if status != ERROR_SUCCESS_U32 || val.CStatus != 0 {
                return None;
            }
            // SAFETY: 已请求 `PDH_FMT_DOUBLE` 且状态码为成功。
            Some(unsafe { val.Anonymous.doubleValue })
        }

        pub fn read_temp_c(&self) -> Option<f64> {
            let raw = self.collect_raw_k()?;
            let k = if self.scale_tenths { raw / 10.0 } else { raw };
            kelvin_to_celsius_checked(k)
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

    pub fn battery_deep_info() -> BatteryDeepInfo {
        let Ok(raw_dev_info) = (unsafe {
            SetupDiGetClassDevsW(
                Some(&GUID_DEVICE_BATTERY),
                PCWSTR::null(),
                None,
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        }) else {
            return BatteryDeepInfo::default();
        };
        let dev_info = OwnedDevInfo(raw_dev_info);

        let mut idx = 0u32;
        while idx < 8 {
            let mut iface = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            // SAFETY: `iface.cbSize` 已正确初始化。
            if unsafe {
                SetupDiEnumDeviceInterfaces(
                    dev_info.0,
                    None,
                    &GUID_DEVICE_BATTERY,
                    idx,
                    &mut iface,
                )
            }
            .is_err()
            {
                break;
            }
            idx += 1;

            let mut required = 0u32;
            let _ = unsafe {
                SetupDiGetDeviceInterfaceDetailW(
                    dev_info.0,
                    &iface,
                    None,
                    0,
                    Some(&mut required),
                    None,
                )
            };
            if required < std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
                continue;
            }

            let mut detail_buf = vec![0u8; required as usize];
            let detail_ptr = detail_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            // SAFETY: `detail_buf` 大小严格 >= `required`，且按结构体对齐；Win32 要求 `cbSize` 设为结构体大小。
            unsafe {
                (*detail_ptr).cbSize =
                    std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(
                    dev_info.0,
                    &iface,
                    Some(detail_ptr),
                    required,
                    None,
                    None,
                )
                .is_err()
                {
                    continue;
                }
            }

            // 从 `detail_buf` 中以偏移量提取 NUL 结尾 UTF-16 设备路径。
            let path_ptr = unsafe { (*detail_ptr).DevicePath.as_ptr() };
            let max_u16 = (detail_buf.len().saturating_sub(4)) / 2;
            let path_slice = unsafe { std::slice::from_raw_parts(path_ptr, max_u16) };
            let len = path_slice.iter().position(|&c| c == 0).unwrap_or(max_u16);
            if len == 0 {
                continue;
            }

            let handle_res = unsafe {
                CreateFileW(
                    PCWSTR(path_ptr),
                    (windows::Win32::Foundation::GENERIC_READ.0
                        | windows::Win32::Foundation::GENERIC_WRITE.0)
                        as u32,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAGS_AND_ATTRIBUTES(0),
                    None,
                )
            };
            let handle = match handle_res {
                Ok(h) if !h.is_invalid() => OwnedHandle(h),
                _ => {
                    // 部分受限环境无写权限时回退仅读权限打开电池设备。
                    match unsafe {
                        CreateFileW(
                            PCWSTR(path_ptr),
                            windows::Win32::Foundation::GENERIC_READ.0,
                            FILE_SHARE_READ | FILE_SHARE_WRITE,
                            None,
                            OPEN_EXISTING,
                            FILE_FLAGS_AND_ATTRIBUTES(0),
                            None,
                        )
                    } {
                        Ok(h) if !h.is_invalid() => OwnedHandle(h),
                        _ => continue,
                    }
                }
            };

            let mut tag = 0u32;
            let timeout = 0u32;
            let mut returned = 0u32;
            let ok_tag = unsafe {
                DeviceIoControl(
                    handle.0,
                    IOCTL_BATTERY_QUERY_TAG,
                    Some(&timeout as *const u32 as *const _),
                    std::mem::size_of::<u32>() as u32,
                    Some(&mut tag as *mut u32 as *mut _),
                    std::mem::size_of::<u32>() as u32,
                    Some(&mut returned),
                    None,
                )
            };
            if ok_tag.is_err() || tag == 0 {
                continue;
            }

            let bqi = BATTERY_QUERY_INFORMATION {
                BatteryTag: tag,
                InformationLevel: BatteryInformation,
                AtRate: 0,
            };
            let mut bi = BATTERY_INFORMATION::default();
            let ok_bi = unsafe {
                DeviceIoControl(
                    handle.0,
                    IOCTL_BATTERY_QUERY_INFORMATION,
                    Some(&bqi as *const _ as *const _),
                    std::mem::size_of::<BATTERY_QUERY_INFORMATION>() as u32,
                    Some(&mut bi as *mut _ as *mut _),
                    std::mem::size_of::<BATTERY_INFORMATION>() as u32,
                    Some(&mut returned),
                    None,
                )
            };

            let bws = BATTERY_WAIT_STATUS {
                BatteryTag: tag,
                Timeout: 0,
                PowerState: 0,
                LowCapacity: 0,
                HighCapacity: 0,
            };
            let mut bs = BATTERY_STATUS::default();
            let ok_bs = unsafe {
                DeviceIoControl(
                    handle.0,
                    IOCTL_BATTERY_QUERY_STATUS,
                    Some(&bws as *const _ as *const _),
                    std::mem::size_of::<BATTERY_WAIT_STATUS>() as u32,
                    Some(&mut bs as *mut _ as *mut _),
                    std::mem::size_of::<BATTERY_STATUS>() as u32,
                    Some(&mut returned),
                    None,
                )
            };

            let (designed, full, health) = if ok_bi.is_ok() {
                let d = (bi.DesignedCapacity > 0 && bi.DesignedCapacity != u32::MAX)
                    .then_some(bi.DesignedCapacity);
                let f = (bi.FullChargedCapacity > 0 && bi.FullChargedCapacity != u32::MAX)
                    .then_some(bi.FullChargedCapacity);
                let h = compute_battery_health_pct(bi.DesignedCapacity, bi.FullChargedCapacity);
                (d, f, h)
            } else {
                (None, None, None)
            };

            let (voltage_mv, rate_mw) = if ok_bs.is_ok() {
                let v = (bs.Voltage != BATTERY_UNKNOWN_VOLTAGE && bs.Voltage > 0)
                    .then_some(bs.Voltage);
                let r = (bs.Rate != BATTERY_UNKNOWN_RATE as i32).then_some(bs.Rate);
                (v, r)
            } else {
                (None, None)
            };

            if designed.is_some() || voltage_mv.is_some() || rate_mw.is_some() {
                return BatteryDeepInfo {
                    designed_capacity_mwh: designed,
                    full_charged_capacity_mwh: full,
                    health_percent: health,
                    voltage_mv,
                    rate_mw,
                };
            }
        }

        BatteryDeepInfo::default()
    }

    fn extract_cstr_at(buf: &[u8], offset: u32) -> String {
        let start = offset as usize;
        if start == 0 || start >= buf.len() {
            return String::new();
        }
        let end = buf[start..]
            .iter()
            .position(|&b| b == 0)
            .map(|p| start + p)
            .unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[start..end]).trim().to_string()
    }

    pub fn disk_telemetry() -> Vec<DiskTelemetry> {
        let mut out = Vec::new();
        for index in 0u32..4u32 {
            let path: Vec<u16> = format!(r"\\.\PhysicalDrive{index}")
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            // `desired_access = 0` 支持免管理员读取磁盘属性与温度描述符。
            let Ok(handle) = (unsafe {
                CreateFileW(
                    PCWSTR(path.as_ptr()),
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAGS_AND_ATTRIBUTES(0),
                    None,
                )
            }) else {
                continue;
            };
            if handle.is_invalid() {
                continue;
            }
            let owned = OwnedHandle(handle);

            // 1. 型号查询
            let q_dev = STORAGE_PROPERTY_QUERY {
                PropertyId: StorageDeviceProperty,
                QueryType: PropertyStandardQuery,
                AdditionalParameters: [0],
            };
            let mut dev_buf = vec![0u8; 1024];
            let mut returned = 0u32;
            let ok_dev = unsafe {
                DeviceIoControl(
                    owned.0,
                    IOCTL_STORAGE_QUERY_PROPERTY,
                    Some(&q_dev as *const _ as *const _),
                    std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                    Some(dev_buf.as_mut_ptr() as *mut _),
                    dev_buf.len() as u32,
                    Some(&mut returned),
                    None,
                )
            };
            let model = if ok_dev.is_ok()
                && (returned as usize) >= std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>()
            {
                let desc = unsafe { &*(dev_buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
                let vendor = extract_cstr_at(&dev_buf[..returned as usize], desc.VendorIdOffset);
                let prod = extract_cstr_at(&dev_buf[..returned as usize], desc.ProductIdOffset);
                match (vendor.is_empty(), prod.is_empty()) {
                    (false, false) if !prod.to_ascii_lowercase().contains(&vendor.to_ascii_lowercase()) => {
                        format!("{vendor} {prod}")
                    }
                    (_, false) => prod,
                    (false, true) => vendor,
                    (true, true) => format!("PhysicalDrive{index}"),
                }
            } else {
                format!("PhysicalDrive{index}")
            };

            // 2. 温度查询（失败则优雅回退为 None，不影响其他盘）
            let q_temp = STORAGE_PROPERTY_QUERY {
                PropertyId: StorageDeviceTemperatureProperty,
                QueryType: PropertyStandardQuery,
                AdditionalParameters: [0],
            };
            let mut temp_buf = vec![0u8; 512];
            let mut temp_ret = 0u32;
            let ok_temp = unsafe {
                DeviceIoControl(
                    owned.0,
                    IOCTL_STORAGE_QUERY_PROPERTY,
                    Some(&q_temp as *const _ as *const _),
                    std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                    Some(temp_buf.as_mut_ptr() as *mut _),
                    temp_buf.len() as u32,
                    Some(&mut temp_ret),
                    None,
                )
            };
            let temperature_c = if ok_temp.is_ok()
                && (temp_ret as usize) >= std::mem::size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>()
            {
                let td =
                    unsafe { &*(temp_buf.as_ptr() as *const STORAGE_TEMPERATURE_DATA_DESCRIPTOR) };
                if td.InfoCount > 0 {
                    let t = td.TemperatureInfo[0].Temperature;
                    (0..=110).contains(&t).then_some(t)
                } else {
                    None
                }
            } else {
                None
            };

            out.push(DiskTelemetry {
                index,
                model,
                temperature_c,
            });
        }
        out
    }

    fn read_reg_string(hkey: HKEY, name: &str) -> String {
        let wide_name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut kind = 0u32;
        let mut size = 0u32;
        let q1 = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(std::ptr::from_mut(&mut kind).cast()),
                None,
                Some(&mut size),
            )
        };
        if q1.0 != ERROR_SUCCESS_U32 || kind != REG_SZ.0 || size < 2 {
            return String::new();
        }
        let mut buf = vec![0u8; size as usize];
        let q2 = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(std::ptr::from_mut(&mut kind).cast()),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if q2.0 != ERROR_SUCCESS_U32 {
            return String::new();
        }
        let u16_len = (size as usize) / 2;
        let mut chars = Vec::with_capacity(u16_len);
        for chunk in buf[..u16_len * 2].chunks_exact(2) {
            let v = u16::from_le_bytes([chunk[0], chunk[1]]);
            if v == 0 {
                break;
            }
            chars.push(v);
        }
        String::from_utf16_lossy(&chars).trim().to_string()
    }

    fn read_reg_dword(hkey: HKEY, name: &str) -> Option<u32> {
        let wide_name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut kind = 0u32;
        let mut val = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let res = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(std::ptr::from_mut(&mut kind).cast()),
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut size),
            )
        };
        if res.0 == ERROR_SUCCESS_U32 && kind == REG_DWORD.0 {
            Some(val)
        } else {
            None
        }
    }

    fn open_hklm_read(subkey: &str) -> Option<OwnedRegKey> {
        let wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey = HKEY::default();
        let res = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(wide.as_ptr()),
                None,
                KEY_READ,
                &mut hkey,
            )
        };
        if res.0 == ERROR_SUCCESS_U32 {
            Some(OwnedRegKey(hkey))
        } else {
            None
        }
    }

    pub fn hardware_info() -> SystemHardwareInfo {
        let mut info = SystemHardwareInfo::default();
        if let Some(bios) = open_hklm_read(r"HARDWARE\DESCRIPTION\System\BIOS") {
            info.manufacturer = read_reg_string(bios.0, "SystemManufacturer");
            info.product_name = read_reg_string(bios.0, "SystemProductName");
            info.baseboard = read_reg_string(bios.0, "BaseBoardProduct");
            info.bios_version = read_reg_string(bios.0, "BIOSVersion");
            info.bios_date = read_reg_string(bios.0, "BIOSReleaseDate");
        }
        if let Some(cpu) = open_hklm_read(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") {
            info.cpu_name = read_reg_string(cpu.0, "ProcessorNameString");
            info.cpu_base_mhz = read_reg_dword(cpu.0, "~MHz");
        }
        info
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
    #[cfg(windows)]
    pdh_thermal: Mutex<Option<win_sys::PdhQuery>>,
    #[cfg(windows)]
    pdh_init_attempted: Mutex<bool>,
    hw_info_cache: OnceLock<SystemHardwareInfo>,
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
            #[cfg(windows)]
            pdh_thermal: Mutex::new(None),
            #[cfg(windows)]
            pdh_init_attempted: Mutex::new(false),
            hw_info_cache: OnceLock::new(),
        }
    }

    pub fn with_process_lister(lister: Arc<dyn ProcessLister>) -> Self {
        Self {
            prev_cpu_times: Mutex::new(None),
            process_lister: Some(lister),
            #[cfg(windows)]
            pdh_thermal: Mutex::new(None),
            #[cfg(windows)]
            pdh_init_attempted: Mutex::new(false),
            hw_info_cache: OnceLock::new(),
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

    /// 通过复用型 PDH 查询读取 Windows Thermal Zone CPU 温度（°C，免管理员）。
    pub fn cpu_thermal_zone_temp_c(&self) -> Option<f64> {
        #[cfg(windows)]
        {
            let mut slot = self.pdh_thermal.lock();
            if slot.is_none() {
                let mut tried = self.pdh_init_attempted.lock();
                if !*tried {
                    *tried = true;
                    *slot = win_sys::PdhQuery::open_thermal_zone();
                }
            }
            slot.as_ref()?.read_temp_c()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// 读取电池深度健康信息（设计容量、满充容量、健康度、电压与充放电功率）。
    pub fn battery_deep_info(&self) -> BatteryDeepInfo {
        #[cfg(windows)]
        {
            win_sys::battery_deep_info()
        }
        #[cfg(not(windows))]
        {
            BatteryDeepInfo::default()
        }
    }

    /// 扫描 `PhysicalDrive0..3` 获取 NVMe/SSD 型号与温度（免管理员）。
    pub fn disk_telemetry(&self) -> Vec<DiskTelemetry> {
        #[cfg(windows)]
        {
            win_sys::disk_telemetry()
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    /// 一次性读取并缓存静态硬件画像（主板/BIOS/CPU 型号与基础频率）。
    pub fn hardware_info(&self) -> SystemHardwareInfo {
        self.hw_info_cache
            .get_or_init(|| {
                #[cfg(windows)]
                {
                    win_sys::hardware_info()
                }
                #[cfg(not(windows))]
                {
                    SystemHardwareInfo::default()
                }
            })
            .clone()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thermal_zone_kelvin_and_battery_health_helpers() {
        assert_eq!(kelvin_to_celsius_checked(329.0), Some(55.9));
        assert_eq!(kelvin_to_celsius_checked(3352.0 / 10.0), Some(62.1));
        assert_eq!(kelvin_to_celsius_checked(200.0), None);
        assert_eq!(kelvin_to_celsius_checked(500.0), None);
        assert_eq!(kelvin_to_celsius_checked(f64::NAN), None);

        assert_eq!(compute_battery_health_pct(80_000, 76_800), Some(96.0));
        assert_eq!(compute_battery_health_pct(0, 50_000), None);
        assert_eq!(compute_battery_health_pct(u32::MAX, 50_000), None);
        assert_eq!(compute_battery_health_pct(10_000, 20_000), None);
    }

    #[test]
    fn hardware_info_and_disk_telemetry_do_not_panic() {
        let reader = SystemReader::new();
        let info = reader.hardware_info();
        assert_eq!(info.cpu_name, reader.hardware_info().cpu_name);
        let disks = reader.disk_telemetry();
        for d in disks {
            assert!(!d.model.is_empty());
        }
    }
}
