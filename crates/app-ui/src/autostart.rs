//! 开机静默自启（`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`，严禁附加 `--allow-write`）。

use std::path::Path;

#[cfg(windows)]
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(windows)]
const VALUE_NAME: &str = "MechrevoControl";

/// 构造开机自启命令（强制带 `--minimized`，严禁附加 `--allow-write`）。
pub fn build_autostart_command(exe_path: &Path) -> String {
    format!("\"{}\" --minimized", exe_path.display())
}

/// 构造桌面快捷方式参数（默认安全只读为空参数，显式可写时传 `--allow-write`）。
pub fn build_shortcut_args(allow_write: bool) -> &'static str {
    if allow_write { "--allow-write" } else { "" }
}

/// 在当前用户桌面创建 `翼龙控制台.lnk` 快捷方式，复用 exe 内嵌资源 ID 1 图标。
pub fn create_desktop_shortcut(allow_write: bool, is_mock: bool) -> Result<String, String> {
    if is_mock {
        let mode = if allow_write { "可写" } else { "只读" };
        return Ok(format!("Mock 模式：已模拟创建桌面快捷方式（{mode}）"));
    }
    create_desktop_shortcut_os(allow_write)
}

#[cfg(windows)]
fn create_desktop_shortcut_os(allow_write: bool) -> Result<String, String> {
    use std::process::Command;

    let exe = std::env::current_exe().map_err(|e| format!("获取可执行文件路径失败: {e}"))?;
    let exe_str = exe.display().to_string().replace('\'', "''");
    let work_dir = exe
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default()
        .replace('\'', "''");
    let args = build_shortcut_args(allow_write);
    let script = format!(
        "$desktop = [Environment]::GetFolderPath('Desktop'); \
         $lnkPath = Join-Path $desktop '翼龙控制台.lnk'; \
         $ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut($lnkPath); \
         $s.TargetPath = '{exe_str}'; \
         $s.Arguments = '{args}'; \
         $s.WorkingDirectory = '{work_dir}'; \
         $s.IconLocation = '{exe_str},0'; \
         $s.Description = 'MECHREVO GM5HG0A 翼龙控制台'; \
         $s.Save(); \
         Write-Output $lnkPath"
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .output()
        .map_err(|e| format!("启动快捷方式创建进程失败: {e}"))?;

    if output.status.success() {
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let mode_label = if allow_write {
            "可写模式 --allow-write"
        } else {
            "安全只读模式"
        };
        Ok(format!("已创建桌面快捷方式（{mode_label}）: {path}"))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(format!("创建桌面快捷方式失败: {stderr}"))
    }
}

#[cfg(not(windows))]
fn create_desktop_shortcut_os(_allow_write: bool) -> Result<String, String> {
    Err("仅支持在 Windows 上创建桌面快捷方式".to_string())
}

#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().chain(std::iter::once(0)).collect();
    let val_name: Vec<u16> = VALUE_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    let mut hkey = HKEY::default();
    // SAFETY: `subkey` 为合法以 NUL 结尾的 UTF-16 字符串，打开成功后在函数内关闭。
    let open = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), None, KEY_READ, &mut hkey) };
    if open != ERROR_SUCCESS {
        return false;
    }
    let mut cb_data = 0u32;
    // SAFETY: 仅查询值是否存在及长度，`hkey` 有效。
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            None,
            Some(&mut cb_data),
        )
    };
    // SAFETY: `hkey` 由本函数成功打开，仅关闭一次。
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res == ERROR_SUCCESS && cb_data > 0
}

#[cfg(not(windows))]
pub fn is_autostart_enabled() -> bool {
    false
}

#[cfg(windows)]
pub fn set_autostart_enabled(enabled: bool, is_mock: bool) -> Result<bool, String> {
    if is_mock {
        return Ok(enabled);
    }
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
        RegOpenKeyExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().chain(std::iter::once(0)).collect();
    let val_name: Vec<u16> = VALUE_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    let mut hkey = HKEY::default();
    // SAFETY: `subkey` 为 NUL 结尾 UTF-16 字符串，仅操作当前用户 `HKCU\...\Run`。
    let open = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if open != ERROR_SUCCESS {
        return Err(format!("打开 HKCU Run 注册表键失败 (code={})", open.0));
    }

    let result = if enabled {
        match std::env::current_exe() {
            Ok(exe) => {
                let cmd = build_autostart_command(&exe);
                let utf16: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                let bytes: &[u8] = unsafe {
                    // SAFETY: `utf16` 为只读连续 `u16` 切片，转字节视图仅在本次调用内使用。
                    std::slice::from_raw_parts(utf16.as_ptr() as *const u8, utf16.len() * 2)
                };
                // SAFETY: `hkey`、`val_name`、`bytes` 均有效且含 NUL 终止符。
                let status = unsafe {
                    RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), None, REG_SZ, Some(bytes))
                };
                if status == ERROR_SUCCESS {
                    Ok(true)
                } else {
                    Err(format!("写入自启注册表失败 (code={})", status.0))
                }
            }
            Err(e) => Err(format!("获取可执行文件路径失败: {e}")),
        }
    } else {
        // SAFETY: 删除当前用户自启值；不存在时视作已禁用成功。
        let status = unsafe { RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr())) };
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(false)
        } else {
            Err(format!("删除自启注册表失败 (code={})", status.0))
        }
    };

    // SAFETY: `hkey` 由本函数成功打开，仅关闭一次。
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    result
}

#[cfg(not(windows))]
pub fn set_autostart_enabled(enabled: bool, _is_mock: bool) -> Result<bool, String> {
    Ok(enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn autostart_command_is_minimized_and_never_allows_write() {
        let p = PathBuf::from(r"D:\tools\mechrevo-control.exe");
        let cmd = build_autostart_command(&p);
        assert_eq!(cmd, "\"D:\\tools\\mechrevo-control.exe\" --minimized");
        assert!(!cmd.contains("--allow-write"));
    }

    #[test]
    fn desktop_shortcut_args_and_mock_work() {
        assert_eq!(build_shortcut_args(false), "");
        assert_eq!(build_shortcut_args(true), "--allow-write");
        assert!(create_desktop_shortcut(false, true).unwrap().contains("只读"));
        assert!(create_desktop_shortcut(true, true).unwrap().contains("可写"));
    }
}
