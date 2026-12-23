//! 系统快捷控制：内屏亮度（WMI）、Wi-Fi / 蓝牙（WinRT Radio）、麦克风静音（Core Audio）与触摸板状态。
//!
//! 全部走标准 Windows API，免管理员、零 EC 风险；调用方应在后台线程执行，严禁阻塞 GPUI 主线程。

#[derive(Debug, Clone, Default)]
pub struct SystemQuickState {
    pub brightness_pct: Option<u8>,
    pub wifi_on: Option<bool>,
    pub bluetooth_on: Option<bool>,
    pub mic_muted: Option<bool>,
    pub touchpad_enabled: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioTarget {
    WiFi,
    Bluetooth,
}

fn mock_state() -> &'static parking_lot::Mutex<SystemQuickState> {
    static MOCK: std::sync::OnceLock<parking_lot::Mutex<SystemQuickState>> =
        std::sync::OnceLock::new();
    MOCK.get_or_init(|| {
        parking_lot::Mutex::new(SystemQuickState {
            brightness_pct: Some(70),
            wifi_on: Some(true),
            bluetooth_on: Some(true),
            mic_muted: Some(false),
            touchpad_enabled: Some(true),
        })
    })
}

pub fn query_system_quick(is_mock: bool) -> SystemQuickState {
    if is_mock {
        return mock_state().lock().clone();
    }
    #[cfg(windows)]
    {
        let (wifi_on, bluetooth_on) = win_impl::query_radios();
        SystemQuickState {
            brightness_pct: win_impl::query_brightness().ok(),
            wifi_on,
            bluetooth_on,
            mic_muted: win_impl::query_mic_muted().ok(),
            touchpad_enabled: win_impl::query_touchpad_enabled(),
        }
    }
    #[cfg(not(windows))]
    {
        SystemQuickState::default()
    }
}

#[cfg(test)]
pub fn query_brightness(is_mock: bool) -> Result<u8, String> {
    if is_mock {
        return Ok(mock_state().lock().brightness_pct.unwrap_or(70));
    }
    #[cfg(windows)]
    {
        win_impl::query_brightness()
    }
    #[cfg(not(windows))]
    {
        Err("仅支持在 Windows 上读取内屏亮度".to_string())
    }
}

pub fn set_brightness(pct: u8, is_mock: bool) -> Result<u8, String> {
    let clamped = pct.min(100);
    if is_mock {
        mock_state().lock().brightness_pct = Some(clamped);
        return Ok(clamped);
    }
    #[cfg(windows)]
    {
        win_impl::set_brightness(clamped)?;
        Ok(clamped)
    }
    #[cfg(not(windows))]
    {
        Err("仅支持在 Windows 上调整内屏亮度".to_string())
    }
}

pub fn set_radio(target: RadioTarget, on: bool, is_mock: bool) -> Result<bool, String> {
    if is_mock {
        let mut s = mock_state().lock();
        match target {
            RadioTarget::WiFi => s.wifi_on = Some(on),
            RadioTarget::Bluetooth => s.bluetooth_on = Some(on),
        }
        return Ok(on);
    }
    #[cfg(windows)]
    {
        win_impl::set_radio(target, on)?;
        Ok(on)
    }
    #[cfg(not(windows))]
    {
        let _ = (target, on);
        Err("仅支持在 Windows 上切换无线开关".to_string())
    }
}

pub fn set_mic_muted(muted: bool, is_mock: bool) -> Result<bool, String> {
    if is_mock {
        mock_state().lock().mic_muted = Some(muted);
        return Ok(muted);
    }
    #[cfg(windows)]
    {
        win_impl::set_mic_muted(muted)?;
        Ok(muted)
    }
    #[cfg(not(windows))]
    {
        let _ = muted;
        Err("仅支持在 Windows 上切换麦克风静音".to_string())
    }
}

pub fn open_touchpad_settings(is_mock: bool) -> Result<String, String> {
    if is_mock {
        return Ok("Mock 模式：已模拟打开系统触摸板设置".to_string());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:devices-touchpad"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("打开系统触摸板设置失败: {e}"))?;
        Ok("已打开 Windows 触摸板设置".to_string())
    }
    #[cfg(not(windows))]
    {
        Err("仅支持在 Windows 上打开触摸板设置".to_string())
    }
}

#[cfg(windows)]
mod win_impl {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_DWORD, RegCloseKey, RegGetValueW,
        RegOpenKeyExW,
    };
    use windows::core::PCWSTR;

    use super::RadioTarget;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn run_ps_hidden(script: &str) -> Result<String, String> {
        let out = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("调用 PowerShell 失败: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "系统命令执行失败".to_string()
            } else {
                err
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    pub fn query_brightness() -> Result<u8, String> {
        let text = run_ps_hidden(
            "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness | Select-Object -First 1 -ExpandProperty CurrentBrightness)",
        )?;
        let val: u32 = text
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .parse()
            .map_err(|_| format!("无法解析内屏亮度读数: {text}"))?;
        Ok(val.min(100) as u8)
    }

    pub fn set_brightness(pct: u8) -> Result<(), String> {
        let clamped = pct.min(100);
        let script = format!(
            "$m = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods | Select-Object -First 1; if ($null -eq $m) {{ throw '未检测到内屏亮度接口' }}; Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{ Timeout = [uint32]1; Brightness = [byte]{clamped} }} | Out-Null"
        );
        run_ps_hidden(&script)?;
        Ok(())
    }

    pub fn query_radios() -> (Option<bool>, Option<bool>) {
        let Ok(op) = Radio::GetRadiosAsync() else {
            return (None, None);
        };
        let Ok(radios) = op.join() else {
            return (None, None);
        };
        let mut wifi = None;
        let mut bt = None;
        for r in radios {
            if let (Ok(kind), Ok(state)) = (r.Kind(), r.State()) {
                let is_on = state == RadioState::On;
                if kind == RadioKind::WiFi {
                    wifi = Some(is_on);
                } else if kind == RadioKind::Bluetooth {
                    bt = Some(is_on);
                }
            }
        }
        (wifi, bt)
    }

    pub fn set_radio(target: RadioTarget, on: bool) -> Result<(), String> {
        let access = Radio::RequestAccessAsync()
            .map_err(|e| format!("请求无线控制权限失败: {e}"))?
            .join()
            .map_err(|e| format!("等待无线控制权限失败: {e}"))?;
        if access != RadioAccessStatus::Allowed {
            return Err("系统未授权修改无线电开关状态".to_string());
        }
        let radios = Radio::GetRadiosAsync()
            .map_err(|e| format!("枚举无线设备失败: {e}"))?
            .join()
            .map_err(|e| format!("等待无线设备列表失败: {e}"))?;
        let want_kind = match target {
            RadioTarget::WiFi => RadioKind::WiFi,
            RadioTarget::Bluetooth => RadioKind::Bluetooth,
        };
        let want_state = if on {
            RadioState::On
        } else {
            RadioState::Off
        };
        let mut found = false;
        for r in radios {
            if r.Kind().ok() == Some(want_kind) {
                found = true;
                r.SetStateAsync(want_state)
                    .map_err(|e| format!("切换无线状态失败: {e}"))?
                    .join()
                    .map_err(|e| format!("等待无线切换完成失败: {e}"))?;
            }
        }
        if !found {
            return Err(match target {
                RadioTarget::WiFi => "未检测到可控制的 Wi-Fi 适配器".to_string(),
                RadioTarget::Bluetooth => "未检测到可控制的蓝牙适配器".to_string(),
            });
        }
        Ok(())
    }

    struct ComScope(bool);
    impl ComScope {
        fn enter() -> Self {
            // SAFETY: 仅在后台工作线程内初始化/配对释放 MTA。
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            Self(hr.is_ok())
        }
    }
    impl Drop for ComScope {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: 仅当 `CoInitializeEx` 返回成功时配对调用 `CoUninitialize`。
                unsafe { CoUninitialize() };
            }
        }
    }

    fn default_mic_volume() -> Result<(ComScope, IAudioEndpointVolume), String> {
        let scope = ComScope::enter();
        // SAFETY: 创建系统标准 MMDeviceEnumerator 并读取默认麦克风端点。
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .map_err(|e| format!("初始化音频枚举器失败: {e}"))?;
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }
            .map_err(|e| format!("未检测到默认麦克风设备: {e}"))?;
        let vol: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None) }
            .map_err(|e| format!("激活麦克风音量接口失败: {e}"))?;
        Ok((scope, vol))
    }

    pub fn query_mic_muted() -> Result<bool, String> {
        let (_scope, vol) = default_mic_volume()?;
        // SAFETY: COM 接口有效，返回当前静音布尔状态。
        let muted = unsafe { vol.GetMute() }.map_err(|e| format!("读取麦克风静音状态失败: {e}"))?;
        Ok(muted.as_bool())
    }

    pub fn set_mic_muted(muted: bool) -> Result<(), String> {
        let (_scope, vol) = default_mic_volume()?;
        // SAFETY: 传 `std::ptr::null()` 作为事件上下文指针。
        unsafe { vol.SetMute(muted, std::ptr::null()) }
            .map_err(|e| format!("设置麦克风静音失败: {e}"))?;
        Ok(())
    }

    pub fn query_touchpad_enabled() -> Option<bool> {
        let subkey: Vec<u16> =
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\PrecisionTouchPad\\Status\0"
                .encode_utf16()
                .collect();
        let val_name: Vec<u16> = "Enabled\0".encode_utf16().collect();
        let mut hkey = HKEY::default();
        // SAFETY: 只读打开当前用户注册表键，读取后立即关闭。
        let open = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                None,
                KEY_READ,
                &mut hkey,
            )
        };
        if open.is_err() {
            return None;
        }
        let mut data: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let res = unsafe {
            RegGetValueW(
                hkey,
                None,
                PCWSTR(val_name.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut data as *mut u32).cast()),
                Some(&mut size),
            )
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if res.is_ok() {
            Some(data != 0)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_system_quick_round_trips() {
        assert_eq!(set_brightness(120, true).unwrap(), 100);
        assert_eq!(query_brightness(true).unwrap(), 100);
        assert_eq!(set_brightness(45, true).unwrap(), 45);
        assert_eq!(set_radio(RadioTarget::WiFi, false, true).unwrap(), false);
        assert_eq!(set_radio(RadioTarget::Bluetooth, false, true).unwrap(), false);
        assert_eq!(set_mic_muted(true, true).unwrap(), true);

        let st = query_system_quick(true);
        assert_eq!(st.brightness_pct, Some(45));
        assert_eq!(st.wifi_on, Some(false));
        assert_eq!(st.bluetooth_on, Some(false));
        assert_eq!(st.mic_muted, Some(true));
        assert_eq!(st.touchpad_enabled, Some(true));
        assert!(open_touchpad_settings(true).is_ok());
    }
}
