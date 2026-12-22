//! `mechrevo-control` 桌面控制台入口：CLI 解析、单实例保护、退出安全锁与 GPUI 启动。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod components;
mod mock_gpu;
mod state;
mod theme;
mod tray;
mod views;
mod worker;

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, Bounds, QuitMode, WindowBounds, WindowOptions, px, size};
use gpui_component::Root;
use hw_core::{
    AcpiEcBus, EcBus, HardwareController, MockEcBus, NvmlReader, SafetyGuard, SystemReader,
    TelemetryService,
};

use crate::app::MechrevoApp;
use crate::theme::{UiPrefs, apply_to_gpui};

gpui_kit_assets::icon_assets!(
    AppAssets,
    [
        Activity,
        BatteryCharging,
        BatteryFull,
        BatteryLow,
        BatteryMedium,
        Check,
        ChevronDown,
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
        Info,
        Keyboard,
        LayoutDashboard,
        Leaf,
        Loader,
        LoaderCircle,
        Lock,
        LockOpen,
        MemoryStick,
        Moon,
        Settings2,
        ShieldCheck,
        Sun,
        TriangleAlert,
        Zap,
    ]
);

#[derive(Debug, Clone)]
struct CliOptions {
    mock: bool,
    allow_write: bool,
    audit_path: PathBuf,
    minimized: bool,
}

impl CliOptions {
    fn parse() -> Self {
        let mut mock = false;
        let mut allow_write = false;
        let mut minimized = false;
        let mut audit_path = default_audit_path();

        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--mock" => mock = true,
                "--allow-write" => allow_write = true,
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
            allow_write,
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
        log::warn!("检测到已有 mechrevo-control 实例在运行，退出当前重复进程。");
        return;
    };

    // 构建硬件核心层（默认硬只读，仅显式 --allow-write 才允许底层总线可写）。
    let sys_reader = Arc::new(SystemReader::new());
    let bus: Arc<dyn EcBus> = if opts.mock {
        Arc::new(MockEcBus::with_options(true, true, std::time::Duration::ZERO))
    } else {
        Arc::new(AcpiEcBus::open(opts.allow_write))
    };
    let conflict_sys = Arc::clone(&sys_reader);
    let conflict_detector = Arc::new(move || conflict_sys.detect_conflicts());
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
    let allow_write_arg = opts.allow_write;
    let start_minimized = opts.minimized;

    gpui_platform::application()
        .with_assets(AppAssets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            apply_to_gpui(prefs.theme, cx);

            let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(600.))),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(crate::app::WINDOW_TITLE.into()),
                    ..Default::default()
                }),
                show: !start_minimized,
                ..Default::default()
            };

            let telemetry = Arc::clone(&telemetry);
            let guard = Arc::clone(&guard);
            let controller = Arc::clone(&controller);
            let prefs = prefs.clone();
            let audit_display = audit_display.clone();

            let opening = cx.open_window(options, move |window, cx| {
                window.set_window_title(crate::app::WINDOW_TITLE);
                let view = cx.new(|cx| {
                    MechrevoApp::new(
                        window,
                        cx,
                        telemetry,
                        guard,
                        controller,
                        prefs,
                        is_mock,
                        allow_write_arg,
                        audit_display,
                        start_minimized,
                    )
                });
                cx.new(|cx| Root::new(view, window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(err) = opening.await {
                    log::error!("打开主窗口失败: {err:#}");
                    let _ = cx.update(|cx| cx.quit());
                } else {
                    let _ = cx.update(|cx| cx.activate(true));
                }
            })
            .detach();
        });
}
