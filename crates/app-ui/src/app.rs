//! 应用级宿主 `AppHost`（持有长生命周期硬件线程与托盘）+ 可销毁窗口视图 `MechrevoApp`。
//!
//! 关闭窗口最小化至托盘时会真正销毁 GPUI 窗口与 D3D11 SwapChain，点击托盘图标按需重建窗口。

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Bounds, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Point, Render, Styled, Subscription, TitlebarOptions,
    Window, WindowBounds, WindowHandle, WindowOptions, div, px, size,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::InputState;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_component::{Disableable as _, Icon, Root, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::registers::{PerfMode, PowerLimits, default_fan_table};
use hw_core::{HardwareController, SafetyGuard, TelemetryService, UNLOCK_CONFIRMATION};

use crate::autostart;
use crate::components::banner::{BannerAction, render_banner};
use crate::components::fan_curve_canvas::{CurveCoords, apply_drag_point, hit_test_point};
use crate::components::toast::render_toasts;
use crate::components::write_lock_dialog::{WriteLockDialogEvent, render_write_lock_dialog};
use crate::display;
use crate::state::{AppStore, NavTab, ToastLevel, extract_local_hms, format_hotkey_event};
use crate::theme::{MONO_FONT_FAMILY, Palette, UiPrefs, apply_to_gpui};
use crate::tray::{TrayAction, TrayController};
use crate::views::battery_keyboard::render_battery_keyboard;
use crate::views::diagnostics::{DiagnosticsAction, render_diagnostics};
use crate::views::fan_curve::{FanCurveAction, render_fan_curve};
use crate::views::overview::{OverviewAction, render_overview};
use crate::views::performance::{PerfAction, render_performance};
use crate::worker::{
    CommandOutcome, POLL_FOREGROUND, POLL_HIDDEN, WorkerCmd, WorkerEvent, WorkerHandle,
};

pub const WINDOW_TITLE: &str = "GM5HG0A Control";

/// 应用级宿主实体：无窗口时仍常驻后台托盘，负责硬件轮询、托盘事件、自动刷新率与窗口生命周期。
pub struct AppHost {
    pub store: AppStore,
    pub worker: WorkerHandle,
    pub tray: Option<TrayController>,
    pub active_window: Option<WindowHandle<Root>>,
    last_ac_online: Option<bool>,
    _pump_task: gpui::Task<()>,
}

impl AppHost {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cx: &mut Context<Self>,
        telemetry: Arc<TelemetryService>,
        guard: Arc<SafetyGuard>,
        controller: Arc<HardwareController>,
        prefs: UiPrefs,
        is_mock: bool,
        allow_write_arg: bool,
        audit_path_display: String,
        start_minimized: bool,
    ) -> Self {
        let mut store = AppStore::new(
            prefs.last_tab,
            prefs.theme,
            prefs.minimize_to_tray,
            is_mock,
            allow_write_arg,
            audit_path_display,
        );
        store.window_hidden = start_minimized;
        store.auto_refresh_on_power = prefs.auto_refresh_on_power;
        store.ac_refresh_hz = prefs.ac_refresh_hz;
        store.dc_refresh_hz = prefs.dc_refresh_hz;
        store.sync_refresh_with_mode = prefs.sync_refresh_with_mode;
        store.display_refresh = display::query_display_refresh(is_mock);
        store.autostart_enabled = if is_mock {
            false
        } else {
            autostart::is_autostart_enabled()
        };

        let worker = WorkerHandle::spawn(telemetry, guard, controller, is_mock);
        if start_minimized {
            worker.send(WorkerCmd::SetPollingInterval(POLL_HIDDEN));
        }

        let tray = match TrayController::install() {
            Ok(t) => Some(t),
            Err(err) => {
                log::warn!("系统托盘初始化失败（将以普通窗口模式运行）: {err}");
                None
            }
        };

        if let Some(t) = &tray {
            t.sync_state(
                false,
                true,
                false,
                store.display_refresh.current_hz,
                &store.display_refresh.supported_hz,
                "GM5HG0A Control | 正在初始化...",
            );
        }

        // 主线程轻量异步泵：每 100ms 非阻塞消费后台事件 + 托盘事件 + Toast 过期清理。
        let pump_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let ok = this
                    .update(cx, |host, cx| {
                        host.pump_events(cx);
                    })
                    .is_ok();
                if !ok {
                    break;
                }
            }
        });

        Self {
            store,
            worker,
            tray,
            active_window: None,
            last_ac_online: None,
            _pump_task: pump_task,
        }
    }

    pub fn save_prefs(&self) {
        UiPrefs {
            theme: self.store.theme_mode,
            minimize_to_tray: self.store.minimize_to_tray,
            last_tab: self.store.active_tab,
            auto_refresh_on_power: self.store.auto_refresh_on_power,
            ac_refresh_hz: self.store.ac_refresh_hz,
            dc_refresh_hz: self.store.dc_refresh_hz,
            sync_refresh_with_mode: self.store.sync_refresh_with_mode,
        }
        .save();
    }

    fn build_tooltip(&self) -> String {
        match &self.store.telemetry {
            Some(t) => format!(
                "GM5HG0A | CPU {}°C? · GPU {}°C | {}/{} RPM",
                t.cpu_temp, t.gpu_temp, t.cpu_fan_rpm, t.gpu_fan_rpm
            ),
            None => "GM5HG0A Control | 正在读取硬件遥测...".to_string(),
        }
    }

    fn sync_tray(&self) {
        if let Some(tray) = &self.tray {
            let tooltip = self.build_tooltip();
            tray.sync_state(
                self.store.can_write(),
                self.store.is_read_only(),
                self.store.state.as_ref().is_some_and(|s| s.fan_boost),
                self.store.display_refresh.current_hz,
                &self.store.display_refresh.supported_hz,
                &tooltip,
            );
        }
    }

    /// 激活已有窗口，或在托盘销毁态按需重建主窗口（恢复前台 `1500ms` 轮询）。
    pub fn show_or_open_window(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.active_window {
            let alive = handle
                .update(cx, |_, window, _| {
                    window.activate_window();
                })
                .is_ok();
            if alive {
                cx.activate(true);
                return;
            }
            self.active_window = None;
        }

        self.store.window_hidden = false;
        self.store.display_refresh = display::query_display_refresh(self.store.is_mock);
        if !self.store.is_mock {
            self.store.autostart_enabled = autostart::is_autostart_enabled();
        }
        self.worker
            .send(WorkerCmd::SetPollingInterval(POLL_FOREGROUND));
        self.worker.send(WorkerCmd::RefreshNow {
            include_state: true,
            include_audit: false,
        });

        let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(900.), px(600.))),
            titlebar: Some(TitlebarOptions {
                title: Some(WINDOW_TITLE.into()),
                ..Default::default()
            }),
            show: true,
            ..Default::default()
        };

        let host_entity = cx.entity().clone();
        let opening = cx.open_window(options, move |window, cx| {
            window.set_window_title(WINDOW_TITLE);
            let view = cx.new(|cx| MechrevoApp::new(host_entity.clone(), window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        });

        cx.spawn(async move |this, cx| match opening.await {
            Ok(handle) => {
                let _ = this.update(cx, |host, cx| {
                    host.active_window = Some(handle);
                    cx.activate(true);
                });
            }
            Err(err) => {
                log::error!("按需打开主窗口失败: {err:#}");
            }
        })
        .detach();
    }

    /// 主窗口关闭入托盘后清空句柄并降频后台轮询至 `5000ms`。
    pub fn on_window_closed(&mut self, cx: &mut Context<Self>) {
        self.active_window = None;
        self.store.window_hidden = true;
        self.store.write_lock_dialog_open = false;
        self.worker.send(WorkerCmd::SetPollingInterval(POLL_HIDDEN));
        self.sync_tray();
        cx.notify();
    }

    pub fn send_mode(&mut self, mode: PerfMode, pls: Option<PowerLimits>) {
        if self.store.is_busy("set_mode") {
            return;
        }
        self.store.busy_actions.insert("set_mode");
        self.worker.send(WorkerCmd::SetMode { mode, pls });
    }

    pub fn send_fan_boost(&mut self, enabled: bool) {
        if self.store.is_busy("fan_boost") {
            return;
        }
        self.store.busy_actions.insert("fan_boost");
        self.worker.send(WorkerCmd::SetFanBoost(enabled));
    }

    pub fn apply_refresh_rate(&mut self, target_hz: u32, reason: Option<&str>) {
        match display::set_display_refresh_hz(target_hz, self.store.is_mock) {
            Ok(applied) => {
                self.store.display_refresh.current_hz = applied;
                let msg = match reason {
                    Some(r) => format!("{r}：已切换刷新率至 {applied} Hz"),
                    None => format!("已切换刷新率至 {applied} Hz"),
                };
                self.store.push_toast(ToastLevel::Success, msg);
            }
            Err(err) => {
                self.store.push_toast(ToastLevel::Error, err);
            }
        }
        self.sync_tray();
    }

    fn pump_events(&mut self, cx: &mut Context<Self>) {
        let mut dirty = false;

        while let Some(ev) = self.worker.try_recv() {
            dirty = true;
            match ev {
                WorkerEvent::HealthUpdated(h) => {
                    self.store.health = Some(h);
                }
                WorkerEvent::TelemetryUpdated(snap) => {
                    // 检测 AC/DC 电源边沿变化，若开启自动刷新率则执行切换。
                    let curr_ac = snap.battery.ac_online;
                    if let (Some(prev), Some(curr)) = (self.last_ac_online, curr_ac)
                        && prev != curr
                        && self.store.auto_refresh_on_power
                    {
                        let target_hz = if curr {
                            self.store.ac_refresh_hz
                        } else {
                            self.store.dc_refresh_hz
                        };
                        let label = if curr { "已接通电源" } else { "已切换电池供电" };
                        self.apply_refresh_rate(target_hz, Some(label));
                    }
                    if curr_ac.is_some() {
                        self.last_ac_online = curr_ac;
                    }
                    self.store.apply_telemetry(snap);
                }
                WorkerEvent::StateUpdated(st) => {
                    self.store.apply_state(st);
                }
                WorkerEvent::AuditUpdated(entries) => {
                    self.store.audit = entries;
                }
                WorkerEvent::OfflineError(msg) => {
                    self.store.offline_error = Some(msg);
                    self.store.loading = false;
                }
                WorkerEvent::CommandFinished { action, result } => {
                    self.store.busy_actions.remove(action);
                    match result {
                        Ok(CommandOutcome::WriteLockChanged { read_only }) => {
                            if read_only {
                                self.store.push_toast(ToastLevel::Info, "EC 写入已重新锁定只读");
                            } else {
                                self.store
                                    .push_toast(ToastLevel::Warning, "EC 写入已解锁，请谨慎操作");
                                self.store.write_lock_dialog_open = false;
                                self.store.write_lock_error = None;
                            }
                        }
                        Ok(CommandOutcome::ModeChanged(res)) => {
                            if res.power_limits_written {
                                self.store.draft_pl = Some(res.power_limits);
                                self.store.draft_pl_dirty = false;
                            }
                            self.store.push_toast(
                                ToastLevel::Success,
                                format!("性能模式已切换为 {:?}", res.requested_mode),
                            );
                            if self.store.sync_refresh_with_mode {
                                let target_hz = match res.requested_mode {
                                    PerfMode::Office => self.store.dc_refresh_hz,
                                    PerfMode::Gaming | PerfMode::Turbo => self.store.ac_refresh_hz,
                                    PerfMode::Custom => self.store.display_refresh.current_hz,
                                };
                                if target_hz != self.store.display_refresh.current_hz {
                                    self.apply_refresh_rate(target_hz, Some("模式联动"));
                                }
                            }
                        }
                        Ok(CommandOutcome::FanBoostChanged(res)) => {
                            self.store.push_toast(
                                ToastLevel::Success,
                                if res.enabled {
                                    "已开启一键强冷"
                                } else {
                                    "已关闭强冷模式"
                                },
                            );
                        }
                        Ok(CommandOutcome::FanCurveSaved(res)) => {
                            self.store.draft_fan.cpu = res.fan_table.cpu;
                            self.store.draft_fan.gpu = res.fan_table.gpu;
                            self.store.draft_fan.enable = res.enabled;
                            self.store.draft_fan.dirty = false;
                            self.store.push_toast(
                                ToastLevel::Success,
                                format!("已写入 {} 字节风扇表", res.written_registers),
                            );
                        }
                        Ok(CommandOutcome::FanCurveReset(res)) => {
                            self.store.draft_fan.cpu = res.fan_table.cpu;
                            self.store.draft_fan.gpu = res.fan_table.gpu;
                            self.store.draft_fan.dirty = false;
                            self.store.push_toast(
                                ToastLevel::Success,
                                format!("已恢复 {:?} 官方默认风扇表", res.mode),
                            );
                        }
                        Ok(CommandOutcome::BatteryModeChanged(res)) => {
                            self.store.push_toast(
                                ToastLevel::Success,
                                format!("电池保护模式已切换为 {:?}", res.mode),
                            );
                        }
                        Err(err) => {
                            if action == "write_lock" {
                                self.store.write_lock_error = Some(err.message.clone());
                            }
                            self.store.push_toast(
                                ToastLevel::Error,
                                format!("[{}] {}", err.code.as_str(), err.message),
                            );
                        }
                    }
                }
                WorkerEvent::HotkeyStatus(status) => {
                    self.store.hotkey_status = status;
                }
                WorkerEvent::HotkeyTriggered(ev) => {
                    self.store.last_hotkey = Some(ev);
                    self.store.last_hotkey_time = Some(extract_local_hms(""));
                    self.store.push_toast(
                        ToastLevel::Info,
                        format!("热键事件: {}", format_hotkey_event(ev)),
                    );
                }
            }
        }

        if self.store.prune_toasts() {
            dirty = true;
        }

        let tray_actions = self
            .tray
            .as_ref()
            .map(|t| t.poll_actions())
            .unwrap_or_default();
        for act in tray_actions {
            match act {
                TrayAction::ShowWindow => self.show_or_open_window(cx),
                TrayAction::SetMode(mode) => self.send_mode(mode, None),
                TrayAction::SetRefreshRate(hz) => self.apply_refresh_rate(hz, Some("托盘切换")),
                TrayAction::ToggleFanBoost => {
                    let next = !self.store.state.as_ref().is_some_and(|s| s.fan_boost);
                    self.send_fan_boost(next);
                }
                TrayAction::RelockReadOnly => {
                    self.store.busy_actions.insert("write_lock");
                    self.worker.send(WorkerCmd::SetWriteLock {
                        read_only: true,
                        confirm: None,
                    });
                }
                TrayAction::Quit => {
                    self.worker.shutdown();
                    cx.quit();
                    return;
                }
            }
            dirty = true;
        }

        if dirty {
            self.sync_tray();
            cx.notify();
        }
    }
}

/// 轻量化窗口视图：仅持有窗口级控件状态与 `host` 实体引用，可随时安全销毁重建。
pub struct MechrevoApp {
    host: Entity<AppHost>,
    unlock_input: Entity<InputState>,
    pl1_slider: Entity<SliderState>,
    pl2_slider: Entity<SliderState>,
    pl4_slider: Entity<SliderState>,
    dragging_fan_idx: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl MechrevoApp {
    pub fn new(host: Entity<AppHost>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let init_pl = host
            .read(cx)
            .store
            .draft_pl
            .unwrap_or(PowerLimits { pl1: 65, pl2: 65, pl4: 100 });

        let unlock_input = cx.new(|cx| InputState::new(window, cx).placeholder(UNLOCK_CONFIRMATION));
        let pl1_slider = cx.new(|_| {
            SliderState::new()
                .min(15.0)
                .max(90.0)
                .step(1.0)
                .default_value(f32::from(init_pl.pl1))
        });
        let pl2_slider = cx.new(|_| {
            SliderState::new()
                .min(15.0)
                .max(90.0)
                .step(1.0)
                .default_value(f32::from(init_pl.pl2))
        });
        let pl4_slider = cx.new(|_| {
            SliderState::new()
                .min(15.0)
                .max(100.0)
                .step(1.0)
                .default_value(f32::from(init_pl.pl4))
        });

        let mut subs = Vec::new();
        // 监听宿主状态变化并重绘当前窗口。
        subs.push(cx.observe(&host, |_, _, cx| cx.notify()));

        for (which, slider) in [(1u8, &pl1_slider), (2u8, &pl2_slider), (4u8, &pl4_slider)] {
            let h = host.clone();
            subs.push(cx.subscribe(slider, move |_this, _slider, ev: &SliderEvent, cx| {
                let (SliderEvent::Change(val) | SliderEvent::Release(val)) = ev;
                let v = val.end().round() as u8;
                h.update(cx, |host, cx| {
                    let mut cur = host.store.draft_pl.unwrap_or(PowerLimits {
                        pl1: 65,
                        pl2: 65,
                        pl4: 100,
                    });
                    match which {
                        1 => cur.pl1 = v.clamp(15, 90),
                        2 => cur.pl2 = v.clamp(15, 90),
                        _ => cur.pl4 = v.clamp(15, 100),
                    }
                    host.store.draft_pl = Some(cur);
                    host.store.draft_pl_dirty = true;
                    cx.notify();
                });
            }));
        }

        // 关闭窗口时若开启最小化到托盘，则真正返回 true 销毁窗口以释放 D3D11 SwapChain。
        let host_close = host.clone();
        window.on_window_should_close(cx, move |_window, cx| {
            host_close.update(cx, |h, cx| {
                if h.store.minimize_to_tray && h.tray.is_some() {
                    h.on_window_closed(cx);
                } else {
                    h.worker.shutdown();
                    cx.quit();
                }
            });
            true
        });

        Self {
            host,
            unlock_input,
            pl1_slider,
            pl2_slider,
            pl4_slider,
            dragging_fan_idx: None,
            _subscriptions: subs,
        }
    }

    fn sync_pl_sliders(&self, pls: PowerLimits, window: &mut Window, cx: &mut Context<Self>) {
        self.pl1_slider.update(cx, |s, cx| {
            s.set_value(SliderValue::Single(f32::from(pls.pl1)), window, cx);
        });
        self.pl2_slider.update(cx, |s, cx| {
            s.set_value(SliderValue::Single(f32::from(pls.pl2)), window, cx);
        });
        self.pl4_slider.update(cx, |s, cx| {
            s.set_value(SliderValue::Single(f32::from(pls.pl4)), window, cx);
        });
    }
}

impl Render for MechrevoApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let host_entity = self.host.clone();
        // 仅在非脏状态时先同步滑块位置，避免与下方 `store_ref` 不可变借用冲突。
        {
            let st = &self.host.read(cx).store;
            if st.active_tab == NavTab::Performance
                && !st.draft_pl_dirty
                && let Some(pl) = st.draft_pl
            {
                let cur1 = self.pl1_slider.read(cx).value().end().round() as u8;
                let cur2 = self.pl2_slider.read(cx).value().end().round() as u8;
                let cur4 = self.pl4_slider.read(cx).value().end().round() as u8;
                if (cur1, cur2, cur4) != (pl.pl1, pl.pl2, pl.pl4) {
                    self.sync_pl_sliders(pl, window, cx);
                }
            }
        }
        let store_ref = &self.host.read(cx).store;
        let palette = Palette::for_mode(store_ref.theme_mode);
        let active_tab = store_ref.active_tab;

        // 1. 左侧固定 220px 侧栏
        let mut sidebar = div()
            .w(px(220.))
            .flex_shrink_0()
            .h_full()
            .bg(palette.surface)
            .border_r_1()
            .border_color(palette.border)
            .flex()
            .flex_col()
            .justify_between()
            .p(px(14.));

        let mut nav_group = div().flex().flex_col().gap(px(4.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(8.))
                .pb(px(14.))
                .mb(px(8.))
                .border_b_1()
                .border_color(palette.border)
                .child(
                    div()
                        .size(px(30.))
                        .rounded(px(8.))
                        .bg(palette.accent_soft)
                        .border_1()
                        .border_color(palette.accent_border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(IconName::Cpu).size(px(16.)).text_color(palette.accent)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(palette.fg)
                                .child("GM5HG0A"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(palette.fg_subtle)
                                .child("翼龙 15 Pro 控制台"),
                        ),
                ),
        );

        for tab in NavTab::ALL {
            let selected = active_tab == tab;
            let icon = match tab {
                NavTab::Overview => IconName::LayoutDashboard,
                NavTab::Performance => IconName::Zap,
                NavTab::FanCurve => IconName::Fan,
                NavTab::BatteryKeyboard => IconName::BatteryCharging,
                NavTab::Diagnostics => IconName::ShieldCheck,
            };
            let h = host_entity.clone();
            nav_group = nav_group.child(
                div()
                    .id(("nav-tab", tab as usize))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(10.))
                    .bg(if selected {
                        palette.accent_soft
                    } else {
                        palette.surface
                    })
                    .border_1()
                    .border_color(if selected {
                        palette.accent_border
                    } else {
                        palette.surface
                    })
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        h.update(cx, |host, cx| {
                            host.store.active_tab = tab;
                            host.save_prefs();
                            if tab == NavTab::Diagnostics {
                                host.store.display_refresh =
                                    display::query_display_refresh(host.store.is_mock);
                                if !host.store.is_mock {
                                    host.store.autostart_enabled = autostart::is_autostart_enabled();
                                }
                                host.worker.send(WorkerCmd::AuditReload(200));
                            }
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9.))
                            .child(Icon::new(icon).size(px(16.)).text_color(if selected {
                                palette.accent
                            } else {
                                palette.fg_muted
                            }))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(if selected {
                                        palette.fg
                                    } else {
                                        palette.fg_muted
                                    })
                                    .child(tab.title()),
                            ),
                    )
                    .children(if selected {
                        Some(div().size(px(6.)).rounded(px(999.)).bg(palette.accent))
                    } else {
                        None
                    }),
            );
        }

        let pid_badge = store_ref
            .health
            .as_ref()
            .and_then(|h| h.project_id)
            .map(|v| format!("0x{v:02X}"))
            .unwrap_or_else(|| "--".to_string());
        let mode_label = if store_ref.is_mock { "Mock 演示" } else { "实机通道" };
        let ro_caption = if store_ref.is_hard_read_only() {
            "IOCTL 前硬只读"
        } else if store_ref.is_read_only() {
            "软件只读保护中"
        } else {
            "可写模式已解锁"
        };
        let is_dark = store_ref.theme_mode.is_dark();
        let theme_h = host_entity.clone();

        sidebar = sidebar.child(nav_group).child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .pt(px(12.))
                .border_t_1()
                .border_color(palette.border)
                .child(
                    div()
                        .p(px(10.))
                        .rounded(px(10.))
                        .bg(palette.card)
                        .border_1()
                        .border_color(palette.border)
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(11.5))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(palette.fg)
                                        .child(mode_label),
                                )
                                .child(
                                    div()
                                        .font_family(MONO_FONT_FAMILY)
                                        .text_color(palette.accent)
                                        .child(pid_badge),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(palette.fg_subtle)
                                .child(ro_caption),
                        ),
                )
                .child(
                    Button::new("theme-toggle")
                        .secondary()
                        .small()
                        .icon(if is_dark { IconName::Sun } else { IconName::Moon })
                        .label(if is_dark { "切换浅色主题" } else { "切换深色主题" })
                        .on_click(move |_, _, cx| {
                            theme_h.update(cx, |host, cx| {
                                host.store.theme_mode = host.store.theme_mode.toggle();
                                apply_to_gpui(host.store.theme_mode, cx);
                                host.save_prefs();
                                cx.notify();
                            });
                        }),
                ),
        );

        // 2. 顶部 56px 标题栏
        let is_ro = store_ref.is_read_only();
        let wl_label = if store_ref.is_hard_read_only() {
            "硬只读"
        } else if is_ro {
            "只读锁定"
        } else {
            "已解锁"
        };
        let fan_boost = store_ref.state.as_ref().is_some_and(|s| s.fan_boost);
        let can_write = store_ref.can_write();
        let boost_busy = store_ref.is_busy("fan_boost");
        let last_clock = store_ref.last_updated_clock.clone();
        let is_offline = store_ref.offline_error.is_some();
        let wl_h = host_entity.clone();
        let unlock_input = self.unlock_input.clone();
        let boost_h = host_entity.clone();

        let topbar = div()
            .w_full()
            .h(px(56.))
            .flex_shrink_0()
            .px(px(20.))
            .bg(palette.surface)
            .border_b_1()
            .border_color(palette.border)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.fg)
                            .child(active_tab.title()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(palette.fg_subtle)
                            .child(active_tab.subtitle()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(999.))
                            .bg(palette.card)
                            .border_1()
                            .border_color(palette.border)
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(11.5))
                            .font_family(MONO_FONT_FAMILY)
                            .text_color(palette.fg_muted)
                            .child(div().size(px(7.)).rounded(px(999.)).bg(if is_offline {
                                palette.danger
                            } else {
                                palette.success
                            }))
                            .child(format!("实时 · {last_clock}")),
                    )
                    .child(
                        Button::new("topbar-wl")
                            .small()
                            .secondary()
                            .icon(if is_ro {
                                IconName::Lock
                            } else {
                                IconName::LockOpen
                            })
                            .label(wl_label)
                            .on_click(move |_, window, cx| {
                                unlock_input.update(cx, |inp, cx| inp.set_value("", window, cx));
                                wl_h.update(cx, |host, cx| {
                                    host.store.write_lock_dialog_open = true;
                                    host.store.write_lock_error = None;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        if fan_boost {
                            Button::new("topbar-boost").danger()
                        } else {
                            Button::new("topbar-boost").outline()
                        }
                        .small()
                        .label(if fan_boost { "强冷运行中" } else { "强力冷却" })
                        .disabled(!can_write || boost_busy)
                        .on_click(move |_, _, cx| {
                            boost_h.update(cx, |host, cx| {
                                host.send_fan_boost(!fan_boost);
                                cx.notify();
                            });
                        }),
                    ),
            );

        // 3. 优先级横幅
        let banner_h = host_entity.clone();
        let banner = render_banner(store_ref, &palette, move |act, cx| {
            banner_h.update(cx, |host, cx| match act {
                BannerAction::OpenWriteLock => {
                    host.store.write_lock_dialog_open = true;
                    host.store.write_lock_error = None;
                    cx.notify();
                }
                BannerAction::Retry => {
                    host.worker.send(WorkerCmd::RefreshNow {
                        include_state: true,
                        include_audit: false,
                    });
                }
            });
        });

        // 4. 当前活跃视图
        let content = match active_tab {
            NavTab::Overview => {
                let h = host_entity.clone();
                render_overview(store_ref, &palette, move |act, cx| {
                    h.update(cx, |host, _cx| match act {
                        OverviewAction::SetMode(m) => host.send_mode(m, None),
                        OverviewAction::ToggleFanBoost => {
                            let next = !host.store.state.as_ref().is_some_and(|s| s.fan_boost);
                            host.send_fan_boost(next);
                        }
                    });
                })
            }
            NavTab::Performance => {
                let h = host_entity.clone();
                render_performance(
                    store_ref,
                    &self.pl1_slider,
                    &self.pl2_slider,
                    &self.pl4_slider,
                    &palette,
                    move |act, cx| {
                        h.update(cx, |host, cx| match act {
                            PerfAction::SelectMode(PerfMode::Custom) => {
                                if let Some(pl) = host.store.draft_pl {
                                    host.send_mode(PerfMode::Custom, Some(pl));
                                }
                            }
                            PerfAction::SelectMode(m) => host.send_mode(m, None),
                            PerfAction::AdjustPl { which, delta } => {
                                let mut cur = host.store.draft_pl.unwrap_or(PowerLimits {
                                    pl1: 65,
                                    pl2: 65,
                                    pl4: 100,
                                });
                                match which {
                                    1 => cur.pl1 = (cur.pl1 as i16 + delta).clamp(15, 90) as u8,
                                    2 => cur.pl2 = (cur.pl2 as i16 + delta).clamp(15, 90) as u8,
                                    _ => cur.pl4 = (cur.pl4 as i16 + delta).clamp(15, 100) as u8,
                                }
                                host.store.draft_pl = Some(cur);
                                host.store.draft_pl_dirty = true;
                                cx.notify();
                            }
                            PerfAction::ApplyCustomPl => {
                                if let Some(pl) = host.store.draft_pl {
                                    host.send_mode(PerfMode::Custom, Some(pl));
                                }
                            }
                            PerfAction::DiscardPl => {
                                host.store.discard_pl_draft();
                                cx.notify();
                            }
                        });
                    },
                )
            }
            NavTab::FanCurve => {
                let h_act = host_entity.clone();
                let h_down = host_entity.clone();
                let h_move = host_entity.clone();
                let view_down = cx.entity().clone();
                let view_move = cx.entity().clone();
                let view_up = cx.entity().clone();
                render_fan_curve(
                    store_ref,
                    &palette,
                    move |act, cx| {
                        h_act.update(cx, |host, cx| match act {
                            FanCurveAction::SwitchSide(side) => {
                                host.store.draft_fan.side = side;
                                host.store.draft_fan.selected_slot = None;
                                cx.notify();
                            }
                            FanCurveAction::SelectRef(preset) => {
                                host.store.draft_fan.ref_mode = preset;
                                cx.notify();
                            }
                            FanCurveAction::LoadRefIntoDraft => {
                                let table = default_fan_table(host.store.draft_fan.ref_mode);
                                host.store.draft_fan.apply_table(&table);
                                host.store.push_toast(
                                    ToastLevel::Info,
                                    format!(
                                        "已载入 {:?} 官方参考表到草稿",
                                        host.store.draft_fan.ref_mode
                                    ),
                                );
                                cx.notify();
                            }
                            FanCurveAction::ToggleEnable(en) => {
                                host.store.draft_fan.enable = en;
                                host.store.draft_fan.dirty = true;
                                cx.notify();
                            }
                            FanCurveAction::SelectSlot(idx) => {
                                host.store.draft_fan.selected_slot = Some(idx);
                                cx.notify();
                            }
                            FanCurveAction::AdjustSlotDuty { idx, delta } => {
                                let curve = host.store.draft_fan.active_curve_mut();
                                let cur_t = f32::from(curve[idx].up_t);
                                let cur_d = (curve[idx].duty as i16 + delta).clamp(0, 100) as f32;
                                apply_drag_point(curve, idx, cur_t, cur_d);
                                host.store.draft_fan.dirty = true;
                                cx.notify();
                            }
                            FanCurveAction::ApplyCurve => {
                                if !host.store.is_busy("set_fan_curve") {
                                    host.store.busy_actions.insert("set_fan_curve");
                                    host.worker.send(WorkerCmd::SetFanCurve {
                                        cpu: host.store.draft_fan.cpu,
                                        gpu: host.store.draft_fan.gpu,
                                        enable: host.store.draft_fan.enable,
                                    });
                                }
                            }
                            FanCurveAction::DiscardDraft => {
                                host.store.discard_fan_draft();
                                cx.notify();
                            }
                            FanCurveAction::ResetDefault => {
                                if !host.store.is_busy("reset_fan_curve") {
                                    host.store.busy_actions.insert("reset_fan_curve");
                                    host.worker.send(WorkerCmd::ResetFanCurve(
                                        host.store.draft_fan.ref_mode,
                                    ));
                                }
                            }
                        });
                    },
                    move |pos: Point<Pixels>, bounds: Bounds<Pixels>, _w, cx| {
                        let hit = h_down.update(cx, |host, cx| {
                            if !host.store.can_write() {
                                return None;
                            }
                            let c = CurveCoords::from_bounds(
                                bounds.origin.x.into(),
                                bounds.origin.y.into(),
                                bounds.size.width.into(),
                                bounds.size.height.into(),
                            );
                            let curve = host.store.draft_fan.active_curve();
                            let found =
                                hit_test_point(curve, c, pos.x.into(), pos.y.into(), 14.0);
                            host.store.draft_fan.selected_slot = found;
                            cx.notify();
                            found
                        });
                        view_down.update(cx, |app, _| app.dragging_fan_idx = hit);
                    },
                    move |pos: Point<Pixels>, bounds: Bounds<Pixels>, _w, cx| {
                        let Some(idx) = view_move.read(cx).dragging_fan_idx else {
                            return;
                        };
                        let stop = h_move.update(cx, |host, cx| {
                            if !host.store.can_write() {
                                return true;
                            }
                            let c = CurveCoords::from_bounds(
                                bounds.origin.x.into(),
                                bounds.origin.y.into(),
                                bounds.size.width.into(),
                                bounds.size.height.into(),
                            );
                            let temp = c.x_to_temp(pos.x.into());
                            let duty = c.y_to_duty(pos.y.into());
                            apply_drag_point(host.store.draft_fan.active_curve_mut(), idx, temp, duty);
                            host.store.draft_fan.dirty = true;
                            cx.notify();
                            false
                        });
                        if stop {
                            view_move.update(cx, |app, _| app.dragging_fan_idx = None);
                        }
                    },
                    move |_w, cx| {
                        view_up.update(cx, |app, _| app.dragging_fan_idx = None);
                    },
                )
            }
            NavTab::BatteryKeyboard => {
                let h = host_entity.clone();
                render_battery_keyboard(store_ref, &palette, move |mode, cx| {
                    h.update(cx, |host, _| {
                        if !host.store.is_busy("battery_mode") {
                            host.store.busy_actions.insert("battery_mode");
                            host.worker.send(WorkerCmd::SetBatteryMode(mode));
                        }
                    });
                })
            }
            NavTab::Diagnostics => {
                let h = host_entity.clone();
                render_diagnostics(store_ref, &palette, move |act, cx| {
                    h.update(cx, |host, cx| match act {
                        DiagnosticsAction::OpenWriteLock => {
                            host.store.write_lock_dialog_open = true;
                            host.store.write_lock_error = None;
                            cx.notify();
                        }
                        DiagnosticsAction::RelockNow => {
                            host.store.busy_actions.insert("write_lock");
                            host.worker.send(WorkerCmd::SetWriteLock {
                                read_only: true,
                                confirm: None,
                            });
                        }
                        DiagnosticsAction::RefreshAudit => {
                            host.worker.send(WorkerCmd::AuditReload(200));
                        }
                        DiagnosticsAction::SetFilter(f) => {
                            host.store.audit_filter = f;
                            cx.notify();
                        }
                        DiagnosticsAction::ToggleMinimizeToTray(val) => {
                            host.store.minimize_to_tray = val;
                            host.save_prefs();
                            cx.notify();
                        }
                        DiagnosticsAction::ToggleAutostart(val) => {
                            match autostart::set_autostart_enabled(val, host.store.is_mock) {
                                Ok(new_val) => {
                                    host.store.autostart_enabled = new_val;
                                    host.store.push_toast(
                                        ToastLevel::Success,
                                        if new_val {
                                            "已开启开机静默自启（硬只读 · --minimized）"
                                        } else {
                                            "已关闭开机静默自启"
                                        },
                                    );
                                }
                                Err(err) => {
                                    host.store.push_toast(ToastLevel::Error, err);
                                }
                            }
                            cx.notify();
                        }
                        DiagnosticsAction::SetRefreshRate(hz) => {
                            host.apply_refresh_rate(hz, None);
                            cx.notify();
                        }
                        DiagnosticsAction::ToggleAutoRefreshOnPower(val) => {
                            host.store.auto_refresh_on_power = val;
                            host.save_prefs();
                            cx.notify();
                        }
                        DiagnosticsAction::ToggleSyncRefreshWithMode(val) => {
                            host.store.sync_refresh_with_mode = val;
                            host.save_prefs();
                            cx.notify();
                        }
                    });
                })
            }
        };

        // 5. 写入锁模态弹窗 + Toast 栈
        let wl_h = host_entity.clone();
        let inp_for_confirm = self.unlock_input.clone();
        let dialog = render_write_lock_dialog(
            store_ref,
            &self.unlock_input,
            &palette,
            move |ev, _w, cx| match ev {
                WriteLockDialogEvent::Close => {
                    wl_h.update(cx, |host, cx| {
                        host.store.write_lock_dialog_open = false;
                        host.store.write_lock_error = None;
                        cx.notify();
                    });
                }
                WriteLockDialogEvent::ConfirmUnlock => {
                    let text = inp_for_confirm.read(cx).value().to_string();
                    wl_h.update(cx, |host, _| {
                        host.store.busy_actions.insert("write_lock");
                        host.worker.send(WorkerCmd::SetWriteLock {
                            read_only: false,
                            confirm: Some(text.trim().to_string()),
                        });
                    });
                }
                WriteLockDialogEvent::LockNow => {
                    wl_h.update(cx, |host, cx| {
                        host.store.busy_actions.insert("write_lock");
                        host.worker.send(WorkerCmd::SetWriteLock {
                            read_only: true,
                            confirm: None,
                        });
                        host.store.write_lock_dialog_open = false;
                        cx.notify();
                    });
                }
            },
        );

        let toast_h = host_entity.clone();
        let toasts = render_toasts(&store_ref.toasts, &palette, move |id, cx| {
            toast_h.update(cx, |host, cx| {
                host.store.dismiss_toast(id);
                cx.notify();
            });
        });

        div()
            .relative()
            .size_full()
            .bg(palette.bg)
            .text_color(palette.fg)
            .flex()
            .overflow_hidden()
            .child(sidebar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(topbar)
                    .child(
                        div()
                            .id("main-scroll-area")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .p(px(20.))
                            .flex()
                            .flex_col()
                            .gap(px(16.))
                            .children(banner)
                            .child(content),
                    ),
            )
            .children(toasts)
            .children(dialog)
    }
}
