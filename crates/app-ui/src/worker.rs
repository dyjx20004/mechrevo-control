//! 独立后台硬件线程 `"mr-hw-worker"` 与 WMI 热键桥接。
//!
//! 所有 EC I/O、NVML 读取与互斥锁均严格隔离在本模块后台线程内，
//! GPUI 主线程只收发消息，永不阻塞或触碰 EC 锁。

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use hw_core::hotkey::HotkeyMessage;
use hw_core::registers::{BatteryMode, FanCurve, PerfMode, PowerLimits, PresetMode};
use hw_core::{
    AuditEntry, BatteryModeResult, CoreResult, DeviceState, FanBoostResult, FanCurveResult,
    HardwareController, HealthSnapshot, HotkeyEvent, HotkeyListener, HotkeyStatus, KeyboardResult,
    ModeResult, ResetCurveResult, SafetyGuard, SystemHardwareInfo, TelemetryService,
    TelemetrySnapshot, UNLOCK_CONFIRMATION,
};

pub const POLL_FOREGROUND: Duration = Duration::from_millis(1500);
pub const POLL_HIDDEN: Duration = Duration::from_millis(5000);
const AUDIT_DEFAULT_LIMIT: usize = 200;

#[derive(Debug, Clone)]
pub enum WorkerCmd {
    RefreshNow {
        include_state: bool,
        include_audit: bool,
    },
    SetPollingInterval(Duration),
    SetWriteLock {
        read_only: bool,
        confirm: Option<String>,
    },
    SetMode {
        mode: PerfMode,
        pls: Option<PowerLimits>,
    },
    SetFanBoost(bool),
    SetFanCurve {
        cpu: FanCurve,
        gpu: FanCurve,
        enable: bool,
    },
    ResetFanCurve(PresetMode),
    SetBatteryMode(BatteryMode),
    RestoreBatteryModeIfNeeded { target: BatteryMode },
    SetKeyboardBasic {
        enabled: bool,
        brightness: u8,
    },
    AuditReload(usize),
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum CommandOutcome {
    WriteLockChanged { read_only: bool },
    ModeChanged(ModeResult),
    FanBoostChanged(FanBoostResult),
    FanCurveSaved(FanCurveResult),
    FanCurveReset(ResetCurveResult),
    BatteryModeChanged(BatteryModeResult),
    BatteryModeRestored(BatteryModeResult),
    KeyboardChanged(KeyboardResult),
}

#[derive(Debug)]
pub enum WorkerEvent {
    TelemetryUpdated(TelemetrySnapshot),
    StateUpdated(DeviceState),
    HealthUpdated(HealthSnapshot),
    HardwareInfoLoaded(SystemHardwareInfo),
    AuditUpdated(Vec<AuditEntry>),
    OfflineError(String),
    CommandFinished {
        action: &'static str,
        result: CoreResult<CommandOutcome>,
    },
    HotkeyStatus(HotkeyStatus),
    HotkeyTriggered(HotkeyEvent),
}

pub struct WorkerHandle {
    cmd_tx: Sender<WorkerCmd>,
    event_rx: Receiver<WorkerEvent>,
    thread: Option<JoinHandle<()>>,
    _hotkey_listener: HotkeyListener,
}

impl WorkerHandle {
    pub fn spawn(
        telemetry: Arc<TelemetryService>,
        guard: Arc<SafetyGuard>,
        controller: Arc<HardwareController>,
        is_mock: bool,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();

        // WMI 热键监听运行在独立线程，避免与 GPUI COM 模式冲突。
        let (hotkey_listener, hotkey_rx) = HotkeyListener::spawn(!is_mock);
        let hk_event_tx = event_tx.clone();
        let hk_cmd_tx = cmd_tx.clone();
        let _ = thread::Builder::new()
            .name("mr-hotkey-bridge".to_string())
            .spawn(move || {
                while let Ok(msg) = hotkey_rx.recv() {
                    match msg {
                        HotkeyMessage::Status(status) => {
                            if hk_event_tx.send(WorkerEvent::HotkeyStatus(status)).is_err() {
                                break;
                            }
                        }
                        HotkeyMessage::Event(ev) => {
                            // 仅通知 UI 并触发状态刷新，绝不自动替硬件写 EC。
                            if hk_event_tx.send(WorkerEvent::HotkeyTriggered(ev)).is_err() {
                                break;
                            }
                            let _ = hk_cmd_tx.send(WorkerCmd::RefreshNow {
                                include_state: true,
                                include_audit: false,
                            });
                        }
                    }
                }
            });

        let thread = thread::Builder::new()
            .name("mr-hw-worker".to_string())
            .spawn(move || {
                run_worker_loop(cmd_rx, event_tx, telemetry, guard, controller);
            })
            .ok();

        Self {
            cmd_tx,
            event_rx,
            thread,
            _hotkey_listener: hotkey_listener,
        }
    }

    pub fn send(&self, cmd: WorkerCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn try_recv(&self) -> Option<WorkerEvent> {
        self.event_rx.try_recv().ok()
    }

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(WorkerCmd::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_worker_loop(
    cmd_rx: Receiver<WorkerCmd>,
    event_tx: Sender<WorkerEvent>,
    telemetry: Arc<TelemetryService>,
    guard: Arc<SafetyGuard>,
    controller: Arc<HardwareController>,
) {
    let mut poll_interval = POLL_FOREGROUND;
    let mut next_poll = Instant::now();

    // 启动首轮立刻拉取静态硬件画像与完整快照（health + telemetry + state + audit）。
    let _ = event_tx.send(WorkerEvent::HardwareInfoLoaded(telemetry.hardware_info()));
    send_health(&event_tx, &telemetry, &guard);
    send_telemetry(&event_tx, &telemetry);
    send_state(&event_tx, &telemetry, &guard);
    send_audit(&event_tx, &guard, AUDIT_DEFAULT_LIMIT);
    next_poll = next_poll + poll_interval;

    loop {
        let wait = next_poll.saturating_duration_since(Instant::now());
        match cmd_rx.recv_timeout(wait) {
            Ok(cmd) => {
                if handle_cmd(cmd, &event_tx, &telemetry, &guard, &controller, &mut poll_interval) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                send_health(&event_tx, &telemetry, &guard);
                send_telemetry(&event_tx, &telemetry);
                next_poll = Instant::now() + poll_interval;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    controller.try_safe_shutdown();
}

fn handle_cmd(
    cmd: WorkerCmd,
    event_tx: &Sender<WorkerEvent>,
    telemetry: &TelemetryService,
    guard: &SafetyGuard,
    controller: &HardwareController,
    poll_interval: &mut Duration,
) -> bool {
    match cmd {
        WorkerCmd::Shutdown => return true,
        WorkerCmd::SetPollingInterval(dur) => {
            *poll_interval = dur.max(Duration::from_millis(500));
        }
        WorkerCmd::RefreshNow {
            include_state,
            include_audit,
        } => {
            send_health(event_tx, telemetry, guard);
            send_telemetry(event_tx, telemetry);
            if include_state {
                send_state(event_tx, telemetry, guard);
            }
            if include_audit {
                send_audit(event_tx, guard, AUDIT_DEFAULT_LIMIT);
            }
        }
        WorkerCmd::SetWriteLock { read_only, confirm } => {
            let result = guard
                .set_read_only(read_only, confirm.as_deref())
                .map(|ro| CommandOutcome::WriteLockChanged { read_only: ro });
            let _ = event_tx.send(WorkerEvent::CommandFinished {
                action: "write_lock",
                result,
            });
            send_health(event_tx, telemetry, guard);
            send_audit(event_tx, guard, AUDIT_DEFAULT_LIMIT);
        }
        WorkerCmd::SetMode { mode, pls } => {
            let result = controller
                .set_performance_mode(mode, pls)
                .map(CommandOutcome::ModeChanged);
            let _ = event_tx.send(WorkerEvent::CommandFinished {
                action: "set_mode",
                result,
            });
            send_state(event_tx, telemetry, guard);
            send_audit(event_tx, guard, AUDIT_DEFAULT_LIMIT);
        }
        WorkerCmd::SetFanBoost(enabled) => {
            let result = controller
                .set_fan_boost(enabled)
                .map(CommandOutcome::FanBoostChanged);
            let _ = event_tx.send(WorkerEvent::CommandFinished {
                action: "fan_boost",
                result,
            });
            send_audit(event_tx, guard, AUDIT_DEFAULT_LIMIT);
        }
        WorkerCmd::SetFanCurve { cpu, gpu, enable } => {
            let result = controller
                .set_fan_curve(&cpu, &gpu, enable)
                .map(CommandOutcome::FanCurveSaved);
            let _ = event_tx.send(WorkerEvent::CommandFinished {
                action: "set_fan_curve",
                result,
            });
            send_state(event_tx, telemetry, guard);
            send_audit(event_tx, guard, AUDIT_DEFAULT_LIMIT);
        }
        WorkerCmd::ResetFanCurve(mode) => {
            let result = controller
                .reset_fan_curve_default(mode)
                .map(CommandOutcome::FanCurveReset);
            let _ = event_tx.send(WorkerEvent::CommandFinished {
                action: "reset_fan_curve",
                result,
            });
            send_state(event_tx, telemetry, guard);
            send_audit(event_tx, guard, AUDIT_DEFAULT_LIMIT);
        }
        WorkerCmd::SetBatteryMode(mode) => {
            let result = controller
                .set_battery_mode(mode)
                .map(CommandOutcome::BatteryModeChanged);
            let _ = event_tx.send(WorkerEvent::CommandFinished {
                action: "battery_mode",
                result,
            });
            send_audit(event_tx, guard, AUDIT_DEFAULT_LIMIT);
        }
        WorkerCmd::RestoreBatteryModeIfNeeded { target } => {
            let health = telemetry.get_health(guard);
            if !health.driver_ok
                || health.project_id != Some(0x19)
                || !health.conflicts.is_empty()
                || !health.write_capable
            {
                return false;
            }
            if let Ok(state) = telemetry.get_state(guard)
                && state.battery_mode == Some(target)
            {
                return false;
            }
            let was_read_only = guard.is_read_only();
            let result = (|| {
                if was_read_only {
                    guard.set_read_only(false, Some(UNLOCK_CONFIRMATION))?;
                }
                let write_res = controller
                    .set_battery_mode(target)
                    .map(CommandOutcome::BatteryModeRestored);
                if was_read_only {
                    let _ = guard.set_read_only(true, None);
                }
                write_res
            })();
            let _ = event_tx.send(WorkerEvent::CommandFinished {
                action: "battery_restore",
                result,
            });
            send_health(event_tx, telemetry, guard);
            send_audit(event_tx, guard, AUDIT_DEFAULT_LIMIT);
        }
        WorkerCmd::SetKeyboardBasic {
            enabled,
            brightness,
        } => {
            let result = controller
                .set_keyboard_basic(enabled, brightness)
                .map(CommandOutcome::KeyboardChanged);
            let _ = event_tx.send(WorkerEvent::CommandFinished {
                action: "keyboard_basic",
                result,
            });
            send_audit(event_tx, guard, AUDIT_DEFAULT_LIMIT);
        }
        WorkerCmd::AuditReload(limit) => {
            send_audit(event_tx, guard, limit);
        }
    }
    false
}

fn send_health(
    event_tx: &Sender<WorkerEvent>,
    telemetry: &TelemetryService,
    guard: &SafetyGuard,
) {
    let health = telemetry.get_health(guard);
    let _ = event_tx.send(WorkerEvent::HealthUpdated(health));
}

fn send_telemetry(event_tx: &Sender<WorkerEvent>, telemetry: &TelemetryService) {
    match telemetry.get_telemetry() {
        Ok(snap) => {
            let _ = event_tx.send(WorkerEvent::TelemetryUpdated(snap));
        }
        Err(err) => {
            let _ = event_tx.send(WorkerEvent::OfflineError(err.message));
        }
    }
}

fn send_state(
    event_tx: &Sender<WorkerEvent>,
    telemetry: &TelemetryService,
    guard: &SafetyGuard,
) {
    if let Ok(state) = telemetry.get_state(guard) {
        let _ = event_tx.send(WorkerEvent::StateUpdated(state));
    }
}

fn send_audit(event_tx: &Sender<WorkerEvent>, guard: &SafetyGuard, limit: usize) {
    if let Ok(entries) = guard.read_audit(limit) {
        let _ = event_tx.send(WorkerEvent::AuditUpdated(entries));
    }
}
