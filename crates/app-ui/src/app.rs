//! 应用级宿主 `AppHost`（持有长生命周期硬件线程与托盘）+ 现代精致大窗口视图 `MechrevoApp`。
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
use crate::color_profile;
use crate::components::banner::{BannerAction, render_banner};
use crate::components::fan_curve_canvas::{CurveCoords, apply_drag_point, hit_test_point};
use crate::components::osd::{OsdState, render_osd};
use crate::components::toast::render_toasts;
use crate::components::write_lock_dialog::{WriteLockDialogEvent, render_write_lock_dialog};
use crate::conflict_killer;
use crate::dgpu;
use crate::display;
use crate::power_ctl::{self, CpuBoostMode, WinPowerMode};
use crate::profiles::{self, UserProfile};
use crate::state::{
    AppStore, NavTab, PerfSubTab, ToastLevel, battery_mode_label, effective_pl_for_draft,
    extract_local_hms, format_hotkey_event, should_auto_restore_battery_mode,
};
use crate::system_quick::{self, RadioTarget};
use crate::theme::{MONO_FONT_FAMILY, Palette, PowerSceneRule, UiPrefs, apply_to_gpui};
use crate::tray::{TrayAction, TrayController};
use crate::views::battery_power::{BatteryPowerAction, render_battery_power};
use crate::views::display_gpu::{DisplayGpuAction, render_display_gpu};
use crate::views::fan_curve::{FanCurveAction, preset_fan_table};
use crate::views::keyboard_quick::{KeyboardQuickAction, render_keyboard_quick};
use crate::views::overview::{OverviewAction, render_overview};
use crate::views::performance::{PerfAction, render_performance};
use crate::views::settings::{SettingsAction, render_settings};
use crate::worker::{
    CommandOutcome, POLL_FOREGROUND, POLL_HIDDEN, WorkerCmd, WorkerEvent, WorkerHandle,
};

pub const WINDOW_TITLE: &str = "翼龙控制台 · GM5HG0A";

/// 应用级宿主实体：无窗口时仍常驻后台托盘，负责硬件轮询、托盘事件、自动刷新率与窗口生命周期。
pub struct AppHost {
    pub store: AppStore,
    pub worker: WorkerHandle,
    pub tray: Option<TrayController>,
    pub active_window: Option<WindowHandle<Root>>,
    last_ac_online: Option<bool>,
    power_ctl_synced_for_ac: Option<bool>,
    skip_mode_sync_hz: bool,
    skip_mode_sync_wp: bool,
    battery_restore_attempted: bool,
    wake_rx: Option<std::sync::mpsc::Receiver<()>>,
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
        wake_rx: Option<std::sync::mpsc::Receiver<()>>,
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
        store.skin = prefs.skin;
        store.theme_mode = prefs.theme;
        store.ambient_glow = prefs.ambient_glow;
        store.auto_refresh_on_power = prefs.auto_refresh_on_power;
        store.ac_refresh_hz = prefs.ac_refresh_hz;
        store.dc_refresh_hz = prefs.dc_refresh_hz;
        store.sync_refresh_with_mode = prefs.sync_refresh_with_mode;
        store.sync_win_power_with_mode = prefs.sync_win_power_with_mode;
        store.power_auto_enabled = prefs.effective_power_auto_enabled();
        store.ac_rule = prefs.ac_rule.clone();
        store.dc_rule = prefs.dc_rule.clone();
        store.geek_mode = prefs.geek_mode;
        store.osd_enabled = prefs.osd_enabled;
        store.quick_unlock_mode = prefs.quick_unlock_mode;
        store.saved_battery_mode = prefs.saved_battery_mode;
        store.auto_restore_battery_mode = prefs.auto_restore_battery_mode;
        store.display_refresh = display::query_display_refresh(is_mock);
        store.color_profile = color_profile::query_color_profile(is_mock);
        store.profiles = profiles::load_profiles();
        store.hardware_info = telemetry.hardware_info();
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
                "翼龙控制台 | 正在初始化...",
            );
        }

        // 主线程轻量异步泵：每 100ms 非阻塞消费后台事件 + 托盘事件 + Toast/OSD 过期清理。
        let pump_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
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

        // 启动后异步拉取一次 Windows 电源策略与系统快捷开关状态，不阻塞 UI。
        let init_mock = is_mock;
        cx.spawn(async move |this, cx| {
            let task = cx.background_executor().spawn(async move {
                (
                    power_ctl::query_power_control(init_mock, None),
                    system_quick::query_system_quick(init_mock),
                )
            });
            let (pc, sq) = task.await;
            let _ = this.update(cx, |host, cx| {
                host.store.power_ctl = pc;
                host.store.system_quick = sq;
                cx.notify();
            });
        })
        .detach();

        Self {
            store,
            worker,
            tray,
            active_window: None,
            last_ac_online: None,
            power_ctl_synced_for_ac: None,
            skip_mode_sync_hz: false,
            skip_mode_sync_wp: false,
            battery_restore_attempted: false,
            wake_rx,
            _pump_task: pump_task,
        }
    }

    pub fn save_prefs(&self) {
        UiPrefs {
            skin: self.store.skin,
            theme: self.store.theme_mode,
            ambient_glow: self.store.ambient_glow,
            minimize_to_tray: self.store.minimize_to_tray,
            last_tab: self.store.active_tab,
            auto_refresh_on_power: self.store.power_auto_enabled,
            ac_refresh_hz: self.store.ac_rule.refresh_hz.unwrap_or(self.store.ac_refresh_hz),
            dc_refresh_hz: self.store.dc_rule.refresh_hz.unwrap_or(self.store.dc_refresh_hz),
            sync_refresh_with_mode: self.store.sync_refresh_with_mode,
            sync_win_power_with_mode: self.store.sync_win_power_with_mode,
            power_auto_enabled: Some(self.store.power_auto_enabled),
            ac_rule: self.store.ac_rule.clone(),
            dc_rule: self.store.dc_rule.clone(),
            geek_mode: self.store.geek_mode,
            osd_enabled: self.store.osd_enabled,
            quick_unlock_mode: self.store.quick_unlock_mode,
            saved_battery_mode: self.store.saved_battery_mode,
            auto_restore_battery_mode: self.store.auto_restore_battery_mode,
        }
        .save();
    }

    fn build_tooltip(&self) -> String {
        match &self.store.telemetry {
            Some(t) => {
                let cpu_str = match (t.cpu_temp_verified, t.cpu_temp_c) {
                    (true, Some(c)) => format!("{c:.0}°C"),
                    _ => format!("{}°C", t.cpu_temp),
                };
                format!(
                    "翼龙控制台 | CPU {cpu_str} · GPU {}°C | {}/{} RPM",
                    t.gpu_temp, t.cpu_fan_rpm, t.gpu_fan_rpm
                )
            }
            None => "翼龙控制台 | 正在读取硬件遥测...".to_string(),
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

    /// 激活已有窗口，或在托盘销毁态按需重建主窗口（默认 1240×800，最小 960×640）。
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
        self.store.color_profile = color_profile::query_color_profile(self.store.is_mock);
        if !self.store.is_mock {
            self.store.autostart_enabled = autostart::is_autostart_enabled();
        }
        self.worker
            .send(WorkerCmd::SetPollingInterval(POLL_FOREGROUND));
        self.worker.send(WorkerCmd::RefreshNow {
            include_state: true,
            include_audit: false,
        });

        let bounds = Bounds::centered(None, size(px(1240.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(960.), px(640.))),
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

    pub fn apply_profile(&mut self, id: &str) {
        let Some(prof) = self.store.profiles.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        if !self.store.can_write() {
            self.store
                .push_toast(ToastLevel::Warning, "当前为只读状态，请先解锁后再应用方案");
            return;
        }
        self.send_mode(prof.mode, prof.power_limits);
        if prof.apply_fan_curve
            && let Some(tbl) = prof.fan_table
            && !self.store.is_busy("set_fan_curve")
        {
            self.store.busy_actions.insert("set_fan_curve");
            self.worker.send(WorkerCmd::SetFanCurve {
                cpu: tbl.cpu,
                gpu: tbl.gpu,
                enable: true,
            });
        }
        if prof.fan_boost != self.store.state.as_ref().is_some_and(|s| s.fan_boost) {
            self.send_fan_boost(prof.fan_boost);
        }
        if let Some(hz) = prof.refresh_hz
            && hz != self.store.display_refresh.current_hz
        {
            self.apply_refresh_rate(hz, Some(&prof.name));
        }
        self.store
            .push_toast(ToastLevel::Info, format!("正在应用场景方案「{}」", prof.name));
    }

    pub fn save_current_as_profile(&mut self) {
        let next_num = self.store.profiles.len() + 1;
        let mode = self
            .store
            .state
            .as_ref()
            .and_then(|s| s.mode)
            .unwrap_or(PerfMode::Custom);
        let pl = self
            .store
            .draft_pl
            .or_else(|| self.store.state.as_ref().map(effective_pl_for_draft));
        let fan_boost = self.store.state.as_ref().is_some_and(|s| s.fan_boost);
        let hz = (self.store.display_refresh.current_hz >= 30)
            .then_some(self.store.display_refresh.current_hz);
        let table = self
            .store
            .draft_fan
            .initialized
            .then_some(hw_core::registers::DualFanTable {
                cpu: self.store.draft_fan.cpu,
                gpu: self.store.draft_fan.gpu,
            });
        let id = format!(
            "custom-{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            next_num
        );
        let new_prof = UserProfile {
            id,
            name: format!("自定义方案 #{next_num}"),
            description: "从当前模式、功耗墙、风扇曲线与刷新率快照保存".to_string(),
            mode,
            power_limits: if mode == PerfMode::Custom { pl } else { None },
            fan_boost,
            refresh_hz: hz,
            apply_fan_curve: self.store.draft_fan.enable && table.is_some(),
            fan_table: table,
        };
        let name = new_prof.name.clone();
        self.store.profiles.push(new_prof);
        profiles::save_profiles(&self.store.profiles);
        self.store
            .push_toast(ToastLevel::Success, format!("已保存新方案「{name}」"));
    }

    pub fn delete_profile(&mut self, id: &str) {
        let before = self.store.profiles.len();
        self.store.profiles.retain(|p| p.id != id || p.is_builtin());
        if self.store.profiles.len() != before {
            profiles::save_profiles(&self.store.profiles);
            self.store.push_toast(ToastLevel::Info, "已删除自定义方案");
        }
    }

    pub fn trigger_dgpu_cycle(&mut self, cx: &mut Context<Self>) {
        if self.store.dgpu_cycling {
            return;
        }
        self.store.dgpu_cycling = true;
        let is_mock = self.store.is_mock;
        let task = cx
            .background_executor()
            .spawn(async move { dgpu::trigger_dgpu_cycle(is_mock) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |host, cx| {
                host.store.dgpu_cycling = false;
                match res {
                    Ok(msg) => host.store.push_toast(ToastLevel::Success, msg),
                    Err(err) => host.store.push_toast(ToastLevel::Error, err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn terminate_conflicts(&mut self, cx: &mut Context<Self>) {
        if self.store.killing_conflicts {
            return;
        }
        let conflicts = self
            .store
            .health
            .as_ref()
            .map(|h| h.conflicts.clone())
            .unwrap_or_default();
        if conflicts.is_empty() {
            return;
        }
        self.store.killing_conflicts = true;
        let is_mock = self.store.is_mock;
        let task = cx
            .background_executor()
            .spawn(async move { conflict_killer::terminate_oem_conflicts(is_mock, &conflicts) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |host, cx| {
                host.store.killing_conflicts = false;
                match res {
                    Ok(msg) => {
                        host.store.push_toast(ToastLevel::Success, msg);
                        host.worker.send(WorkerCmd::RefreshNow {
                            include_state: true,
                            include_audit: false,
                        });
                    }
                    Err(err) => {
                        host.store.push_toast(ToastLevel::Error, err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_power_ctl(&mut self, cx: &mut Context<Self>) {
        let is_mock = self.store.is_mock;
        let ac = self
            .store
            .telemetry
            .as_ref()
            .and_then(|t| t.battery.ac_online);
        let task = cx
            .background_executor()
            .spawn(async move { power_ctl::query_power_control(is_mock, ac) });
        cx.spawn(async move |this, cx| {
            let pc = task.await;
            let _ = this.update(cx, |host, cx| {
                host.store.power_ctl = pc;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_system_quick(&mut self, cx: &mut Context<Self>) {
        let is_mock = self.store.is_mock;
        let task = cx
            .background_executor()
            .spawn(async move { system_quick::query_system_quick(is_mock) });
        cx.spawn(async move |this, cx| {
            let sq = task.await;
            let _ = this.update(cx, |host, cx| {
                host.store.system_quick = sq;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn apply_cpu_boost(&mut self, mode: CpuBoostMode, cx: &mut Context<Self>) {
        let is_mock = self.store.is_mock;
        let task = cx
            .background_executor()
            .spawn(async move { power_ctl::set_cpu_boost(mode, is_mock) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |host, cx| {
                match res {
                    Ok(m) => {
                        host.store.power_ctl.cpu_boost = Some(m);
                        host.store.push_toast(
                            ToastLevel::Success,
                            format!("CPU 睿频策略已切换为「{}」", m.label()),
                        );
                    }
                    Err(err) => host.store.push_toast(ToastLevel::Error, err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn apply_win_power_mode(
        &mut self,
        mode: WinPowerMode,
        reason: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let is_mock = self.store.is_mock;
        let task = cx
            .background_executor()
            .spawn(async move { power_ctl::set_win_power_mode(mode, is_mock) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |host, cx| {
                match res {
                    Ok(m) => {
                        host.store.power_ctl.win_power_mode = Some(m);
                        let msg = match reason {
                            Some(r) => format!("{r}：Windows 电源模式已切至「{}」", m.label()),
                            None => format!("Windows 电源模式已切至「{}」", m.label()),
                        };
                        host.store.push_toast(ToastLevel::Success, msg);
                    }
                    Err(err) => host.store.push_toast(ToastLevel::Error, err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn apply_brightness(&mut self, pct: u8, cx: &mut Context<Self>) {
        let clamped = pct.min(100);
        self.store.system_quick.brightness_pct = Some(clamped);
        let is_mock = self.store.is_mock;
        let task = cx
            .background_executor()
            .spawn(async move { system_quick::set_brightness(clamped, is_mock) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |host, cx| {
                match res {
                    Ok(val) => host.store.system_quick.brightness_pct = Some(val),
                    Err(err) => host.store.push_toast(ToastLevel::Error, err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn apply_radio(&mut self, target: RadioTarget, on: bool, cx: &mut Context<Self>) {
        let is_mock = self.store.is_mock;
        let label = match target {
            RadioTarget::WiFi => "Wi-Fi",
            RadioTarget::Bluetooth => "蓝牙",
        };
        let task = cx
            .background_executor()
            .spawn(async move { system_quick::set_radio(target, on, is_mock) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |host, cx| {
                match res {
                    Ok(state) => {
                        match target {
                            RadioTarget::WiFi => host.store.system_quick.wifi_on = Some(state),
                            RadioTarget::Bluetooth => {
                                host.store.system_quick.bluetooth_on = Some(state)
                            }
                        }
                        host.store.push_toast(
                            ToastLevel::Success,
                            format!("{label} 已{}", if state { "开启" } else { "关闭" }),
                        );
                    }
                    Err(err) => host.store.push_toast(ToastLevel::Error, err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn apply_mic_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        let is_mock = self.store.is_mock;
        let task = cx
            .background_executor()
            .spawn(async move { system_quick::set_mic_muted(muted, is_mock) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |host, cx| {
                match res {
                    Ok(m) => {
                        host.store.system_quick.mic_muted = Some(m);
                        host.store.push_toast(
                            ToastLevel::Success,
                            if m { "麦克风已静音" } else { "麦克风已恢复收音" },
                        );
                    }
                    Err(err) => host.store.push_toast(ToastLevel::Error, err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 执行插电 / 拔电自动化场景规则：系统项直接下发，EC 硬件项仅在已解锁且无冲突时联动。
    pub fn apply_power_scene_rule(
        &mut self,
        rule: PowerSceneRule,
        label: &'static str,
        cx: &mut Context<Self>,
    ) {
        if let Some(hz) = rule.refresh_hz {
            self.apply_refresh_rate(hz, Some(label));
        }
        if let Some(boost) = rule.cpu_boost {
            self.apply_cpu_boost(boost, cx);
        }
        if let Some(wp) = rule.win_power_mode {
            self.apply_win_power_mode(wp, Some(label), cx);
        }

        let want_hw = rule.perf_mode.is_some() || rule.keyboard_on.is_some();
        if want_hw {
            if self.store.can_write() {
                if let Some(mode) = rule.perf_mode {
                    // 规则已显式指定刷新率 / Windows 电源模式时，避免 ModeChanged 回调按默认映射覆盖。
                    self.skip_mode_sync_hz = rule.refresh_hz.is_some();
                    self.skip_mode_sync_wp = rule.win_power_mode.is_some();
                    self.send_mode(mode, None);
                }
                if let Some(kb_on) = rule.keyboard_on
                    && !self.store.is_busy("keyboard_basic")
                {
                    let cur_bri = self
                        .store
                        .state
                        .as_ref()
                        .map(|s| s.keyboard.brightness)
                        .unwrap_or(2)
                        .min(4);
                    let target_bri = if kb_on && cur_bri == 0 { 2 } else { cur_bri };
                    self.store.busy_actions.insert("keyboard_basic");
                    self.worker.send(WorkerCmd::SetKeyboardBasic {
                        enabled: kb_on,
                        brightness: target_bri,
                    });
                }
            } else {
                self.store.push_toast(
                    ToastLevel::Info,
                    format!("{label}：已切换系统项，硬件模式需解锁控制后联动"),
                );
            }
        }
    }

    fn pump_events(&mut self, cx: &mut Context<Self>) {
        let mut dirty = false;

        while let Some(ev) = self.worker.try_recv() {
            dirty = true;
            match ev {
                WorkerEvent::HealthUpdated(h) => {
                    self.store.health = Some(h);
                }
                WorkerEvent::HardwareInfoLoaded(info) => {
                    self.store.hardware_info = info;
                }
                WorkerEvent::TelemetryUpdated(snap) => {
                    // 检测 AC/DC 电源边沿变化，若开启全套自动化则执行对应规则。
                    let curr_ac = snap.battery.ac_online;
                    let first_ac_sync =
                        curr_ac.is_some() && self.power_ctl_synced_for_ac.is_none();
                    if let (Some(prev), Some(curr)) = (self.last_ac_online, curr_ac)
                        && prev != curr
                        && self.store.power_auto_enabled
                    {
                        let (rule, label) = if curr {
                            (self.store.ac_rule.clone(), "已接通电源")
                        } else {
                            (self.store.dc_rule.clone(), "已切换电池供电")
                        };
                        self.apply_power_scene_rule(rule, label, cx);
                    }
                    if curr_ac.is_some() {
                        self.last_ac_online = curr_ac;
                    }
                    self.store.apply_telemetry(snap);
                    if first_ac_sync {
                        self.power_ctl_synced_for_ac = curr_ac;
                        self.refresh_power_ctl(cx);
                    }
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
                            if let Some(h) = self.store.health.as_mut() {
                                h.read_only = read_only;
                            }
                            if let Some(st) = self.store.state.as_mut() {
                                st.read_only = read_only;
                            }
                            if read_only {
                                self.store.push_toast(ToastLevel::Info, "已重新锁定只读保护");
                            } else {
                                self.store
                                    .push_toast(ToastLevel::Success, "硬件控制已解锁，可开始调节");
                                self.store.write_lock_dialog_open = false;
                                self.store.write_lock_error = None;
                                self.store.manual_unlock_shown = false;
                            }
                        }
                        Ok(CommandOutcome::ModeChanged(res)) => {
                            if let Some(st) = self.store.state.as_mut() {
                                st.mode = res.mode;
                                st.mode_register_0x0751 = res.register_0x0751;
                                st.custom_mode_flag_0x0726 = res.custom_flag_0x0726;
                                st.fan_boost = res.fan_boost;
                                if res.power_limits_written {
                                    st.power_limits = res.power_limits;
                                }
                            }
                            if res.power_limits_written {
                                self.store.draft_pl = Some(res.power_limits);
                                self.store.draft_pl_dirty = false;
                            }
                            self.store.push_toast(
                                ToastLevel::Success,
                                format!("性能模式已切换为 {:?}", res.requested_mode),
                            );
                            let skip_hz = std::mem::take(&mut self.skip_mode_sync_hz);
                            let skip_wp = std::mem::take(&mut self.skip_mode_sync_wp);
                            if self.store.sync_refresh_with_mode && !skip_hz {
                                let target_hz = match res.requested_mode {
                                    PerfMode::Office => self
                                        .store
                                        .dc_rule
                                        .refresh_hz
                                        .unwrap_or(self.store.dc_refresh_hz),
                                    PerfMode::Gaming | PerfMode::Turbo => self
                                        .store
                                        .ac_rule
                                        .refresh_hz
                                        .unwrap_or(self.store.ac_refresh_hz),
                                    PerfMode::Custom => self.store.display_refresh.current_hz,
                                };
                                if target_hz != self.store.display_refresh.current_hz {
                                    self.apply_refresh_rate(target_hz, Some("模式联动"));
                                }
                            }
                            if self.store.sync_win_power_with_mode && !skip_wp {
                                let target_wp = match res.requested_mode {
                                    PerfMode::Office => Some(WinPowerMode::BestPowerEfficiency),
                                    PerfMode::Gaming => Some(WinPowerMode::Balanced),
                                    PerfMode::Turbo => Some(WinPowerMode::BestPerformance),
                                    PerfMode::Custom => None,
                                };
                                if let Some(wp) = target_wp {
                                    self.apply_win_power_mode(wp, Some("模式联动"), cx);
                                }
                            }
                        }
                        Ok(CommandOutcome::FanBoostChanged(res)) => {
                            if let Some(st) = self.store.state.as_mut() {
                                st.fan_boost = res.enabled;
                                st.mode_register_0x0751 = res.register_0x0751;
                                st.mode = res.mode;
                            }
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
                                format!("已写入 {} 字节风扇曲线", res.written_registers),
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
                            if let Some(st) = self.store.state.as_mut() {
                                st.battery_mode = Some(res.mode);
                                st.battery_register_0x07a6 = res.register_0x07a6;
                            }
                            self.store.saved_battery_mode = Some(res.mode);
                            self.save_prefs();
                            self.store.push_toast(
                                ToastLevel::Success,
                                format!("电池保护策略已切换并记住：{}", battery_mode_label(res.mode)),
                            );
                        }
                        Ok(CommandOutcome::BatteryModeRestored(res)) => {
                            if let Some(st) = self.store.state.as_mut() {
                                st.battery_mode = Some(res.mode);
                                st.battery_register_0x07a6 = res.register_0x07a6;
                            }
                            self.store.push_toast(
                                ToastLevel::Info,
                                format!(
                                    "已自动恢复充电保护策略：{}",
                                    battery_mode_label(res.mode)
                                ),
                            );
                        }
                        Ok(CommandOutcome::KeyboardChanged(res)) => {
                            // 用 EC 回读实测字节即时同步 UI，无需等待全量 134 字节状态重读。
                            if let Some(st) = self.store.state.as_mut() {
                                let raw = res.register_0x078c;
                                let power_disabled = (raw & 0x02) != 0;
                                let brightness = (raw & 0xE0) >> 5;
                                st.keyboard.raw_0x078c = raw;
                                st.keyboard.raw_hex = format!("0x{raw:02X}");
                                st.keyboard.power_disabled = power_disabled;
                                st.keyboard.enabled = !power_disabled;
                                st.keyboard.brightness = brightness;
                                st.keyboard.brightness_in_range_0_4 = brightness <= 4;
                                st.keyboard.setter_valid_flag_bit4 = (raw & 0x10) != 0;
                            }
                            let msg = if res.enabled {
                                format!(
                                    "键盘背光已开启 · {} / 4 档（0x{:02X}）",
                                    res.brightness, res.register_0x078c
                                )
                            } else {
                                format!(
                                    "键盘背光已关闭（0x{:02X}）",
                                    res.register_0x078c
                                )
                            };
                            self.store.push_toast(ToastLevel::Success, msg);
                        }
                        Err(err) => {
                            if action == "set_mode" {
                                self.skip_mode_sync_hz = false;
                                self.skip_mode_sync_wp = false;
                            }
                            if action == "write_lock" {
                                self.store.write_lock_error = Some(err.message.clone());
                            }
                            let level = if action == "battery_restore" {
                                ToastLevel::Warning
                            } else {
                                ToastLevel::Error
                            };
                            let prefix = if action == "battery_restore" {
                                "自动恢复充电保护失败："
                            } else {
                                ""
                            };
                            self.store.push_toast(
                                level,
                                format!("{prefix}[{}] {}", err.code.as_str(), err.message),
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
                    if self.store.osd_enabled {
                        self.store.osd = Some(OsdState::from_hotkey(ev));
                    } else {
                        self.store.push_toast(
                            ToastLevel::Info,
                            format!("热键事件: {}", format_hotkey_event(ev)),
                        );
                    }
                }
            }
        }

        if !self.battery_restore_attempted
            && let (Some(health), Some(state)) = (&self.store.health, &self.store.state)
        {
            self.battery_restore_attempted = true;
            if let Some(target) = should_auto_restore_battery_mode(
                self.store.auto_restore_battery_mode,
                self.store.saved_battery_mode,
                health,
                state,
            ) {
                self.worker
                    .send(WorkerCmd::RestoreBatteryModeIfNeeded { target });
            }
        }

        let mut wake_requested = false;
        if let Some(rx) = &self.wake_rx {
            while rx.try_recv().is_ok() {
                wake_requested = true;
            }
        }
        if wake_requested {
            self.show_or_open_window(cx);
            dirty = true;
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
    brightness_slider: Entity<SliderState>,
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
        let init_bright = host
            .read(cx)
            .store
            .system_quick
            .brightness_pct
            .unwrap_or(70);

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
        let brightness_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .default_value(f32::from(init_bright))
        });

        let mut subs = Vec::new();
        subs.push(cx.observe(&host, |_, _, cx| cx.notify()));

        // 内屏亮度滑块：拖动中仅实时更新数值，松手时写入 WMI 避免频繁起进程。
        let h_bri = host.clone();
        subs.push(cx.subscribe(
            &brightness_slider,
            move |_this, _slider, ev: &SliderEvent, cx| match ev {
                SliderEvent::Change(val) => {
                    let v = val.end().round().clamp(0.0, 100.0) as u8;
                    h_bri.update(cx, |host, cx| {
                        host.store.system_quick.brightness_pct = Some(v);
                        cx.notify();
                    });
                }
                SliderEvent::Release(val) => {
                    let v = val.end().round().clamp(0.0, 100.0) as u8;
                    h_bri.update(cx, |host, cx| {
                        host.apply_brightness(v, cx);
                        cx.notify();
                    });
                }
            },
        ));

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
            brightness_slider,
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
        // 同步 PL / 亮度滑块位置（先拷贝值避免与下方 `cx` 可变借用冲突）。
        {
            let (tab, subtab, draft_pl, bri_opt) = {
                let st = &self.host.read(cx).store;
                (
                    st.active_tab,
                    st.perf_subtab,
                    st.draft_pl,
                    st.system_quick.brightness_pct,
                )
            };
            if tab == NavTab::Performance
                && subtab == PerfSubTab::ModesAndPower
                && let Some(pl) = draft_pl
            {
                let cur1 = self.pl1_slider.read(cx).value().end().round() as u8;
                let cur2 = self.pl2_slider.read(cx).value().end().round() as u8;
                let cur4 = self.pl4_slider.read(cx).value().end().round() as u8;
                if (cur1, cur2, cur4) != (pl.pl1, pl.pl2, pl.pl4) {
                    self.sync_pl_sliders(pl, window, cx);
                }
            }
            if tab == NavTab::DisplayGpu
                && let Some(bri) = bri_opt
            {
                let cur_b = self.brightness_slider.read(cx).value().end().round() as u8;
                if cur_b != bri {
                    self.brightness_slider.update(cx, |s, cx| {
                        s.set_value(SliderValue::Single(f32::from(bri)), window, cx);
                    });
                }
            }
        }
        let store_ref = &self.host.read(cx).store;
        let palette = Palette::for_skin_glow(
            store_ref.skin,
            store_ref.theme_mode,
            store_ref.ambient_glow,
        );
        let active_tab = store_ref.active_tab;
        let is_offline = store_ref.offline_error.is_some();

        // 1. 左侧固定 232px 侧栏（设备铭牌 + 6 导航 + 底部主题与状态胶囊）
        let mut sidebar = div()
            .w(px(232.))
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
                .p(px(10.))
                .mb(px(12.))
                .rounded(px(12.))
                .bg(palette.card)
                .border_1()
                .border_color(palette.border)
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(34.))
                        .rounded(px(9.))
                        .bg(palette.accent_soft)
                        .border_1()
                        .border_color(palette.accent_border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(Icon::new(IconName::Gauge).size(px(18.)).text_color(palette.accent)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(palette.fg)
                                        .child("翼龙 15 Pro"),
                                )
                                .child(div().size(px(7.)).rounded(px(999.)).bg(if is_offline {
                                    palette.danger
                                } else {
                                    palette.success
                                })),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_family(MONO_FONT_FAMILY)
                                .text_color(palette.fg_subtle)
                                .child(if store_ref.is_mock {
                                    "GM5HG0A · Mock"
                                } else {
                                    "GM5HG0A"
                                }),
                        ),
                ),
        );

        for tab in NavTab::ALL {
            let selected = active_tab == tab;
            let icon = match tab {
                NavTab::Overview => IconName::LayoutDashboard,
                NavTab::Performance => IconName::SlidersHorizontal,
                NavTab::DisplayGpu => IconName::Monitor,
                NavTab::KeyboardQuick => IconName::Keyboard,
                NavTab::BatteryPower => IconName::BatteryCharging,
                NavTab::Settings => IconName::Settings2,
            };
            let h = host_entity.clone();
            nav_group = nav_group.child(
                div()
                    .id(("nav-tab", tab as usize))
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .py(px(9.))
                    .rounded(px(10.))
                    .bg(if selected {
                        palette.accent_soft
                    } else {
                        palette.surface
                    })
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        h.update(cx, |host, cx| {
                            host.store.active_tab = tab;
                            host.save_prefs();
                            match tab {
                                NavTab::Performance => {
                                    host.refresh_power_ctl(cx);
                                }
                                NavTab::DisplayGpu => {
                                    host.store.display_refresh =
                                        display::query_display_refresh(host.store.is_mock);
                                    host.store.color_profile =
                                        color_profile::query_color_profile(host.store.is_mock);
                                    host.refresh_system_quick(cx);
                                }
                                NavTab::KeyboardQuick => {
                                    host.refresh_system_quick(cx);
                                }
                                NavTab::Settings => {
                                    if !host.store.is_mock {
                                        host.store.autostart_enabled =
                                            autostart::is_autostart_enabled();
                                    }
                                    host.worker.send(WorkerCmd::AuditReload(200));
                                }
                                _ => {}
                            }
                            cx.notify();
                        });
                    })
                    .children(if selected {
                        Some(
                            div()
                                .absolute()
                                .left(px(0.))
                                .top(px(7.))
                                .bottom(px(7.))
                                .w(px(2.))
                                .rounded(px(999.))
                                .bg(palette.accent),
                        )
                    } else {
                        None
                    })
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
            );
        }

        let is_ro = store_ref.is_read_only();
        let status_label = if store_ref.is_hard_read_only() {
            "安全只读"
        } else if is_ro {
            "待解锁控制"
        } else {
            "控制已解锁"
        };
        let is_dark = store_ref.theme_mode.is_dark();
        let theme_h = host_entity.clone();
        let side_wl_h = host_entity.clone();
        let side_inp = self.unlock_input.clone();

        sidebar = sidebar.child(nav_group).child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .pt(px(12.))
                .border_t_1()
                .border_color(palette.border)
                .child(
                    Button::new("sidebar-wl")
                        .small()
                        .secondary()
                        .icon(if is_ro {
                            IconName::Lock
                        } else {
                            IconName::LockOpen
                        })
                        .label(status_label)
                        .on_click(move |_, window, cx| {
                            side_inp.update(cx, |inp, cx| inp.set_value("", window, cx));
                            side_wl_h.update(cx, |host, cx| {
                                host.store.write_lock_dialog_open = true;
                                host.store.write_lock_error = None;
                                host.store.manual_unlock_shown = false;
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("theme-toggle")
                        .small()
                        .ghost()
                        .icon(if is_dark { IconName::Sun } else { IconName::Moon })
                        .label(if is_dark { "浅色模式" } else { "深色模式" })
                        .on_click(move |_, _, cx| {
                            theme_h.update(cx, |host, cx| {
                                host.store.theme_mode = host.store.theme_mode.toggle();
                                apply_to_gpui(
                                    host.store.skin,
                                    host.store.theme_mode,
                                    host.store.ambient_glow,
                                    cx,
                                );
                                host.save_prefs();
                                cx.notify();
                            });
                        }),
                ),
        );

        // 2. 顶部 56px 标题栏
        let wl_label = if store_ref.is_hard_read_only() {
            "只读模式"
        } else if is_ro {
            "解锁控制"
        } else {
            "已解锁"
        };
        let fan_boost = store_ref.state.as_ref().is_some_and(|s| s.fan_boost);
        let can_write = store_ref.can_write();
        let boost_busy = store_ref.is_busy("fan_boost");
        let last_clock = store_ref.last_updated_clock.clone();
        let wl_h = host_entity.clone();
        let unlock_input = self.unlock_input.clone();
        let boost_h = host_entity.clone();

        let topbar = div()
            .w_full()
            .h(px(58.))
            .flex_shrink_0()
            .px(px(24.))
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
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(px(16.5))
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
                            .child(div().size(px(6.5)).rounded(px(999.)).bg(if is_offline {
                                palette.danger
                            } else {
                                palette.success
                            }))
                            .child(last_clock),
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
                                    host.store.manual_unlock_shown = false;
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
                        .icon(IconName::Fan)
                        .label(if fan_boost { "强冷中" } else { "强力冷却" })
                        .disabled(!can_write || boost_busy)
                        .on_click(move |_, _, cx| {
                            boost_h.update(cx, |host, cx| {
                                host.send_fan_boost(!fan_boost);
                                cx.notify();
                            });
                        }),
                    ),
            );

        // 3. 顶部异常横幅（仅真正异常时出现）
        let banner_h = host_entity.clone();
        let banner = render_banner(store_ref, &palette, move |act, cx| {
            banner_h.update(cx, |host, cx| match act {
                BannerAction::Retry => {
                    host.worker.send(WorkerCmd::RefreshNow {
                        include_state: true,
                        include_audit: false,
                    });
                }
                BannerAction::KillConflicts => {
                    host.terminate_conflicts(cx);
                }
            });
        });

        // 4. 当前活跃视图
        let content = match active_tab {
            NavTab::Overview => {
                let h = host_entity.clone();
                render_overview(store_ref, &palette, move |act, cx| {
                    h.update(cx, |host, cx| match act {
                        OverviewAction::SetMode(m) => host.send_mode(m, None),
                        OverviewAction::ToggleFanBoost => {
                            let next = !host.store.state.as_ref().is_some_and(|s| s.fan_boost);
                            host.send_fan_boost(next);
                        }
                        OverviewAction::SetRefreshRate(hz) => {
                            host.apply_refresh_rate(hz, None);
                            cx.notify();
                        }
                        OverviewAction::ApplyProfile(id) => {
                            host.apply_profile(&id);
                            cx.notify();
                        }
                        OverviewAction::GoToFanCurve => {
                            host.store.active_tab = NavTab::Performance;
                            host.store.perf_subtab = PerfSubTab::ModesAndPower;
                            host.save_prefs();
                            cx.notify();
                        }
                    });
                })
            }
            NavTab::Performance => {
                let h_perf = host_entity.clone();
                let h_fan = host_entity.clone();
                let h_down = host_entity.clone();
                let h_move = host_entity.clone();
                let view_down = cx.entity().clone();
                let view_move = cx.entity().clone();
                let view_up = cx.entity().clone();
                render_performance(
                    store_ref,
                    &self.pl1_slider,
                    &self.pl2_slider,
                    &self.pl4_slider,
                    &palette,
                    move |act, cx| {
                        h_perf.update(cx, |host, cx| match act {
                            PerfAction::SwitchSubTab(sub) => {
                                host.store.perf_subtab = sub;
                                cx.notify();
                            }
                            PerfAction::SelectMode(PerfMode::Custom) => {
                                if let Some(pl) = host.store.draft_pl {
                                    host.send_mode(PerfMode::Custom, Some(pl));
                                }
                            }
                            PerfAction::SelectMode(m) => host.send_mode(m, None),
                            PerfAction::ApplyPlPreset(preset) => {
                                host.store.draft_pl = Some(preset);
                                host.store.draft_pl_dirty = true;
                                cx.notify();
                            }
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
                            PerfAction::SetCpuBoost(mode) => {
                                host.apply_cpu_boost(mode, cx);
                            }
                            PerfAction::SetWinPowerMode(mode) => {
                                host.apply_win_power_mode(mode, None, cx);
                            }
                            PerfAction::ToggleSyncWinPower(val) => {
                                host.store.sync_win_power_with_mode = val;
                                host.save_prefs();
                                cx.notify();
                            }
                            PerfAction::ApplyProfile(id) => {
                                host.apply_profile(&id);
                                cx.notify();
                            }
                            PerfAction::SaveCurrentAsProfile => {
                                host.save_current_as_profile();
                                cx.notify();
                            }
                            PerfAction::DeleteProfile(id) => {
                                host.delete_profile(&id);
                                cx.notify();
                            }
                        });
                    },
                    move |act, cx| {
                        h_fan.update(cx, |host, cx| match act {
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
                                host.store.fan_preset_idx = None;
                                host.store.push_toast(
                                    ToastLevel::Info,
                                    format!(
                                        "已载入 {:?} 官方参考表到草稿",
                                        host.store.draft_fan.ref_mode
                                    ),
                                );
                                cx.notify();
                            }
                            FanCurveAction::ApplyPreset(preset) => {
                                let table = preset_fan_table(preset);
                                host.store.draft_fan.apply_table(&table);
                                host.store.fan_preset_idx = Some(preset.index());
                                host.store.push_toast(
                                    ToastLevel::Info,
                                    format!(
                                        "已载入「{}」预设至草稿，点击「写入双风扇表」生效",
                                        preset.label()
                                    ),
                                );
                                cx.notify();
                            }
                            FanCurveAction::ToggleEnable(en) => {
                                host.store.draft_fan.enable = en;
                                host.store.draft_fan.dirty = true;
                                host.store.fan_preset_idx = None;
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
                                host.store.fan_preset_idx = None;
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
                                host.store.fan_preset_idx = None;
                                cx.notify();
                            }
                            FanCurveAction::ResetDefault => {
                                if !host.store.is_busy("reset_fan_curve") {
                                    host.store.busy_actions.insert("reset_fan_curve");
                                    host.store.fan_preset_idx = None;
                                    host.worker.send(WorkerCmd::ResetFanCurve(
                                        host.store.draft_fan.ref_mode,
                                    ));
                                }
                            }
                        });
                    },
                    move |pos: Point<Pixels>, bounds: Bounds<Pixels>, _w, cx| {
                        let hit = h_down.update(cx, |host, cx| {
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
                        h_move.update(cx, |host, cx| {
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
                            host.store.fan_preset_idx = None;
                            cx.notify();
                        });
                    },
                    move |_w, cx| {
                        view_up.update(cx, |app, _| app.dragging_fan_idx = None);
                    },
                )
            }
            NavTab::DisplayGpu => {
                let h = host_entity.clone();
                render_display_gpu(
                    store_ref,
                    &self.brightness_slider,
                    &palette,
                    move |act, cx| {
                        h.update(cx, |host, cx| match act {
                            DisplayGpuAction::SetRefreshRate(hz) => {
                                host.apply_refresh_rate(hz, None);
                                cx.notify();
                            }
                            DisplayGpuAction::SetBrightness(pct) => {
                                host.apply_brightness(pct, cx);
                                cx.notify();
                            }
                            DisplayGpuAction::ToggleAutoRefreshOnPower(val) => {
                                host.store.auto_refresh_on_power = val;
                                host.store.power_auto_enabled = val;
                                host.save_prefs();
                                cx.notify();
                            }
                            DisplayGpuAction::ToggleSyncRefreshWithMode(val) => {
                                host.store.sync_refresh_with_mode = val;
                                host.save_prefs();
                                cx.notify();
                            }
                            DisplayGpuAction::ApplyOemColorProfile => {
                                match color_profile::apply_oem_color_profile(host.store.is_mock) {
                                    Ok(st) => {
                                        host.store.color_profile = st;
                                        host.store.push_toast(
                                            ToastLevel::Success,
                                            "已应用原厂出厂 ICC 色彩校色",
                                        );
                                    }
                                    Err(err) => {
                                        host.store.push_toast(ToastLevel::Error, err);
                                    }
                                }
                                cx.notify();
                            }
                            DisplayGpuAction::RestoreStandardColorProfile => {
                                match color_profile::restore_standard_color_profile(
                                    host.store.is_mock,
                                ) {
                                    Ok(st) => {
                                        host.store.color_profile = st;
                                        host.store.push_toast(
                                            ToastLevel::Info,
                                            "已恢复 Windows 标准色彩配置",
                                        );
                                    }
                                    Err(err) => {
                                        host.store.push_toast(ToastLevel::Error, err);
                                    }
                                }
                                cx.notify();
                            }
                            DisplayGpuAction::TriggerDgpuCycle => {
                                host.trigger_dgpu_cycle(cx);
                                cx.notify();
                            }
                        });
                    },
                )
            }
            NavTab::KeyboardQuick => {
                let h = host_entity.clone();
                render_keyboard_quick(store_ref, &palette, move |act, cx| {
                    h.update(cx, |host, cx| match act {
                        KeyboardQuickAction::ToggleOsd(val) => {
                            host.store.osd_enabled = val;
                            host.save_prefs();
                            cx.notify();
                        }
                        KeyboardQuickAction::SetKeyboardBasic {
                            enabled,
                            brightness,
                        } => {
                            if !host.store.is_busy("keyboard_basic") {
                                host.store.busy_actions.insert("keyboard_basic");
                                host.worker.send(WorkerCmd::SetKeyboardBasic {
                                    enabled,
                                    brightness,
                                });
                            }
                            cx.notify();
                        }
                        KeyboardQuickAction::SetRadio { target, on } => {
                            host.apply_radio(target, on, cx);
                        }
                        KeyboardQuickAction::SetMicMuted(muted) => {
                            host.apply_mic_muted(muted, cx);
                        }
                        KeyboardQuickAction::OpenTouchpadSettings => {
                            match system_quick::open_touchpad_settings(host.store.is_mock) {
                                Ok(msg) => host.store.push_toast(ToastLevel::Info, msg),
                                Err(err) => host.store.push_toast(ToastLevel::Error, err),
                            }
                            cx.notify();
                        }
                    });
                })
            }
            NavTab::BatteryPower => {
                let h = host_entity.clone();
                render_battery_power(store_ref, &palette, move |act, cx| {
                    h.update(cx, |host, cx| match act {
                        BatteryPowerAction::SetMode(mode) => {
                            if !host.store.is_busy("battery_mode") {
                                host.store.busy_actions.insert("battery_mode");
                                host.worker.send(WorkerCmd::SetBatteryMode(mode));
                            }
                        }
                        BatteryPowerAction::ToggleAutoRestore(val) => {
                            host.store.auto_restore_battery_mode = val;
                            host.save_prefs();
                            cx.notify();
                        }
                        BatteryPowerAction::TogglePowerAuto(val) => {
                            host.store.power_auto_enabled = val;
                            host.store.auto_refresh_on_power = val;
                            host.save_prefs();
                            cx.notify();
                        }
                        BatteryPowerAction::SelectRuleTab(tab) => {
                            host.store.power_rule_tab = tab;
                            cx.notify();
                        }
                        BatteryPowerAction::UpdateRule { is_ac, rule } => {
                            if is_ac {
                                if let Some(hz) = rule.refresh_hz {
                                    host.store.ac_refresh_hz = hz;
                                }
                                host.store.ac_rule = rule;
                            } else {
                                if let Some(hz) = rule.refresh_hz {
                                    host.store.dc_refresh_hz = hz;
                                }
                                host.store.dc_rule = rule;
                            }
                            host.save_prefs();
                            cx.notify();
                        }
                        BatteryPowerAction::ApplyCurrentRuleNow => {
                            let ac = host
                                .store
                                .telemetry
                                .as_ref()
                                .and_then(|t| t.battery.ac_online)
                                .unwrap_or(true);
                            let (rule, label) = if ac {
                                (host.store.ac_rule.clone(), "测试应用 AC 规则")
                            } else {
                                (host.store.dc_rule.clone(), "测试应用 DC 规则")
                            };
                            host.apply_power_scene_rule(rule, label, cx);
                            cx.notify();
                        }
                    });
                })
            }
            NavTab::Settings => {
                let h = host_entity.clone();
                render_settings(store_ref, &palette, move |act, cx| {
                    h.update(cx, |host, cx| match act {
                        SettingsAction::SetThemeMode(mode) => {
                            host.store.theme_mode = mode;
                            apply_to_gpui(
                                host.store.skin,
                                host.store.theme_mode,
                                host.store.ambient_glow,
                                cx,
                            );
                            host.save_prefs();
                            cx.notify();
                        }
                        SettingsAction::SetSkin(skin) => {
                            host.store.skin = skin;
                            apply_to_gpui(
                                host.store.skin,
                                host.store.theme_mode,
                                host.store.ambient_glow,
                                cx,
                            );
                            host.save_prefs();
                            cx.notify();
                        }
                        SettingsAction::SetAmbientGlow(glow) => {
                            host.store.ambient_glow = glow;
                            apply_to_gpui(
                                host.store.skin,
                                host.store.theme_mode,
                                host.store.ambient_glow,
                                cx,
                            );
                            host.save_prefs();
                            cx.notify();
                        }
                        SettingsAction::ToggleAutostart(val) => {
                            match autostart::set_autostart_enabled(val, host.store.is_mock) {
                                Ok(new_val) => {
                                    host.store.autostart_enabled = new_val;
                                    host.store.push_toast(
                                        ToastLevel::Success,
                                        if new_val {
                                            "已开启开机静默自启（硬只读）"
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
                        SettingsAction::ToggleMinimizeToTray(val) => {
                            host.store.minimize_to_tray = val;
                            host.save_prefs();
                            cx.notify();
                        }
                        SettingsAction::ToggleQuickUnlock(val) => {
                            host.store.quick_unlock_mode = val;
                            host.store.manual_unlock_shown = false;
                            host.save_prefs();
                            cx.notify();
                        }
                        SettingsAction::ToggleGeekMode(val) => {
                            host.store.geek_mode = val;
                            host.save_prefs();
                            cx.notify();
                        }
                        SettingsAction::CreateDesktopShortcut(allow_write) => {
                            match autostart::create_desktop_shortcut(allow_write, host.store.is_mock) {
                                Ok(msg) => host.store.push_toast(ToastLevel::Success, msg),
                                Err(err) => host.store.push_toast(ToastLevel::Error, err),
                            }
                            cx.notify();
                        }
                        SettingsAction::ToggleAdvancedDiag => {
                            host.store.advanced_diag_open = !host.store.advanced_diag_open;
                            if host.store.advanced_diag_open {
                                host.worker.send(WorkerCmd::AuditReload(200));
                            }
                            cx.notify();
                        }
                        SettingsAction::OpenWriteLock => {
                            host.store.write_lock_dialog_open = true;
                            host.store.write_lock_error = None;
                            host.store.manual_unlock_shown = false;
                            cx.notify();
                        }
                        SettingsAction::RelockNow => {
                            host.store.busy_actions.insert("write_lock");
                            host.worker.send(WorkerCmd::SetWriteLock {
                                read_only: true,
                                confirm: None,
                            });
                        }
                        SettingsAction::RefreshAudit => {
                            host.worker.send(WorkerCmd::AuditReload(200));
                        }
                        SettingsAction::SetFilter(f) => {
                            host.store.audit_filter = f;
                            cx.notify();
                        }
                    });
                })
            }
        };

        // 5. 写入锁模态弹窗 + OSD + Toast 栈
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
                        host.store.manual_unlock_shown = false;
                        cx.notify();
                    });
                }
                WriteLockDialogEvent::ConfirmUnlockQuick => {
                    wl_h.update(cx, |host, _| {
                        host.store.busy_actions.insert("write_lock");
                        host.worker.send(WorkerCmd::SetWriteLock {
                            read_only: false,
                            confirm: Some(UNLOCK_CONFIRMATION.to_string()),
                        });
                    });
                }
                WriteLockDialogEvent::ConfirmUnlockWithInput => {
                    let text = inp_for_confirm.read(cx).value().to_string();
                    wl_h.update(cx, |host, _| {
                        host.store.busy_actions.insert("write_lock");
                        host.worker.send(WorkerCmd::SetWriteLock {
                            read_only: false,
                            confirm: Some(text.trim().to_string()),
                        });
                    });
                }
                WriteLockDialogEvent::ToggleManualInput => {
                    wl_h.update(cx, |host, cx| {
                        host.store.manual_unlock_shown = !host.store.manual_unlock_shown;
                        host.store.write_lock_error = None;
                        cx.notify();
                    });
                }
                WriteLockDialogEvent::CopiedCommand => {
                    wl_h.update(cx, |host, cx| {
                        host.store
                            .push_toast(ToastLevel::Success, "已复制启动命令到剪贴板");
                        cx.notify();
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

        let osd = render_osd(store_ref.osd.as_ref(), store_ref.osd_enabled, &palette);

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
                            .p(px(24.))
                            .flex()
                            .flex_col()
                            .gap(px(16.))
                            .children(banner)
                            .child(content),
                    ),
            )
            .children(osd)
            .children(toasts)
            .children(dialog)
    }
}
