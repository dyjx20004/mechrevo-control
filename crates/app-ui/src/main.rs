//! `mechrevo-control` 桌面控制台入口：CLI 解析、单实例保护、退出安全锁与 GPUI 启动。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod color_profile;
mod components;
mod conflict_killer;
mod dgpu;
mod display;
mod mock_gpu;
mod power_ctl;
mod profiles;
mod state;
mod system_quick;
mod theme;
mod tray;
mod views;
mod worker;

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, QuitMode};
use hw_core::{
    AcpiEcBus, EcBus, HardwareController, MockEcBus, NvmlReader, SafetyGuard, SystemReader,
    TelemetryService,
};

use crate::app::AppHost;
use crate::theme::{UiPrefs, apply_to_gpui};

gpui_kit_assets::icon_assets!(
    AppAssets,
    [
        Activity,
        BatteryCharging,
        BatteryFull,
        BatteryLow,
        BatteryMedium,
        Bluetooth,
        Check,
        ChevronDown,
        ChevronLeft,
        ChevronRight,
        CircleAlert,
        CircleCheck,
        CircleX,
        Close,
        Copy,
        Cpu,
        Eye,
        EyeOff,
        Fan,
        Gauge,
        HardDrive,
        Info,
        Keyboard,
        Layers,
        LayoutDashboard,
        Leaf,
        Loader,
        LoaderCircle,
        Lock,
        LockOpen,
        MemoryStick,
        Mic,
        MicOff,
        Monitor,
        Moon,
        MousePointer,
        Palette,
        Power,
        RefreshCw,
        RotateCw,
        Settings2,
        ShieldAlert,
        ShieldCheck,
        SlidersHorizontal,
        Sparkles,
        Sun,
        SunMedium,
        Terminal,
        Thermometer,
        TriangleAlert,
        Wifi,
        Wrench,
        Zap,
    ]
);

#[derive(Debug, Clone)]
struct CliOptions {
    mock: bool,
    read_only: bool,
    audit_path: PathBuf,
    minimized: bool,
}

impl CliOptions {
    fn parse() -> Self {
        let mut mock = false;
        let mut read_only = false;
        let mut minimized = false;
        let mut audit_path = default_audit_path();

        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--mock" => mock = true,
                "--read-only" => read_only = true,
                // 兼容旧快捷方式与命令行参数：默认已支持窗口内按钮解锁，仍保持初始软件锁定。
                "--allow-write" => read_only = false,
                "--minimized" => minimized = true,
                "--audit-path" => {
                    if let Some(val) = args.next() {
                        audit_path = PathBuf::from(val);
                    }
                }
                other if other.starts_with("--audit-path=") => {
                    let val = other.trim_start_matches("--audit-path=");
                    if !val.is_empty() {
                        audit_path = PathBuf::from(val);
                    }
                }
                _ => {}
            }
        }

        Self {
            mock,
            read_only,
            audit_path,
            minimized,
        }
    }
}

fn default_audit_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        return dir.join("logs").join("audit.jsonl");
    }
    PathBuf::from("logs").join("audit.jsonl")
}

/// Windows 命名互斥体单实例守卫（防止双开抢写 EC）。
const WAKE_EVENT_NAME: &str = "Local\\MechrevoControl_GM5HG0A_WakeEvent\0";

#[cfg(windows)]
fn signal_existing_instance() {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
    use windows::core::PCWSTR;

    let name: Vec<u16> = WAKE_EVENT_NAME.encode_utf16().collect();
    // SAFETY: `name` 为以 NUL 结尾的合法 UTF-16 字符串，句柄成功打开后立即置位并关闭。
    unsafe {
        if let Ok(handle) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) {
            let _ = SetEvent(handle);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(not(windows))]
fn signal_existing_instance() {}

/// Windows 命名自动重置事件监听器：次实例双击启动时唤醒主实例已驻留托盘的窗口。
#[cfg(windows)]
struct WakeServer {
    handle: windows::Win32::Foundation::HANDLE,
    shutdown: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
impl WakeServer {
    fn start() -> Option<(Self, std::sync::mpsc::Receiver<()>)> {
        use std::sync::atomic::{AtomicBool, Ordering};
        use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
        use windows::core::PCWSTR;

        let name: Vec<u16> = WAKE_EVENT_NAME.encode_utf16().collect();
        // SAFETY: 创建本进程持有的 auto-reset 命名事件；析构时先通知线程退出再 join 后 CloseHandle。
        let handle = unsafe { CreateEventW(None, false, false, PCWSTR(name.as_ptr())) }.ok()?;
        let (tx, rx) = std::sync::mpsc::channel();
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_thread = Arc::clone(&shutdown);
        let raw_handle = handle.0 as usize;

        let thread = std::thread::Builder::new()
            .name("mr-wake-listener".to_string())
            .spawn(move || {
                let h = HANDLE(raw_handle as *mut core::ffi::c_void);
                loop {
                    // SAFETY: `WakeServer::drop` 保证在本线程完全退出后才关闭句柄。
                    let wait = unsafe { WaitForSingleObject(h, INFINITE) };
                    if shutdown_thread.load(Ordering::Acquire) {
                        break;
                    }
                    if wait == WAIT_OBJECT_0 && tx.send(()).is_err() {
                        break;
                    }
                }
            })
            .ok();

        Some((
            Self {
                handle,
                shutdown,
                thread,
            },
            rx,
        ))
    }
}

#[cfg(windows)]
impl Drop for WakeServer {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::SetEvent;

        self.shutdown.store(true, Ordering::Release);
        // SAFETY: 置位唤醒阻塞的等待线程，待 join 完成后再关闭唯一句柄。
        unsafe {
            let _ = SetEvent(self.handle);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(not(windows))]
struct WakeServer;

#[cfg(not(windows))]
impl WakeServer {
    fn start() -> Option<(Self, std::sync::mpsc::Receiver<()>)> {
        None
    }
}

#[cfg(windows)]
struct SingleInstanceGuard {
    handle: windows::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl SingleInstanceGuard {
    fn acquire() -> Option<Self> {
        use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
        use windows::Win32::System::Threading::CreateMutexW;
        use windows::core::PCWSTR;

        let name: Vec<u16> = "Local\\MechrevoControl_GM5HG0A_SingleInstance\0"
            .encode_utf16()
            .collect();
        // SAFETY: `name` 为以 NUL 结尾的合法 UTF-16 字符串，返回的句柄由 `Drop` 关闭。
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.ok()?;
        let err = unsafe { GetLastError() };
        if err == ERROR_ALREADY_EXISTS {
            // SAFETY: 句柄有效，重复实例立即关闭并返回 None。
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
            }
            return None;
        }
        Some(Self { handle })
    }
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        // SAFETY: 本结构体独占该互斥体句柄，仅在析构时关闭一次。
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

#[cfg(not(windows))]
struct SingleInstanceGuard;

#[cfg(not(windows))]
impl SingleInstanceGuard {
    fn acquire() -> Option<Self> {
        Some(Self)
    }
}

struct HostGlobal(#[allow(dead_code)] gpui::Entity<AppHost>);

impl gpui::Global for HostGlobal {}

struct SafeShutdownGuard(Arc<HardwareController>);

impl Drop for SafeShutdownGuard {
    fn drop(&mut self) {
        self.0.try_safe_shutdown();
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let opts = CliOptions::parse();

    let Some(_instance_guard) = SingleInstanceGuard::acquire() else {
        signal_existing_instance();
        log::warn!("检测到已有 mechrevo-control 实例在运行，已发送唤醒信号并退出当前重复进程。");
        return;
    };
    let (wake_server, wake_rx) = match WakeServer::start() {
        Some((srv, rx)) => (Some(srv), Some(rx)),
        None => (None, None),
    };
    let _wake_server = wake_server;

    // 构建硬件核心层：默认软件只读锁定（可在窗口内点按钮解锁），仅显式 --read-only 禁用底层可写通道。
    let sys_reader = Arc::new(SystemReader::new());
    let bus: Arc<dyn EcBus> = if opts.mock {
        Arc::new(MockEcBus::with_options(true, true, std::time::Duration::ZERO))
    } else {
        Arc::new(AcpiEcBus::open(!opts.read_only))
    };
    let conflict_detector: Arc<dyn Fn() -> Result<Vec<String>, String> + Send + Sync> = if opts.mock
    {
        Arc::new(|| Ok(Vec::new()))
    } else {
        let conflict_sys = Arc::clone(&sys_reader);
        Arc::new(move || conflict_sys.detect_conflicts())
    };
    let guard = Arc::new(SafetyGuard::new(
        Arc::clone(&bus),
        true,
        conflict_detector,
        opts.audit_path.clone(),
    ));
    let controller = Arc::new(HardwareController::new(Arc::clone(&bus), Arc::clone(&guard)));
    let nvml: Option<Arc<dyn hw_core::GpuTelemetrySource>> = if opts.mock {
        Some(Arc::new(mock_gpu::MockGpuSource::new()))
    } else {
        Some(Arc::new(NvmlReader::new(None)))
    };
    let telemetry = Arc::new(TelemetryService::new(
        Arc::clone(&bus),
        nvml,
        Arc::clone(&sys_reader),
    ));

    // 安装 panic hook：崩溃时仅重锁只读，绝不盲写 EC。
    let panic_ctrl = Arc::clone(&controller);
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        panic_ctrl.try_safe_shutdown();
        prev_hook(info);
    }));
    let _shutdown_guard = SafeShutdownGuard(Arc::clone(&controller));

    let prefs = UiPrefs::load();
    let audit_display = opts.audit_path.display().to_string();
    let is_mock = opts.mock;
    let allow_write_arg = !opts.read_only;
    let start_minimized = opts.minimized;
    let mut wake_rx_opt = wake_rx;

    gpui_platform::application()
        .with_assets(AppAssets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            apply_to_gpui(prefs.skin, prefs.theme, prefs.ambient_glow, cx);

            let rx = wake_rx_opt.take();
            let host = cx.new(|cx| {
                AppHost::new(
                    cx,
                    Arc::clone(&telemetry),
                    Arc::clone(&guard),
                    Arc::clone(&controller),
                    prefs.clone(),
                    is_mock,
                    allow_write_arg,
                    audit_display.clone(),
                    start_minimized,
                    rx,
                )
            });
            // 全局强引用保活 AppHost：确保 `--minimized` 零窗口启动及关窗销毁进托盘后仍常驻运行。
            cx.set_global(HostGlobal(host.clone()));

            // `--minimized` 冷启动时不创建主窗口与 D3D11 SwapChain，直接驻留托盘。
            if !start_minimized {
                host.update(cx, |h, cx| {
                    h.show_or_open_window(cx);
                });
            }
        });
}
