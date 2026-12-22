//! WMI `AcpiTest_EventULong` 独立线程热键监听（绝不在 GPUI 主线程初始化 COM）。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HotkeyEvent {
    FanModeSwitch,        // 0xB0
    FanBoostUpdate,       // 0xA7
    KeyboardLedLevel(u8), // 0x3B..=0x3F -> 0..=4
    WinKeyLock(bool),     // 0x40=true, 0x41=false
    FnLockChange,         // 0xB8
    Unknown(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HotkeyStatus {
    Connecting,
    Listening,
    Unavailable(String),
    Stopped,
}

pub const fn decode_scancode(code: u32) -> HotkeyEvent {
    match code {
        0xB0 => HotkeyEvent::FanModeSwitch,
        0xA7 => HotkeyEvent::FanBoostUpdate,
        0x3B..=0x3F => HotkeyEvent::KeyboardLedLevel((code - 0x3B) as u8),
        0x40 => HotkeyEvent::WinKeyLock(true),
        0x41 => HotkeyEvent::WinKeyLock(false),
        0xB8 => HotkeyEvent::FnLockChange,
        other => HotkeyEvent::Unknown(other),
    }
}

#[derive(Debug, Clone)]
pub enum HotkeyMessage {
    Status(HotkeyStatus),
    Event(HotkeyEvent),
}

pub struct HotkeyListener {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl HotkeyListener {
    /// 启动独立 WMI 监听线程；即使 WMI 暂不可用也优雅降级并自动退避重试，绝不阻塞主 UI。
    pub fn spawn(enabled: bool) -> (Self, Receiver<HotkeyMessage>) {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        if !enabled {
            let _ = tx.send(HotkeyMessage::Status(HotkeyStatus::Unavailable(
                "Mock 模式下未启用 WMI 热键监听".to_string(),
            )));
            return (Self { stop, handle: None }, rx);
        }

        let stop_clone = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name("mr-hotkey-wmi".to_string())
            .spawn(move || run_wmi_loop(stop_clone, tx))
            .ok();

        (Self { stop, handle }, rx)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // WMI 阻塞迭代器可能等待内核事件，不长时间阻塞 UI 退出。
        if let Some(h) = self.handle.take()
            && h.is_finished()
        {
            let _ = h.join();
        }
    }
}

impl Drop for HotkeyListener {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
fn run_wmi_loop(stop: Arc<AtomicBool>, tx: Sender<HotkeyMessage>) {
    use std::collections::HashMap;
    use wmi::{Variant, WMIConnection};

    let backoffs = [
        Duration::from_secs(2),
        Duration::from_secs(5),
        Duration::from_secs(15),
    ];
    let mut attempt = 0usize;

    while !stop.load(Ordering::Relaxed) {
        let _ = tx.send(HotkeyMessage::Status(HotkeyStatus::Connecting));
        let conn = match WMIConnection::with_namespace_path(r"root\WMI") {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(HotkeyMessage::Status(HotkeyStatus::Unavailable(format!(
                    "无法连接 root\\WMI: {e}"
                ))));
                sleep_interruptible(&stop, backoffs[attempt.min(backoffs.len() - 1)]);
                attempt = attempt.saturating_add(1);
                continue;
            }
        };

        match conn.raw_notification("SELECT * FROM AcpiTest_EventULong") {
            Ok(iter) => {
                attempt = 0;
                let _ = tx.send(HotkeyMessage::Status(HotkeyStatus::Listening));
                for item in iter {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(map) = item {
                        if let Some(code) = extract_ulong(&map) {
                            let _ = tx.send(HotkeyMessage::Event(decode_scancode(code)));
                        }
                    } else {
                        break;
                    }
                }
            }
            Err(e) => {
                let _ = tx.send(HotkeyMessage::Status(HotkeyStatus::Unavailable(format!(
                    "WMI 热键订阅不可用: {e}"
                ))));
            }
        }

        if stop.load(Ordering::Relaxed) {
            break;
        }
        sleep_interruptible(&stop, backoffs[attempt.min(backoffs.len() - 1)]);
        attempt = attempt.saturating_add(1);
    }

    let _ = tx.send(HotkeyMessage::Status(HotkeyStatus::Stopped));

    fn extract_ulong(map: &HashMap<String, Variant>) -> Option<u32> {
        match map.get("ULong") {
            Some(Variant::UI4(v)) => Some(*v),
            Some(Variant::I4(v)) => u32::try_from(*v).ok(),
            Some(Variant::UI8(v)) => u32::try_from(*v).ok(),
            Some(Variant::I8(v)) => u32::try_from(*v).ok(),
            Some(Variant::UI2(v)) => Some(u32::from(*v)),
            Some(Variant::UI1(v)) => Some(u32::from(*v)),
            _ => None,
        }
    }
}

#[cfg(not(windows))]
fn run_wmi_loop(_stop: Arc<AtomicBool>, tx: Sender<HotkeyMessage>) {
    let _ = tx.send(HotkeyMessage::Status(HotkeyStatus::Unavailable(
        "当前非 Windows 平台".to_string(),
    )));
}

#[cfg(windows)]
fn sleep_interruptible(stop: &AtomicBool, dur: Duration) {
    let step = Duration::from_millis(200);
    let mut elapsed = Duration::ZERO;
    while elapsed < dur && !stop.load(Ordering::Relaxed) {
        let s = (dur - elapsed).min(step);
        thread::sleep(s);
        elapsed += s;
    }
}
