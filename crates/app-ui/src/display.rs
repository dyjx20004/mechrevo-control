//! 显示器刷新率只读查询与切换（纯 Win32 GDI API，零 EC 交互）。

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DisplayRefreshState {
    pub width: u32,
    pub height: u32,
    pub current_hz: u32,
    pub supported_hz: Vec<u32>,
}

impl DisplayRefreshState {
    /// 从当前分辨率支持的刷新率列表中挑选常用快捷档位（如 60 / 120 / 240 Hz）。
    #[allow(dead_code)]
    pub fn quick_presets(&self) -> Vec<u32> {
        let preferred = [60u32, 120, 240];
        let mut out: Vec<u32> = preferred
            .into_iter()
            .filter(|hz| self.supported_hz.contains(hz))
            .collect();
        if out.is_empty() {
            out = self.supported_hz.iter().copied().take(3).collect();
        }
        out
    }
}

pub fn query_display_refresh(is_mock: bool) -> DisplayRefreshState {
    if is_mock {
        return DisplayRefreshState {
            width: 2560,
            height: 1600,
            current_hz: 240,
            supported_hz: vec![60, 120, 240],
        };
    }
    query_display_refresh_os()
}

pub fn set_display_refresh_hz(target_hz: u32, is_mock: bool) -> Result<u32, String> {
    if target_hz < 30 {
        return Err(format!("不支持的刷新率: {target_hz} Hz"));
    }
    if is_mock {
        return Ok(target_hz);
    }
    set_display_refresh_hz_os(target_hz)
}

#[cfg(windows)]
fn query_display_refresh_os() -> DisplayRefreshState {
    use windows::Win32::Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsW,
    };
    use windows::core::PCWSTR;

    let mut cur = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: `cur.dmSize` 已正确初始化，PCWSTR::null() 表示主显示器。
    let ok = unsafe { EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut cur) };
    if !ok.as_bool() {
        return DisplayRefreshState::default();
    }
    let width = cur.dmPelsWidth;
    let height = cur.dmPelsHeight;
    let current_hz = cur.dmDisplayFrequency;

    let mut supported = Vec::new();
    let mut mode_idx = 0u32;
    loop {
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        // SAFETY: `dm` 在栈上有效且 `dmSize` 已正确设置。
        let res = unsafe {
            EnumDisplaySettingsW(PCWSTR::null(), ENUM_DISPLAY_SETTINGS_MODE(mode_idx), &mut dm)
        };
        if !res.as_bool() {
            break;
        }
        if dm.dmPelsWidth == width
            && dm.dmPelsHeight == height
            && dm.dmDisplayFrequency >= 30
            && !supported.contains(&dm.dmDisplayFrequency)
        {
            supported.push(dm.dmDisplayFrequency);
        }
        mode_idx = mode_idx.saturating_add(1);
    }
    supported.sort_unstable();

    DisplayRefreshState {
        width,
        height,
        current_hz,
        supported_hz: supported,
    }
}

#[cfg(not(windows))]
fn query_display_refresh_os() -> DisplayRefreshState {
    DisplayRefreshState::default()
}

#[cfg(windows)]
fn set_display_refresh_hz_os(target_hz: u32) -> Result<u32, String> {
    use windows::Win32::Graphics::Gdi::{
        CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
        DM_DISPLAYFREQUENCY, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW,
    };
    use windows::core::PCWSTR;

    let state = query_display_refresh_os();
    if state.current_hz == target_hz {
        return Ok(target_hz);
    }
    if !state.supported_hz.contains(&target_hz) {
        return Err(format!(
            "当前分辨率 {}×{} 不支持 {target_hz} Hz（可用: {:?}）",
            state.width, state.height, state.supported_hz
        ));
    }

    let mut dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: `dm` 有效且 `dmSize` 已正确初始化。
    let ok = unsafe { EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut dm) };
    if !ok.as_bool() {
        return Err("读取当前显示模式失败".to_string());
    }
    dm.dmDisplayFrequency = target_hz;
    dm.dmFields = DM_DISPLAYFREQUENCY;

    // SAFETY: 传入已验证受支持的同分辨率 DEVMODEW，仅修改刷新率字段。
    let res = unsafe {
        ChangeDisplaySettingsExW(PCWSTR::null(), Some(&dm), None, CDS_UPDATEREGISTRY, None)
    };
    if res == DISP_CHANGE_SUCCESSFUL {
        Ok(target_hz)
    } else {
        Err(format!("切换刷新率失败（DISP_CHANGE={}）", res.0))
    }
}

#[cfg(not(windows))]
fn set_display_refresh_hz_os(target_hz: u32) -> Result<u32, String> {
    Err(format!("当前非 Windows 平台，无法切换至 {target_hz} Hz"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_display_returns_expected_presets() {
        let st = query_display_refresh(true);
        assert_eq!(st.width, 2560);
        assert_eq!(st.height, 1600);
        assert_eq!(st.current_hz, 240);
        assert_eq!(st.quick_presets(), vec![60, 120, 240]);
        assert_eq!(set_display_refresh_hz(60, true).unwrap(), 60);
        assert!(set_display_refresh_hz(10, true).is_err());
    }
}
