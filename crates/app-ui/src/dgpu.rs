//! `dGPU 周期` 独显强制休眠/释放（仅在用户主动点击时按需弹 UAC 提权执行，主程序保持普通权限）。

pub fn trigger_dgpu_cycle(is_mock: bool) -> Result<String, String> {
    if is_mock {
        return Ok("Mock 模式：已模拟重启 NVIDIA 独显设备（约 3 秒）".to_string());
    }
    trigger_dgpu_cycle_os()
}

#[cfg(windows)]
fn trigger_dgpu_cycle_os() -> Result<String, String> {
    use std::process::Command;

    // 仅按需发起 UAC 提权 PowerShell，禁用再启用 NVIDIA 显示适配器释放残留占用。
    let script = "Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile -Command \"Get-PnpDevice -Class Display | Where-Object { $_.FriendlyName -like ''*NVIDIA*'' } | ForEach-Object { Disable-PnpDevice -InstanceId $_.InstanceId -Confirm:$false; Start-Sleep -Seconds 2; Enable-PnpDevice -InstanceId $_.InstanceId -Confirm:$false }\"'";
    let output = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .output()
        .map_err(|e| format!("启动 UAC 独显重置进程失败: {e}"))?;

    if output.status.success() {
        Ok("已完成独显周期重置，D3Cold 休眠状态将在数秒内刷新".to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.is_empty() {
            Err("独显周期重置已取消或失败（可能未通过管理员授权）".to_string())
        } else {
            Err(format!("独显周期重置失败: {stderr}"))
        }
    }
}

#[cfg(not(windows))]
fn trigger_dgpu_cycle_os() -> Result<String, String> {
    Err("仅支持在 Windows 上执行 dGPU 周期重置".to_string())
}
