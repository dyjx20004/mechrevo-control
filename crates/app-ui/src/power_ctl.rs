//! Windows 电源模式（Overlay Scheme）与 CPU 睿频策略（`PERFBOOSTMODE`）控制。
//!
//! 全部走标准 Windows API，免管理员、零 EC 风险；Mock 模式下使用进程内模拟状态。

use serde::{Deserialize, Serialize};

/// CPU 睿频策略（对应电源方案子组 `PROCESSOR_SETTINGS` 下的 `PERFBOOSTMODE`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuBoostMode {
    /// 0：关闭睿频（静音省电）
    Disabled,
    /// 4：高效积极（推荐平衡）
    #[default]
    EfficientAggressive,
    /// 2：积极满血（系统默认）
    Aggressive,
}

impl CpuBoostMode {
    #[cfg(test)]
    pub const ALL: [CpuBoostMode; 3] = [
        Self::Disabled,
        Self::EfficientAggressive,
        Self::Aggressive,
    ];

    pub const fn raw_value(self) -> u32 {
        match self {
            Self::Disabled => 0,
            Self::EfficientAggressive => 4,
            Self::Aggressive => 2,
        }
    }

    pub const fn from_raw(val: u32) -> Self {
        match val {
            0 | 3 => Self::Disabled,
            4 | 5 | 6 => Self::EfficientAggressive,
            _ => Self::Aggressive,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled => "关闭",
            Self::EfficientAggressive => "高效积极",
            Self::Aggressive => "积极满血",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Disabled => 0,
            Self::EfficientAggressive => 1,
            Self::Aggressive => 2,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Disabled,
            1 => Self::EfficientAggressive,
            _ => Self::Aggressive,
        }
    }
}

/// Windows 电源模式（Overlay Scheme）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WinPowerMode {
    BestPowerEfficiency,
    #[default]
    Balanced,
    BestPerformance,
}

impl WinPowerMode {
    #[cfg(test)]
    pub const ALL: [WinPowerMode; 3] = [
        Self::BestPowerEfficiency,
        Self::Balanced,
        Self::BestPerformance,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::BestPowerEfficiency => "最佳能效",
            Self::Balanced => "平衡",
            Self::BestPerformance => "最佳性能",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::BestPowerEfficiency => 0,
            Self::Balanced => 1,
            Self::BestPerformance => 2,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::BestPowerEfficiency,
            1 => Self::Balanced,
            _ => Self::BestPerformance,
        }
    }

    #[cfg(windows)]
    fn guid(self) -> windows::core::GUID {
        match self {
            Self::BestPowerEfficiency => windows::core::GUID::from_u128(
                0x961cc777_2547_4f9d_8174_7d86181b8a7a,
            ),
            Self::Balanced => windows::core::GUID::zeroed(),
            Self::BestPerformance => windows::core::GUID::from_u128(
                0xded574b5_45a0_4f42_8737_46345c09c238,
            ),
        }
    }

    #[cfg(windows)]
    fn from_guid(g: windows::core::GUID) -> Self {
        let eff = 0x961cc777_2547_4f9d_8174_7d86181b8a7au128;
        let perf = 0xded574b5_45a0_4f42_8737_46345c09c238u128;
        let raw = g.to_u128();
        if raw == eff {
            Self::BestPowerEfficiency
        } else if raw == perf {
            Self::BestPerformance
        } else {
            Self::Balanced
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerControlState {
    pub cpu_boost: Option<CpuBoostMode>,
    pub win_power_mode: Option<WinPowerMode>,
    pub overlay_supported: bool,
}

fn mock_store() -> &'static parking_lot::Mutex<(CpuBoostMode, WinPowerMode)> {
    static MOCK: std::sync::OnceLock<parking_lot::Mutex<(CpuBoostMode, WinPowerMode)>> =
        std::sync::OnceLock::new();
    MOCK.get_or_init(|| {
        parking_lot::Mutex::new((CpuBoostMode::EfficientAggressive, WinPowerMode::Balanced))
    })
}

pub fn query_power_control(is_mock: bool, ac_online: Option<bool>) -> PowerControlState {
    if is_mock {
        let (boost, mode) = *mock_store().lock();
        return PowerControlState {
            cpu_boost: Some(boost),
            win_power_mode: Some(mode),
            overlay_supported: true,
        };
    }
    #[cfg(windows)]
    {
        let cpu_boost = win_read_cpu_boost(ac_online.unwrap_or(true)).ok();
        let (win_power_mode, overlay_supported) = match win_read_overlay_scheme() {
            Ok(m) => (Some(m), true),
            Err(_) => (None, false),
        };
        PowerControlState {
            cpu_boost,
            win_power_mode,
            overlay_supported,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = ac_online;
        PowerControlState::default()
    }
}

pub fn set_cpu_boost(mode: CpuBoostMode, is_mock: bool) -> Result<CpuBoostMode, String> {
    if is_mock {
        mock_store().lock().0 = mode;
        return Ok(mode);
    }
    #[cfg(windows)]
    {
        win_write_cpu_boost(mode)?;
        Ok(mode)
    }
    #[cfg(not(windows))]
    {
        let _ = mode;
        Err("仅支持在 Windows 上设置 CPU 睿频策略".to_string())
    }
}

pub fn set_win_power_mode(mode: WinPowerMode, is_mock: bool) -> Result<WinPowerMode, String> {
    if is_mock {
        mock_store().lock().1 = mode;
        return Ok(mode);
    }
    #[cfg(windows)]
    {
        win_write_overlay_scheme(mode)?;
        Ok(mode)
    }
    #[cfg(not(windows))]
    {
        let _ = mode;
        Err("仅支持在 Windows 上设置电源模式".to_string())
    }
}

#[cfg(windows)]
mod win_impl {
    use super::{CpuBoostMode, WinPowerMode};
    use windows::Win32::Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Power::{
        PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex, PowerSetActiveScheme,
        PowerWriteACValueIndex, PowerWriteDCValueIndex,
    };
    use windows::core::{GUID, PCSTR, PCWSTR};

    const SUBGROUP_PROCESSOR: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);
    const SETTING_PERFBOOSTMODE: GUID = GUID::from_u128(0xbe337238_0d82_4146_a960_4f3749d470c7);

    struct SchemeGuard(*mut GUID);
    impl Drop for SchemeGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `PowerGetActiveScheme` 使用 LocalAlloc 分配并返回该指针。
                unsafe {
                    let _ = LocalFree(Some(HLOCAL(self.0.cast())));
                }
            }
        }
    }

    fn active_scheme() -> Result<SchemeGuard, String> {
        let mut ptr: *mut GUID = std::ptr::null_mut();
        // SAFETY: `ptr` 指向有效栈变量，成功后由 `SchemeGuard` 释放。
        let status = unsafe { PowerGetActiveScheme(None, &mut ptr) };
        if status != ERROR_SUCCESS || ptr.is_null() {
            return Err(format!("读取当前电源方案失败 (code={})", status.0));
        }
        Ok(SchemeGuard(ptr))
    }

    pub fn win_read_cpu_boost(ac: bool) -> Result<CpuBoostMode, String> {
        let scheme = active_scheme()?;
        let mut val: u32 = 0;
        // SAFETY: 传入有效 GUID 指针与输出栈变量（windows 0.62 中 AC 返回 WIN32_ERROR、DC 返回 u32）。
        let code: u32 = unsafe {
            if ac {
                PowerReadACValueIndex(
                    None,
                    Some(&*scheme.0),
                    Some(&SUBGROUP_PROCESSOR),
                    Some(&SETTING_PERFBOOSTMODE),
                    &mut val,
                )
                .0
            } else {
                PowerReadDCValueIndex(
                    None,
                    Some(&*scheme.0),
                    Some(&SUBGROUP_PROCESSOR),
                    Some(&SETTING_PERFBOOSTMODE),
                    &mut val,
                )
            }
        };
        if code != ERROR_SUCCESS.0 {
            return Err(format!("读取 CPU 睿频策略失败 (code={code})"));
        }
        Ok(CpuBoostMode::from_raw(val))
    }

    pub fn win_write_cpu_boost(mode: CpuBoostMode) -> Result<(), String> {
        let scheme = active_scheme()?;
        let raw = mode.raw_value();
        // SAFETY: 同时写入 AC/DC 并重新激活当前方案使其立即生效。
        let s_ac = unsafe {
            PowerWriteACValueIndex(
                None,
                &*scheme.0,
                Some(&SUBGROUP_PROCESSOR),
                Some(&SETTING_PERFBOOSTMODE),
                raw,
            )
        };
        if s_ac != ERROR_SUCCESS {
            return Err(format!("写入 AC 睿频策略失败 (code={})", s_ac.0));
        }
        let s_dc = unsafe {
            PowerWriteDCValueIndex(
                None,
                &*scheme.0,
                Some(&SUBGROUP_PROCESSOR),
                Some(&SETTING_PERFBOOSTMODE),
                raw,
            )
        };
        if s_dc != ERROR_SUCCESS.0 {
            return Err(format!("写入 DC 睿频策略失败 (code={s_dc})"));
        }
        let s_act = unsafe { PowerSetActiveScheme(None, Some(&*scheme.0)) };
        if s_act != ERROR_SUCCESS {
            return Err(format!("激活电源方案失败 (code={})", s_act.0));
        }
        Ok(())
    }

    type FnGetOverlay = unsafe extern "system" fn(*mut GUID) -> u32;
    type FnSetOverlay = unsafe extern "system" fn(*const GUID) -> u32;

    fn load_powrprof_proc(name: &[u8]) -> Result<*const (), String> {
        let dll: Vec<u16> = "powrprof.dll\0".encode_utf16().collect();
        // SAFETY: `powrprof.dll` 是系统常驻 DLL，加载后无需卸载。
        let module = unsafe { LoadLibraryW(PCWSTR(dll.as_ptr())) }
            .map_err(|e| format!("加载 powrprof.dll 失败: {e}"))?;
        let proc = unsafe { GetProcAddress(module, PCSTR(name.as_ptr())) }
            .ok_or_else(|| "当前系统不支持 Windows 电源模式 Overlay 接口".to_string())?;
        Ok(proc as *const ())
    }

    pub fn win_read_overlay_scheme() -> Result<WinPowerMode, String> {
        let addr = load_powrprof_proc(b"PowerGetEffectiveOverlayScheme\0")?;
        // SAFETY: 函数签名匹配 Windows SDK `DWORD PowerGetEffectiveOverlayScheme(GUID*)`。
        let func: FnGetOverlay = unsafe { std::mem::transmute(addr) };
        let mut guid = GUID::zeroed();
        let status = unsafe { func(&mut guid) };
        if status != 0 {
            return Err(format!("读取 Windows 电源模式失败 (code={status})"));
        }
        Ok(WinPowerMode::from_guid(guid))
    }

    pub fn win_write_overlay_scheme(mode: WinPowerMode) -> Result<(), String> {
        let addr = load_powrprof_proc(b"PowerSetActiveOverlayScheme\0")?;
        // SAFETY: 函数签名匹配 Windows SDK `DWORD PowerSetActiveOverlayScheme(const GUID*)`。
        let func: FnSetOverlay = unsafe { std::mem::transmute(addr) };
        let guid = mode.guid();
        let status = unsafe { func(&guid) };
        if status != 0 {
            return Err(format!("切换 Windows 电源模式失败 (code={status})"));
        }
        Ok(())
    }
}

#[cfg(windows)]
use win_impl::{
    win_read_cpu_boost, win_read_overlay_scheme, win_write_cpu_boost, win_write_overlay_scheme,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_power_control_round_trips() {
        let s1 = set_cpu_boost(CpuBoostMode::Disabled, true).unwrap();
        assert_eq!(s1, CpuBoostMode::Disabled);
        let m1 = set_win_power_mode(WinPowerMode::BestPowerEfficiency, true).unwrap();
        assert_eq!(m1, WinPowerMode::BestPowerEfficiency);

        let cur = query_power_control(true, Some(true));
        assert_eq!(cur.cpu_boost, Some(CpuBoostMode::Disabled));
        assert_eq!(cur.win_power_mode, Some(WinPowerMode::BestPowerEfficiency));
        assert!(cur.overlay_supported);

        assert_eq!(CpuBoostMode::from_raw(0), CpuBoostMode::Disabled);
        assert_eq!(CpuBoostMode::from_raw(4), CpuBoostMode::EfficientAggressive);
        assert_eq!(CpuBoostMode::from_raw(2), CpuBoostMode::Aggressive);
        for b in CpuBoostMode::ALL {
            assert_eq!(CpuBoostMode::from_index(b.index()), b);
        }
        for w in WinPowerMode::ALL {
            assert_eq!(WinPowerMode::from_index(w.index()), w);
        }
    }
}
