//! 根窗口壳层：220px 固定侧栏 + 56px 顶栏 + 优先级横幅 + 5 大视图 + 托盘与后台事件桥接。

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Bounds, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Point, Render, Styled, Subscription, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::InputState;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::registers::{PerfMode, PowerLimits, PresetMode, default_fan_table};
use hw_core::{HardwareController, SafetyGuard, TelemetryService, UNLOCK_CONFIRMATION};

use crate::components::banner::{BannerAction, render_banner};
use crate::components::fan_curve_canvas::{CurveCoords, apply_drag_point, hit_test_point};
use crate::components::toast::render_toasts;
use crate::components::write_lock_dialog::{WriteLockDialogEvent, render_write_lock_dialog};
use crate::state::{AppStore, FanSide, NavTab, ToastLevel, extract_local_hms, format_hotkey_event};
use crate::theme::{MONO_FONT_FAMILY, Palette, UiPrefs, apply_to_gpui};
use crate::tray::{TrayAction, TrayController};
use crate::views::battery_keyboard::render_battery_keyboard;
use crate::views::diagnostics::{DiagnosticsAction, render_diagnostics};
use crate::views::fan_curve::{FanCurveAction, render_fan_curve};
use crate::views::overview::{OverviewAction, render_overview};
use crate::views::performance::{PerfAction, render_performance};
use crate::worker::{CommandOutcome, POLL_FOREGROUND, POLL_HIDDEN, WorkerCmd, WorkerEvent, WorkerHandle};

pub const WINDOW_TITLE: &str = "GM5HG0A Control";

pub struct MechrevoApp {
    store: AppStore,
    worker: WorkerHandle,
    tray: Option<TrayController>,
    unlock_input: Entity<InputState>,
    pl1_slider: Entity<SliderState>,
    pl2_slider: Entity<SliderState>,
    pl4_slider: Entity<SliderState>,
    dragging_fan_idx: Option<usize>,
    _subscriptions: Vec<Subscription>,
    _poll_task: gpui::Task<()>,
}

impl MechrevoApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &mut Window,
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

        let unlock_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(UNLOCK_CONFIRMATION)
        });
        let pl1_slider = cx.new(|_| {
            SliderState::new()
                .min(15.0)
                .max(90.0)
                .step(1.0)
                .default_value(65.0)
        });
        let pl2_slider = cx.new(|_| {
            SliderState::new()
                .min(15.0)
                .max(90.0)
                .step(1.0)
                .default_value(65.0)
        });
        let pl4_slider = cx.new(|_| {
            SliderState::new()
                .min(15.0)
                .max(100.0)
                .step(1.0)
                .default_value(100.0)
        });

        let mut subs = Vec::new();
        for (which, slider) in [(1u8, &pl1_slider), (2u8, &pl2_slider), (4u8, &pl4_slider)] {
            subs.push(cx.subscribe(slider, move |this, _slider, ev: &SliderEvent, cx| {
                let (SliderEvent::Change(val) | SliderEvent::Release(val)) = ev;
                let v = val.end().round() as u8;
                let mut cur = this.store.draft_pl.unwrap_or(PowerLimits {
                    pl1: 65,
                    pl2: 65,
                    pl4: 100,
                });
                match which {
                    1 => cur.pl1 = v.clamp(15, 90),
                    2 => cur.pl2 = v.clamp(15, 90),
                    _ => cur.pl4 = v.clamp(15, 100),
                }
                this.store.draft_pl = Some(cur);
                this.store.draft_pl_dirty = true;
                cx.notify();
            }));
        }

        // 拦截关闭窗口事件：默认最小化到托盘并降频轮询（可在设置关闭）。
        let entity_for_close = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_window, cx| {
            let mut allow_close = true;
            let _ = entity_for_close.update(cx, |this, cx| {
                if this.store.minimize_to_tray && this.tray.is_some() {
                    this.hide_to_tray(cx);
                    allow_close = false;
                } else {
                    this.worker.shutdown();
                    cx.quit();
                }
            });
            allow_close
        });

        // 主线程轻量异步泵：每 100ms 非阻塞消费后台事件 + 托盘事件 + Toast 过期清理。
        let poll_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let should_continue = this
                    .update(cx, |app, cx| {
                        app.pump_events(cx);
                    })
                    .is_ok();
                if !should_continue {
                    break;
                }
            }
        });

        Self {
            store,
            worker,
            tray,
            unlock_input,
            pl1_slider,
            pl2_slider,
            pl4_slider,
            dragging_fan_idx: None,
            _subscriptions: subs,
            _poll_task: poll_task,
        }
    }

    fn save_prefs(&self) {
        UiPrefs {
            theme: self.store.theme_mode,
            minimize_to_tray: self.store.minimize_to_tray,
            last_tab: self.store.active_tab,
        }
        .save();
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

    fn pump_events(&mut self, cx: &mut Context<Self>) {
        let mut dirty = false;

        while let Some(ev) = self.worker.try_recv() {
            dirty = true;
            match ev {
                WorkerEvent::HealthUpdated(h) => {
                    self.store.health = Some(h);
                }
                WorkerEvent::TelemetryUpdated(snap) => {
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
                                self.store.push_toast(ToastLevel::Warning, "EC 写入已解锁，请谨慎操作");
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
                        }
                        Ok(CommandOutcome::FanBoostChanged(res)) => {
                            self.store.push_toast(
                                ToastLevel::Success,
                                if res.enabled { "已开启一键强冷" } else { "已关闭强冷模式" },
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

        // 消费系统托盘点击与右键菜单事件（先拷贝动作列表，避免与 `&self.tray` 借用冲突）。
        let tray_actions = self
            .tray
            .as_ref()
            .map(|t| t.poll_actions())
            .unwrap_or_default();
        for act in tray_actions {
            match act {
                TrayAction::ShowWindow => self.show_from_tray(cx),
                TrayAction::SetMode(mode) => self.send_mode(mode, None),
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
        if dirty && let Some(tray) = &self.tray {
            let tooltip = self.build_tooltip();
            tray.sync_state(
                self.store.can_write(),
                self.store.is_read_only(),
                self.store.state.as_ref().is_some_and(|s| s.fan_boost),
                &tooltip,
            );
        }

        if dirty {
            cx.notify();
        }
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

    fn hide_to_tray(&mut self, cx: &mut Context<Self>) {
        self.store.window_hidden = true;
        self.worker.send(WorkerCmd::SetPollingInterval(POLL_HIDDEN));
        set_main_window_visible(false);
        cx.notify();
    }

    fn show_from_tray(&mut self, cx: &mut Context<Self>) {
        self.store.window_hidden = false;
        self.worker
            .send(WorkerCmd::SetPollingInterval(POLL_FOREGROUND));
        self.worker.send(WorkerCmd::RefreshNow {
            include_state: true,
            include_audit: false,
        });
        set_main_window_visible(true);
        cx.activate(true);
        cx.notify();
    }

    fn send_mode(&mut self, mode: PerfMode, pls: Option<PowerLimits>) {
        if self.store.is_busy("set_mode") {
            return;
        }
        self.store.busy_actions.insert("set_mode");
        self.worker.send(WorkerCmd::SetMode { mode, pls });
    }

    fn send_fan_boost(&mut self, enabled: bool) {
        if self.store.is_busy("fan_boost") {
            return;
        }
        self.store.busy_actions.insert("fan_boost");
        self.worker.send(WorkerCmd::SetFanBoost(enabled));
    }

    fn open_write_lock_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.store.write_lock_dialog_open = true;
        self.store.write_lock_error = None;
        self.unlock_input.update(cx, |inp, cx| {
            inp.set_value("", window, cx);
        });
        cx.notify();
    }
}

impl Render for MechrevoApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_mode(self.store.theme_mode);
        let active_tab = self.store.active_tab;
        let view_entity = cx.entity().clone();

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
            let ent = view_entity.clone();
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
                        ent.update(cx, |app, cx| {
                            app.store.active_tab = tab;
                            app.save_prefs();
                            if tab == NavTab::Diagnostics {
                                app.worker.send(WorkerCmd::AuditReload(200));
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

        let pid_badge = self
            .store
            .health
            .as_ref()
            .and_then(|h| h.project_id)
            .map(|v| format!("0x{v:02X}"))
            .unwrap_or_else(|| "--".to_string());
        let mode_label = if self.store.is_mock { "Mock 演示" } else { "实机通道" };
        let theme_ent = view_entity.clone();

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
                                .child(if self.store.is_hard_read_only() {
                                    "IOCTL 前硬只读"
                                } else if self.store.is_read_only() {
                                    "软件只读保护中"
                                } else {
                                    "可写模式已解锁"
                                }),
                        ),
                )
                .child(
                    Button::new("theme-toggle")
                        .secondary()
                        .small()
                        .icon(if self.store.theme_mode.is_dark() {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        })
                        .label(if self.store.theme_mode.is_dark() {
                            "切换浅色主题"
                        } else {
                            "切换深色主题"
                        })
                        .on_click(move |_, _, cx| {
                            theme_ent.update(cx, |app, cx| {
                                app.store.theme_mode = app.store.theme_mode.toggle();
                                apply_to_gpui(app.store.theme_mode, cx);
                                app.save_prefs();
                                cx.notify();
                            });
                        }),
                ),
        );

        // 2. 顶部 56px 标题栏
        let wl_label = if self.store.is_hard_read_only() {
            "硬只读"
        } else if self.store.is_read_only() {
            "只读锁定"
        } else {
            "已解锁"
        };
        let fan_boost = self.store.state.as_ref().is_some_and(|s| s.fan_boost);
        let can_write = self.store.can_write();
        let wl_ent = view_entity.clone();
        let boost_ent = view_entity.clone();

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
                            .child(
                                div().size(px(7.)).rounded(px(999.)).bg(
                                    if self.store.offline_error.is_some() {
                                        palette.danger
                                    } else {
                                        palette.success
                                    },
                                ),
                            )
                            .child(format!("实时 · {}", self.store.last_updated_clock)),
                    )
                    .child(
                        Button::new("topbar-wl")
                            .small()
                            .secondary()
                            .icon(if self.store.is_read_only() {
                                IconName::Lock
                            } else {
                                IconName::LockOpen
                            })
                            .label(wl_label)
                            .on_click(move |_, window, cx| {
                                wl_ent.update(cx, |app, cx| {
                                    app.open_write_lock_dialog(window, cx);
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
                        .disabled(!can_write || self.store.is_busy("fan_boost"))
                        .on_click(move |_, _, cx| {
                            boost_ent.update(cx, |app, cx| {
                                app.send_fan_boost(!fan_boost);
                                cx.notify();
                            });
                        }),
                    ),
            );

        // 3. 优先级横幅
        let banner_ent = view_entity.clone();
        let banner = render_banner(&self.store, &palette, move |act, cx| {
            banner_ent.update(cx, |app, cx| match act {
                BannerAction::OpenWriteLock => {
                    app.store.write_lock_dialog_open = true;
                    app.store.write_lock_error = None;
                    cx.notify();
                }
                BannerAction::Retry => {
                    app.worker.send(WorkerCmd::RefreshNow {
                        include_state: true,
                        include_audit: false,
                    });
                }
            });
        });

        // 4. 当前活跃视图
        let ent = view_entity.clone();
        let content = match active_tab {
            NavTab::Overview => render_overview(&self.store, &palette, move |act, cx| {
                ent.update(cx, |app, _cx| match act {
                    OverviewAction::SetMode(m) => app.send_mode(m, None),
                    OverviewAction::ToggleFanBoost => {
                        let next = !app.store.state.as_ref().is_some_and(|s| s.fan_boost);
                        app.send_fan_boost(next);
                    }
                });
            }),
            NavTab::Performance => {
                // 仅在非脏状态时同步滑块位置，绝不打断用户拖拽。
                if !self.store.draft_pl_dirty
                    && let Some(pl) = self.store.draft_pl
                {
                    let cur1 = self.pl1_slider.read(cx).value().end().round() as u8;
                    let cur2 = self.pl2_slider.read(cx).value().end().round() as u8;
                    let cur4 = self.pl4_slider.read(cx).value().end().round() as u8;
                    if (cur1, cur2, cur4) != (pl.pl1, pl.pl2, pl.pl4) {
                        self.sync_pl_sliders(pl, window, cx);
                    }
                }
                let ent_perf = view_entity.clone();
                render_performance(
                    &self.store,
                    &self.pl1_slider,
                    &self.pl2_slider,
                    &self.pl4_slider,
                    &palette,
                    move |act, cx| {
                        ent_perf.update(cx, |app, cx| match act {
                            PerfAction::SelectMode(PerfMode::Custom) => {
                                if let Some(pl) = app.store.draft_pl {
                                    app.send_mode(PerfMode::Custom, Some(pl));
                                }
                            }
                            PerfAction::SelectMode(m) => app.send_mode(m, None),
                            PerfAction::AdjustPl { which, delta } => {
                                let mut cur = app.store.draft_pl.unwrap_or(PowerLimits {
                                    pl1: 65,
                                    pl2: 65,
                                    pl4: 100,
                                });
                                match which {
                                    1 => cur.pl1 = (cur.pl1 as i16 + delta).clamp(15, 90) as u8,
                                    2 => cur.pl2 = (cur.pl2 as i16 + delta).clamp(15, 90) as u8,
                                    _ => cur.pl4 = (cur.pl4 as i16 + delta).clamp(15, 100) as u8,
                                }
                                app.store.draft_pl = Some(cur);
                                app.store.draft_pl_dirty = true;
                                cx.notify();
                            }
                            PerfAction::ApplyCustomPl => {
                                if let Some(pl) = app.store.draft_pl {
                                    app.send_mode(PerfMode::Custom, Some(pl));
                                }
                            }
                            PerfAction::DiscardPl => {
                                app.store.discard_pl_draft();
                                cx.notify();
                            }
                        });
                    },
                )
            }
            NavTab::FanCurve => {
                let ent_act = view_entity.clone();
                let ent_down = view_entity.clone();
                let ent_move = view_entity.clone();
                let ent_up = view_entity.clone();
                render_fan_curve(
                    &self.store,
                    &palette,
                    move |act, cx| {
                        ent_act.update(cx, |app, cx| match act {
                            FanCurveAction::SwitchSide(side) => {
                                app.store.draft_fan.side = side;
                                app.store.draft_fan.selected_slot = None;
                                cx.notify();
                            }
                            FanCurveAction::SelectRef(preset) => {
                                app.store.draft_fan.ref_mode = preset;
                                cx.notify();
                            }
                            FanCurveAction::LoadRefIntoDraft => {
                                let table = default_fan_table(app.store.draft_fan.ref_mode);
                                app.store.draft_fan.apply_table(&table);
                                app.store.push_toast(
                                    ToastLevel::Info,
                                    format!("已载入 {:?} 官方参考表到草稿", app.store.draft_fan.ref_mode),
                                );
                                cx.notify();
                            }
                            FanCurveAction::ToggleEnable(en) => {
                                app.store.draft_fan.enable = en;
                                app.store.draft_fan.dirty = true;
                                cx.notify();
                            }
                            FanCurveAction::SelectSlot(idx) => {
                                app.store.draft_fan.selected_slot = Some(idx);
                                cx.notify();
                            }
                            FanCurveAction::AdjustSlotDuty { idx, delta } => {
                                let curve = app.store.draft_fan.active_curve_mut();
                                let cur_t = f32::from(curve[idx].up_t);
                                let cur_d = (curve[idx].duty as i16 + delta).clamp(0, 100) as f32;
                                apply_drag_point(curve, idx, cur_t, cur_d);
                                app.store.draft_fan.dirty = true;
                                cx.notify();
                            }
                            FanCurveAction::ApplyCurve => {
                                if !app.store.is_busy("set_fan_curve") {
                                    app.store.busy_actions.insert("set_fan_curve");
                                    app.worker.send(WorkerCmd::SetFanCurve {
                                        cpu: app.store.draft_fan.cpu,
                                        gpu: app.store.draft_fan.gpu,
                                        enable: app.store.draft_fan.enable,
                                    });
                                }
                            }
                            FanCurveAction::DiscardDraft => {
                                app.store.discard_fan_draft();
                                cx.notify();
                            }
                            FanCurveAction::ResetDefault => {
                                if !app.store.is_busy("reset_fan_curve") {
                                    app.store.busy_actions.insert("reset_fan_curve");
                                    app.worker.send(WorkerCmd::ResetFanCurve(
                                        app.store.draft_fan.ref_mode,
                                    ));
                                }
                            }
                        });
                    },
                    move |pos: Point<Pixels>, bounds: Bounds<Pixels>, _w, cx| {
                        ent_down.update(cx, |app, cx| {
                            if !app.store.can_write() {
                                return;
                            }
                            let c = CurveCoords::from_bounds(
                                bounds.origin.x.into(),
                                bounds.origin.y.into(),
                                bounds.size.width.into(),
                                bounds.size.height.into(),
                            );
                            let curve = app.store.draft_fan.active_curve();
                            let hit = hit_test_point(curve, c, pos.x.into(), pos.y.into(), 14.0);
                            app.dragging_fan_idx = hit;
                            app.store.draft_fan.selected_slot = hit;
                            cx.notify();
                        });
                    },
                    move |pos: Point<Pixels>, bounds: Bounds<Pixels>, _w, cx| {
                        ent_move.update(cx, |app, cx| {
                            let Some(idx) = app.dragging_fan_idx else {
                                return;
                            };
                            if !app.store.can_write() {
                                app.dragging_fan_idx = None;
                                return;
                            }
                            let c = CurveCoords::from_bounds(
                                bounds.origin.x.into(),
                                bounds.origin.y.into(),
                                bounds.size.width.into(),
                                bounds.size.height.into(),
                            );
                            let temp = c.x_to_temp(pos.x.into());
                            let duty = c.y_to_duty(pos.y.into());
                            apply_drag_point(app.store.draft_fan.active_curve_mut(), idx, temp, duty);
                            app.store.draft_fan.dirty = true;
                            cx.notify();
                        });
                    },
                    move |_w, cx| {
                        ent_up.update(cx, |app, _| {
                            app.dragging_fan_idx = None;
                        });
                    },
                )
            }
            NavTab::BatteryKeyboard => {
                let ent_bat = view_entity.clone();
                render_battery_keyboard(&self.store, &palette, move |mode, cx| {
                    ent_bat.update(cx, |app, _| {
                        if !app.store.is_busy("battery_mode") {
                            app.store.busy_actions.insert("battery_mode");
                            app.worker.send(WorkerCmd::SetBatteryMode(mode));
                        }
                    });
                })
            }
            NavTab::Diagnostics => {
                let ent_diag = view_entity.clone();
                render_diagnostics(&self.store, &palette, move |act, cx| {
                    ent_diag.update(cx, |app, cx| match act {
                        DiagnosticsAction::OpenWriteLock => {
                            app.store.write_lock_dialog_open = true;
                            app.store.write_lock_error = None;
                            cx.notify();
                        }
                        DiagnosticsAction::RelockNow => {
                            app.store.busy_actions.insert("write_lock");
                            app.worker.send(WorkerCmd::SetWriteLock {
                                read_only: true,
                                confirm: None,
                            });
                        }
                        DiagnosticsAction::RefreshAudit => {
                            app.worker.send(WorkerCmd::AuditReload(200));
                        }
                        DiagnosticsAction::SetFilter(f) => {
                            app.store.audit_filter = f;
                            cx.notify();
                        }
                        DiagnosticsAction::ToggleMinimizeToTray(val) => {
                            app.store.minimize_to_tray = val;
                            app.save_prefs();
                            cx.notify();
                        }
                    });
                })
            }
        };

        // 5. 写入锁模态弹窗 + Toast 栈
        let ent_wl = view_entity.clone();
        let dialog = render_write_lock_dialog(
            &self.store,
            &self.unlock_input,
            &palette,
            move |ev, _w, cx| {
                ent_wl.update(cx, |app, cx| match ev {
                    WriteLockDialogEvent::Close => {
                        app.store.write_lock_dialog_open = false;
                        app.store.write_lock_error = None;
                        cx.notify();
                    }
                    WriteLockDialogEvent::ConfirmUnlock => {
                        let text = app.unlock_input.read(cx).value().to_string();
                        app.store.busy_actions.insert("write_lock");
                        app.worker.send(WorkerCmd::SetWriteLock {
                            read_only: false,
                            confirm: Some(text.trim().to_string()),
                        });
                    }
                    WriteLockDialogEvent::LockNow => {
                        app.store.busy_actions.insert("write_lock");
                        app.worker.send(WorkerCmd::SetWriteLock {
                            read_only: true,
                            confirm: None,
                        });
                        app.store.write_lock_dialog_open = false;
                    }
                });
            },
        );

        let ent_toast = view_entity.clone();
        let toasts = render_toasts(&self.store.toasts, &palette, move |id, cx| {
            ent_toast.update(cx, |app, cx| {
                app.store.dismiss_toast(id);
                cx.notify();
            });
        });

        // 避免 unused warning
        let _ = (PresetMode::Gaming, FanSide::Cpu);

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

/// 隐藏或恢复本进程的主窗口（匹配标题与 PID，防误命中）。
#[cfg(windows)]
fn set_main_window_visible(show: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowThreadProcessId, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow,
        ShowWindow,
    };
    use windows::core::PCWSTR;

    let title: Vec<u16> = format!("{WINDOW_TITLE}\0").encode_utf16().collect();
    // SAFETY: `title` 为合法空终止 UTF-16 字符串，通过 PID 校验确保仅操作本进程主窗口。
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
            if !hwnd.is_invalid() {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == std::process::id() {
                    if show {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                        let _ = ShowWindow(hwnd, SW_SHOW);
                        let _ = SetForegroundWindow(hwnd);
                    } else {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
            }
        }
    }
}

#[cfg(not(windows))]
fn set_main_window_visible(_show: bool) {}
