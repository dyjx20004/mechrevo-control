//! 原厂出厂 ICC 校色配置文件探测与一键切换（纯 Win32 WCS API，零 EC 风险）。

use std::path::{Path, PathBuf};

pub const DEFAULT_OEM_ICC_PATH: &str =
    r"C:\Program Files\OEM\机械革命电竞控制台\AiStoneService\MyControlCenter\ICCProfile\BOE0C8E_B025AA78FB65.icm";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColorProfileState {
    pub oem_icc_path: Option<PathBuf>,
    pub oem_icc_name: Option<String>,
    pub current_default: Option<String>,
    pub oem_active: bool,
}

fn find_oem_icc(is_mock: bool) -> Option<PathBuf> {
    if is_mock {
        return Some(PathBuf::from(DEFAULT_OEM_ICC_PATH));
    }
    let path = PathBuf::from(DEFAULT_OEM_ICC_PATH);
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.is_file()
        && meta.len() > 0
    {
        return Some(path);
    }
    // 同目录下兜底扫描第一个 `.icm` 文件。
    if let Some(dir) = path.parent()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("icm"))
                && entry.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
            {
                return Some(p);
            }
        }
    }
    None
}

fn file_name_of(path: &Path) -> Option<String> {
    path.file_name().map(|s| s.to_string_lossy().to_string())
}

pub fn query_color_profile(is_mock: bool) -> ColorProfileState {
    let oem_icc_path = find_oem_icc(is_mock);
    let oem_icc_name = oem_icc_path.as_deref().and_then(file_name_of);
    if is_mock {
        return ColorProfileState {
            oem_icc_path,
            oem_icc_name,
            current_default: Some("sRGB IEC61966-2.1 (Mock)".to_string()),
            oem_active: false,
        };
    }
    let current_default = query_default_icc_os();
    let oem_active = match (&current_default, &oem_icc_name) {
        (Some(cur), Some(oem)) => cur.eq_ignore_ascii_case(oem),
        _ => false,
    };
    ColorProfileState {
        oem_icc_path,
        oem_icc_name,
        current_default,
        oem_active,
    }
}

pub fn apply_oem_color_profile(is_mock: bool) -> Result<ColorProfileState, String> {
    let Some(path) = find_oem_icc(is_mock) else {
        return Err("未找到原厂出厂 ICC 校色文件（BOE0C8E）".to_string());
    };
    let name = file_name_of(&path).unwrap_or_else(|| "BOE0C8E_B025AA78FB65.icm".to_string());
    if is_mock {
        return Ok(ColorProfileState {
            oem_icc_path: Some(path),
            oem_icc_name: Some(name.clone()),
            current_default: Some(name),
            oem_active: true,
        });
    }
    apply_oem_icc_os(&path, &name)?;
    Ok(query_color_profile(false))
}

pub fn restore_standard_color_profile(is_mock: bool) -> Result<ColorProfileState, String> {
    let oem_path = find_oem_icc(is_mock);
    let oem_name = oem_path.as_deref().and_then(file_name_of);
    if is_mock {
        return Ok(ColorProfileState {
            oem_icc_path: oem_path,
            oem_icc_name: oem_name,
            current_default: Some("sRGB IEC61966-2.1 (Mock)".to_string()),
            oem_active: false,
        });
    }
    restore_standard_os(oem_name.as_deref())?;
    Ok(query_color_profile(false))
}

#[cfg(windows)]
fn primary_monitor_device_id() -> Option<String> {
    use windows::Win32::Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW};
    use windows::core::PCWSTR;

    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;
    let mut adapter = DISPLAY_DEVICEW {
        cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // SAFETY: `adapter.cb` 已按结构体精确字节大小初始化。
    if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), 0, &mut adapter, 0) }.as_bool() {
        return None;
    }
    let mut monitor = DISPLAY_DEVICEW {
        cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // SAFETY: `adapter.DeviceName` 为以 NUL 结尾的 UTF-16 缓冲。
    let ok = unsafe {
        EnumDisplayDevicesW(
            PCWSTR(adapter.DeviceName.as_ptr()),
            0,
            &mut monitor,
            EDD_GET_DEVICE_INTERFACE_NAME,
        )
    };
    if !ok.as_bool() {
        return None;
    }
    let len = monitor
        .DeviceID
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(monitor.DeviceID.len());
    if len == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&monitor.DeviceID[..len]))
}

#[cfg(windows)]
fn query_default_icc_os() -> Option<String> {
    use windows::Win32::UI::ColorSystem::{
        CPST_RGB_WORKING_SPACE, CPT_ICC, WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
        WcsGetDefaultColorProfile, WcsGetDefaultColorProfileSize,
    };
    use windows::core::{PCWSTR, PWSTR};

    let dev_id = primary_monitor_device_id()?;
    let dev_w: Vec<u16> = dev_id.encode_utf16().chain(std::iter::once(0)).collect();
    let mut cb_bytes = 0u32;
    let ok_sz = unsafe {
        WcsGetDefaultColorProfileSize(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            PCWSTR(dev_w.as_ptr()),
            CPT_ICC,
            CPST_RGB_WORKING_SPACE,
            0,
            &mut cb_bytes,
        )
    };
    if !ok_sz.as_bool() || cb_bytes < 2 {
        return None;
    }
    let mut buf = vec![0u16; (cb_bytes as usize).div_ceil(2)];
    let ok = unsafe {
        WcsGetDefaultColorProfile(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            PCWSTR(dev_w.as_ptr()),
            CPT_ICC,
            CPST_RGB_WORKING_SPACE,
            0,
            cb_bytes,
            PWSTR(buf.as_mut_ptr()),
        )
    };
    if !ok.as_bool() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    (len > 0).then(|| String::from_utf16_lossy(&buf[..len]))
}

#[cfg(not(windows))]
fn query_default_icc_os() -> Option<String> {
    None
}

#[cfg(windows)]
fn apply_oem_icc_os(path: &Path, file_name: &str) -> Result<(), String> {
    use windows::Win32::UI::ColorSystem::{
        CPST_RGB_WORKING_SPACE, CPT_ICC, InstallColorProfileW,
        WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER, WcsAssociateColorProfileWithDevice,
        WcsSetDefaultColorProfile, WcsSetUsePerUserProfiles,
    };
    use windows::core::PCWSTR;

    const CLASS_MONITOR: u32 = u32::from_be_bytes(*b"mntr");
    let dev_id = primary_monitor_device_id().ok_or_else(|| "无法枚举主显示器设备 ID".to_string())?;
    let dev_w: Vec<u16> = dev_id.encode_utf16().chain(std::iter::once(0)).collect();
    let path_w: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let name_w: Vec<u16> = file_name.encode_utf16().chain(std::iter::once(0)).collect();

    unsafe {
        let _ = WcsSetUsePerUserProfiles(PCWSTR(dev_w.as_ptr()), CLASS_MONITOR, true);
        let _ = InstallColorProfileW(PCWSTR::null(), PCWSTR(path_w.as_ptr()));
        let assoc_ok = WcsAssociateColorProfileWithDevice(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            PCWSTR(name_w.as_ptr()),
            PCWSTR(dev_w.as_ptr()),
        );
        if !assoc_ok.as_bool() {
            return Err("关联原厂 ICC 校色文件到主显示器失败".to_string());
        }
        let def_ok = WcsSetDefaultColorProfile(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            PCWSTR(dev_w.as_ptr()),
            CPT_ICC,
            CPST_RGB_WORKING_SPACE,
            0,
            PCWSTR(name_w.as_ptr()),
        );
        if !def_ok.as_bool() {
            return Err("设为默认 ICC 校色文件失败".to_string());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn apply_oem_icc_os(_path: &Path, _file_name: &str) -> Result<(), String> {
    Err("仅支持在 Windows 上切换 ICC 校色配置".to_string())
}

#[cfg(windows)]
fn restore_standard_os(oem_file_name: Option<&str>) -> Result<(), String> {
    use windows::Win32::UI::ColorSystem::{
        CPST_RGB_WORKING_SPACE, CPT_ICC, WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
        WcsDisassociateColorProfileFromDevice, WcsSetDefaultColorProfile,
    };
    use windows::core::PCWSTR;

    let dev_id = primary_monitor_device_id().ok_or_else(|| "无法枚举主显示器设备 ID".to_string())?;
    let dev_w: Vec<u16> = dev_id.encode_utf16().chain(std::iter::once(0)).collect();
    let srgb_w: Vec<u16> = "sRGB Color Space Profile.icm"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let _ = WcsSetDefaultColorProfile(
            WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
            PCWSTR(dev_w.as_ptr()),
            CPT_ICC,
            CPST_RGB_WORKING_SPACE,
            0,
            PCWSTR(srgb_w.as_ptr()),
        );
        if let Some(oem) = oem_file_name {
            let oem_w: Vec<u16> = oem.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = WcsDisassociateColorProfileFromDevice(
                WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER,
                PCWSTR(oem_w.as_ptr()),
                PCWSTR(dev_w.as_ptr()),
            );
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn restore_standard_os(_oem_file_name: Option<&str>) -> Result<(), String> {
    Err("仅支持在 Windows 上恢复 ICC 校色配置".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_color_profile_toggles_cleanly() {
        let init = query_color_profile(true);
        assert!(!init.oem_active);
        assert!(init.oem_icc_name.is_some());

        let applied = apply_oem_color_profile(true).unwrap();
        assert!(applied.oem_active);
        assert_eq!(applied.current_default, applied.oem_icc_name);

        let restored = restore_standard_color_profile(true).unwrap();
        assert!(!restored.oem_active);
    }
}
