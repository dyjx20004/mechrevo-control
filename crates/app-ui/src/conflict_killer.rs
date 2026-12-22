//! 一键结束原厂冲突进程与 `GCUBridge` 服务（严格白名单过滤，按需 UAC 提权，不改服务启动类型）。

use hw_core::OEM_CONFLICT_PROCESS_NAMES;

/// 大小写无关过滤出命中 `OEM_CONFLICT_PROCESS_NAMES` 白名单的冲突进程名。
pub fn filter_allowed_conflicts(conflicts: &[String]) -> Vec<String> {
    let mut allowed = Vec::new();
    for item in conflicts {
        let lower = item.trim().to_ascii_lowercase();
        if let Some(&canonical) = OEM_CONFLICT_PROCESS_NAMES
            .iter()
            .find(|name| name.to_ascii_lowercase() == lower)
        {
            if !allowed.iter().any(|x: &String| x == canonical) {
                allowed.push(canonical.to_string());
            }
        }
    }
    allowed
}

/// 按需提权停止 `GCUBridge` 服务并强制结束白名单内的原厂冲突进程（不修改服务启动类型）。
pub fn terminate_oem_conflicts(is_mock: bool, conflicts: &[String]) -> Result<String, String> {
    let allowed = filter_allowed_conflicts(conflicts);
    if allowed.is_empty() {
        return Err("未检测到可结束的原厂冲突进程".to_string());
    }
    if is_mock {
        return Ok(format!("Mock 模式：已模拟结束 {}", allowed.join(", ")));
    }
    terminate_oem_conflicts_os()
}

#[cfg(windows)]
fn terminate_oem_conflicts_os() -> Result<String, String> {
    use std::process::Command;

    // 固定静态脚本，不拼接任何外部输入，仅本次停止服务并清理白名单进程，不修改 StartupType。
    const INNER_SCRIPT: &str = "\
Stop-Service -Name 'GCUBridge' -Force -ErrorAction SilentlyContinue; \
Stop-Process -Name 'GCUService','GamingCenter3_Cross','GCUBridge' -Force -ErrorAction SilentlyContinue; \
Start-Sleep -Milliseconds 500";

    let encoded = encode_powershell_utf16le_base64(INNER_SCRIPT);
    let outer_script = format!(
        "try {{ \
            $p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -Wait -PassThru -WindowStyle Hidden \
                -ArgumentList @('-NoProfile', '-WindowStyle', 'Hidden', '-EncodedCommand', '{encoded}'); \
            if ($null -eq $p) {{ exit 1 }}; \
            exit $p.ExitCode \
        }} catch {{ \
            Write-Error $_.Exception.Message; \
            exit 1 \
        }}"
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &outer_script])
        .output()
        .map_err(|e| format!("启动提权清理进程失败: {e}"))?;

    if output.status.success() {
        Ok("已请求结束原厂冲突进程与 GCUBridge 服务，正在重新检测...".to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.is_empty() {
            Err("结束冲突进程已取消或失败（可能未通过管理员授权）".to_string())
        } else {
            Err(format!("结束冲突进程失败: {stderr}"))
        }
    }
}

#[cfg(windows)]
fn encode_powershell_utf16le_base64(script: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(not(windows))]
fn terminate_oem_conflicts_os() -> Result<String, String> {
    Err("仅支持在 Windows 上结束原厂冲突进程".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_allowed_conflicts_strictly_matches_oem_allowlist() {
        let input = vec![
            "gcuservice.exe".to_string(),
            "explorer.exe".to_string(),
            "GCUBridge.exe".to_string(),
            "notepad.exe".to_string(),
            "GCUService.exe".to_string(),
        ];
        assert_eq!(
            filter_allowed_conflicts(&input),
            vec!["GCUService.exe".to_string(), "GCUBridge.exe".to_string()]
        );
    }

    #[test]
    fn mock_terminate_validates_allowlist() {
        let ok = terminate_oem_conflicts(true, &["GCUService.exe".to_string(), "GCUBridge.exe".to_string()]);
        assert!(ok.is_ok());
        assert!(ok.unwrap().contains("GCUService.exe"));

        let err = terminate_oem_conflicts(true, &["explorer.exe".to_string(), "cmd.exe".to_string()]);
        assert!(err.is_err());
    }
}
