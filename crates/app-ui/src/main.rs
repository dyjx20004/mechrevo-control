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
mod profiles;
mod state;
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
        Monitor,
        Moon,
        Palette,
        Power,
        RefreshCw,
        RotateCw,
        Settings2,
        ShieldCheck,
        SlidersHorizontal,
        Sparkles,
        Sun,
        Terminal,
        Thermometer,
        TriangleAlert,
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

    gpui_platform::application()
        .with_assets(AppAssets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            apply_to_gpui(
                prefs.surface_theme,
                prefs.accent,
                prefs.radius,
                prefs.glow,
                cx,
            );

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
                )
            });

            // `--minimized` 冷启动时不创建主窗口与 D3D11 SwapChain，直接驻留托盘。
            if !start_minimized {
                host.update(cx, |h, cx| {
                    h.show_or_open_window(cx);
                });
            }
        });
}
