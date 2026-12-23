//! UI 状态模型、趋势历史缓冲与脏草稿防覆盖机制。

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use hw_core::registers::{
    BatteryMode, DualFanTable, FanCurve, PerfMode, PowerLimits, PresetMode, default_fan_table,
    default_power_limits,
};
use hw_core::{
    AuditEntry, AuditStatus, DeviceState, HealthSnapshot, HotkeyEvent, HotkeyStatus,
    SystemHardwareInfo, TelemetrySnapshot,
};
use serde::{Deserialize, Serialize};

use crate::color_profile::ColorProfileState;
use crate::components::osd::OsdState;
use crate::display::DisplayRefreshState;
use crate::power_ctl::PowerControlState;
use crate::profiles::UserProfile;
use crate::system_quick::SystemQuickState;
use crate::theme::{PowerSceneRule, UiSkin, UiThemeMode, default_ambient_glow};

pub const HISTORY_CAPACITY: usize = 60;
pub const TOAST_TTL: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavTab {
    #[default]
    Overview,
    #[serde(alias = "fan_curve")]
    Performance,
    DisplayGpu,
    KeyboardQuick,
    #[serde(alias = "battery_keyboard")]
    BatteryPower,
    #[serde(alias = "diagnostics")]
    Settings,
}

impl NavTab {
    pub const ALL: [NavTab; 6] = [
        NavTab::Overview,
        NavTab::Performance,
        NavTab::DisplayGpu,
        NavTab::KeyboardQuick,
        NavTab::BatteryPower,
        NavTab::Settings,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Overview => "总览",
            Self::Performance => "性能与散热",
            Self::DisplayGpu => "显示与显卡",
            Self::KeyboardQuick => "键盘与热键",
            Self::BatteryPower => "电池与电源",
            Self::Settings => "系统与设置",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Overview => "实时性能监控、模式切换与场景速控",
            Self::Performance => "四档性能模式、CPU 功耗墙、16 档风扇曲线与场景方案",
            Self::DisplayGpu => "刷新率切换、原厂色彩校色与独显休眠管理",
            Self::KeyboardQuick => "单区键盘背光状态、WMI 快捷键与 OSD 轻提示",
            Self::BatteryPower => "电池深度健康指标与充电保护策略",
            Self::Settings => "设备硬件画像、应用偏好、安全解锁与高级诊断",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PerfSubTab {
    #[default]
    ModesAndPower,
    FanCurve,
    Profiles,
}

impl PerfSubTab {
    pub const ALL: [PerfSubTab; 3] = [Self::ModesAndPower, Self::FanCurve, Self::Profiles];

    #[allow(dead_code)]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ModesAndPower => "模式与功耗墙",
            Self::FanCurve => "16 档风扇曲线",
            Self::Profiles => "场景方案",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FanSide {
    #[default]
    Cpu,
    Gpu,
}

impl FanSide {
    #[allow(dead_code)]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU 主风扇",
            Self::Gpu => "GPU 副风扇",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AuditFilter {
    #[default]
    All,
    Ok,
    Denied,
    Error,
}

impl AuditFilter {
    pub const ALL: [AuditFilter; 4] = [Self::All, Self::Ok, Self::Denied, Self::Error];

    #[allow(dead_code)]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Ok => "成功",
            Self::Denied => "拦截",
            Self::Error => "异常",
        }
    }

    pub fn matches(self, status: AuditStatus) -> bool {
        match self {
            Self::All => true,
            Self::Ok => status == AuditStatus::Ok,
            Self::Denied => status == AuditStatus::Denied,
            Self::Error => status == AuditStatus::Error,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct ToastItem {
    pub id: u64,
    pub level: ToastLevel,
    pub message: String,
    pub created_at: Instant,
}

/// 60 点实时遥测历史环形缓冲。
#[derive(Debug, Clone, Default)]
pub struct TelemetryHistory {
    pub cpu_usage: VecDeque<f32>,
    pub gpu_temp: VecDeque<f32>,
    pub gpu_power: VecDeque<f32>,
    pub cpu_fan: VecDeque<f32>,
    pub gpu_fan: VecDeque<f32>,
}

impl TelemetryHistory {
    fn push_capped(buf: &mut VecDeque<f32>, value: f32) {
        if buf.len() >= HISTORY_CAPACITY {
            buf.pop_front();
        }
        buf.push_back(value);
    }

    pub fn push(&mut self, snap: &TelemetrySnapshot) {
        Self::push_capped(&mut self.cpu_usage, snap.cpu_usage as f32);
        Self::push_capped(&mut self.gpu_temp, snap.gpu_temp as f32);
        Self::push_capped(
            &mut self.gpu_power,
            snap.nvml.power_w.unwrap_or(0.0) as f32,
        );
        Self::push_capped(&mut self.cpu_fan, f32::from(snap.cpu_fan_rpm));
        Self::push_capped(&mut self.gpu_fan, f32::from(snap.gpu_fan_rpm));
    }
}

/// 风扇曲线草稿（带脏标记防止轮询覆盖）。
#[derive(Debug, Clone)]
pub struct FanDraftState {
    pub side: FanSide,
    pub ref_mode: PresetMode,
    pub cpu: FanCurve,
    pub gpu: FanCurve,
    pub enable: bool,
    pub dirty: bool,
    pub initialized: bool,
    pub selected_slot: Option<usize>,
}

impl Default for FanDraftState {
    fn default() -> Self {
        let defaults = default_fan_table(PresetMode::Gaming);
        Self {
            side: FanSide::Cpu,
            ref_mode: PresetMode::Gaming,
            cpu: defaults.cpu,
            gpu: defaults.gpu,
            enable: false,
            dirty: false,
            initialized: false,
            selected_slot: None,
        }
    }
}

impl FanDraftState {
    pub fn active_curve(&self) -> &FanCurve {
        match self.side {
            FanSide::Cpu => &self.cpu,
            FanSide::Gpu => &self.gpu,
        }
    }

    pub fn active_curve_mut(&mut self) -> &mut FanCurve {
        match self.side {
            FanSide::Cpu => &mut self.cpu,
            FanSide::Gpu => &mut self.gpu,
        }
    }

    pub fn sync_from_state(&mut self, state: &DeviceState, force: bool) {
        if self.dirty && !force {
            return;
        }
        self.cpu = state.fan_table.cpu;
        self.gpu = state.fan_table.gpu;
        self.enable = state.ramfan1p5.enabled;
        self.dirty = false;
        self.initialized = true;
    }

    pub fn apply_table(&mut self, table: &DualFanTable) {
        self.cpu = table.cpu;
        self.gpu = table.gpu;
        self.dirty = true;
    }
}

/// 应用全局状态模型（仅在 GPUI 主线程读写）。
pub struct AppStore {
    pub active_tab: NavTab,
    pub skin: UiSkin,
    pub theme_mode: UiThemeMode,
    pub ambient_glow: u8,
    pub minimize_to_tray: bool,
    pub window_hidden: bool,
    pub is_mock: bool,
    pub allow_write_arg: bool,
    pub audit_path_display: String,

    pub loading: bool,
    pub offline_error: Option<String>,
    pub last_updated: Option<Instant>,
    pub last_updated_clock: String,

    pub health: Option<HealthSnapshot>,
    pub telemetry: Option<TelemetrySnapshot>,
    pub state: Option<DeviceState>,
    pub audit: Vec<AuditEntry>,
    pub audit_filter: AuditFilter,
    pub history: TelemetryHistory,

    /// Custom 功耗墙草稿（`dirty` 时后台刷新不覆盖）。
    pub draft_pl: Option<PowerLimits>,
    pub draft_pl_dirty: bool,

    /// RamFan1p5 风扇曲线草稿（`dirty` 时后台刷新不覆盖）。
    pub draft_fan: FanDraftState,

    pub busy_actions: HashSet<&'static str>,
    pub toasts: Vec<ToastItem>,
    next_toast_id: u64,

    pub hotkey_status: HotkeyStatus,
    pub last_hotkey: Option<HotkeyEvent>,
    pub last_hotkey_time: Option<String>,

    pub write_lock_dialog_open: bool,
    pub write_lock_error: Option<String>,

    pub display_refresh: DisplayRefreshState,
    pub auto_refresh_on_power: bool,
    pub ac_refresh_hz: u32,
    pub dc_refresh_hz: u32,
    pub sync_refresh_with_mode: bool,
    pub sync_win_power_with_mode: bool,
    pub power_auto_enabled: bool,
    pub ac_rule: PowerSceneRule,
    pub dc_rule: PowerSceneRule,
    pub power_rule_tab: usize,
    pub power_ctl: PowerControlState,
    pub system_quick: SystemQuickState,
    pub fan_preset_idx: Option<usize>,
    pub autostart_enabled: bool,

    pub perf_subtab: PerfSubTab,
    pub geek_mode: bool,
    pub osd_enabled: bool,
    pub quick_unlock_mode: bool,
    pub saved_battery_mode: Option<BatteryMode>,
    pub auto_restore_battery_mode: bool,
    pub manual_unlock_shown: bool,
    pub advanced_diag_open: bool,

    pub hardware_info: SystemHardwareInfo,
    pub color_profile: ColorProfileState,
    pub profiles: Vec<UserProfile>,
    pub dgpu_cycling: bool,
    pub killing_conflicts: bool,
    pub osd: Option<OsdState>,
}

impl AppStore {
    pub fn new(
        active_tab: NavTab,
        theme_mode: UiThemeMode,
        minimize_to_tray: bool,
        is_mock: bool,
        allow_write_arg: bool,
        audit_path_display: String,
    ) -> Self {
        Self {
            active_tab,
            skin: UiSkin::Obsidian,
            theme_mode,
            ambient_glow: default_ambient_glow(),
            minimize_to_tray,
            window_hidden: false,
            is_mock,
            allow_write_arg,
            audit_path_display,
            loading: true,
            offline_error: None,
            last_updated: None,
            last_updated_clock: "--:--:--".to_string(),
            health: None,
            telemetry: None,
            state: None,
            audit: Vec::new(),
            audit_filter: AuditFilter::All,
            history: TelemetryHistory::default(),
            draft_pl: None,
            draft_pl_dirty: false,
            draft_fan: FanDraftState::default(),
            busy_actions: HashSet::new(),
            toasts: Vec::new(),
            next_toast_id: 1,
            hotkey_status: if is_mock {
                HotkeyStatus::Unavailable("Mock 模式下未启用 WMI 热键监听".to_string())
            } else {
                HotkeyStatus::Connecting
            },
            last_hotkey: None,
            last_hotkey_time: None,
            write_lock_dialog_open: false,
            write_lock_error: None,
            display_refresh: DisplayRefreshState::default(),
            auto_refresh_on_power: false,
            ac_refresh_hz: 240,
            dc_refresh_hz: 60,
            sync_refresh_with_mode: false,
            sync_win_power_with_mode: false,
            power_auto_enabled: false,
            ac_rule: PowerSceneRule::default_ac(),
            dc_rule: PowerSceneRule::default_dc(),
            power_rule_tab: 0,
            power_ctl: PowerControlState::default(),
            system_quick: SystemQuickState::default(),
            fan_preset_idx: None,
            autostart_enabled: false,
            perf_subtab: PerfSubTab::ModesAndPower,
            geek_mode: false,
            osd_enabled: true,
            quick_unlock_mode: true,
            saved_battery_mode: None,
            auto_restore_battery_mode: true,
            manual_unlock_shown: false,
            advanced_diag_open: false,
            hardware_info: SystemHardwareInfo::default(),
            color_profile: ColorProfileState::default(),
            profiles: crate::profiles::default_profiles(),
            dgpu_cycling: false,
            killing_conflicts: false,
            osd: None,
        }
    }

    pub fn is_read_only(&self) -> bool {
        self.health
            .as_ref()
            .map(|h| h.read_only)
            .or_else(|| self.state.as_ref().map(|s| s.read_only))
            .unwrap_or(true)
    }

    pub fn write_capable(&self) -> bool {
        self.health
            .as_ref()
            .map(|h| h.write_capable)
            .or_else(|| self.state.as_ref().map(|s| s.write_capable))
            .unwrap_or(self.is_mock || self.allow_write_arg)
    }

    pub fn is_hard_read_only(&self) -> bool {
        !self.write_capable()
    }

    pub fn has_oem_conflict(&self) -> bool {
        self.health
            .as_ref()
            .is_some_and(|h| !h.conflicts.is_empty())
    }

    pub fn can_write(&self) -> bool {
        self.write_capable()
            && !self.is_read_only()
            && !self.has_oem_conflict()
            && self
                .health
                .as_ref()
                .is_some_and(|h| h.driver_ok && h.project_id == Some(0x19))
    }

    pub fn is_busy(&self, action: &'static str) -> bool {
        self.busy_actions.contains(action)
    }

    pub fn apply_telemetry(&mut self, snap: TelemetrySnapshot) {
        self.last_updated_clock = extract_local_hms(&snap.timestamp);
        self.last_updated = Some(Instant::now());
        self.offline_error = None;
        self.loading = false;
        self.history.push(&snap);
        self.telemetry = Some(snap);
    }

    /// 刷新设备状态：严格遵守脏草稿保护，绝不覆盖用户未提交的 `draft_pl` 或 `draft_fan`。
    pub fn apply_state(&mut self, state: DeviceState) {
        if !self.draft_pl_dirty || self.draft_pl.is_none() {
            self.draft_pl = Some(effective_pl_for_draft(&state));
            self.draft_pl_dirty = false;
        }
        self.draft_fan.sync_from_state(&state, false);
        self.state = Some(state);
    }

    pub fn discard_pl_draft(&mut self) {
        if let Some(st) = &self.state {
            self.draft_pl = Some(effective_pl_for_draft(st));
        }
        self.draft_pl_dirty = false;
    }

    pub fn discard_fan_draft(&mut self) {
        if let Some(st) = self.state.clone() {
            self.draft_fan.sync_from_state(&st, true);
        } else {
            let defaults = default_fan_table(self.draft_fan.ref_mode);
            self.draft_fan.cpu = defaults.cpu;
            self.draft_fan.gpu = defaults.gpu;
            self.draft_fan.dirty = false;
        }
    }

    pub fn push_toast(&mut self, level: ToastLevel, message: impl Into<String>) {
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.saturating_add(1);
        self.toasts.push(ToastItem {
            id,
            level,
            message: message.into(),
            created_at: Instant::now(),
        });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }

    pub fn dismiss_toast(&mut self, id: u64) {
        self.toasts.retain(|t| t.id != id);
    }

    /// 移除过期 Toast，返回是否有变更。
    pub fn prune_toasts(&mut self) -> bool {
        let now = Instant::now();
        let before = self.toasts.len();
        self.toasts.retain(|t| now.duration_since(t.created_at) < TOAST_TTL);
        let osd_expired = if self.osd.as_ref().is_some_and(|o| o.is_expired()) {
            self.osd = None;
            true
        } else {
            false
        };
        self.toasts.len() != before || osd_expired
    }

    pub fn filtered_audit(&self) -> Vec<&AuditEntry> {
        self.audit
            .iter()
            .rev()
            .filter(|e| self.audit_filter.matches(e.status))
            .collect()
    }
}

/// 将 ISO-8601 UTC 时间戳转为本地 `HH:MM:SS` 展示（失败则直接截取 UTC 时分秒）。
pub fn extract_local_hms(iso_utc: &str) -> String {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::GetLocalTime;
        let _ = iso_utc;
        // SAFETY: `GetLocalTime` 无副作用且返回当前本地 `SYSTEMTIME`。
        let st = unsafe { GetLocalTime() };
        format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
    }
    #[cfg(not(windows))]
    {
        iso_utc
            .split('T')
            .nth(1)
            .and_then(|s| s.get(0..8))
            .unwrap_or("--:--:--")
            .to_string()
    }
}

/// 当 EC 返回非 Custom 哨兵 `0/0/0` 时，回退对应模式的默认表或官方预设 PL，避免 Custom 滑块显示 0W 并触发红框校验报错。
pub fn effective_pl_for_draft(state: &DeviceState) -> PowerLimits {
    let pl = state.power_limits;
    if pl.pl1 != 0 || pl.pl2 != 0 || pl.pl4 != 0 {
        return pl;
    }
    let preset = match state.mode {
        Some(PerfMode::Office) => PresetMode::Office,
        Some(PerfMode::Turbo) => PresetMode::Turbo,
        _ => PresetMode::Gaming,
    };
    if let Some(entry) = state.default_power_limits.get(preset.as_str())
        && entry.pl1 >= 15
        && entry.pl2 >= entry.pl1
        && entry.pl4 >= entry.pl2
    {
        return PowerLimits {
            pl1: entry.pl1,
            pl2: entry.pl2,
            pl4: entry.pl4,
        };
    }
    default_power_limits(preset)
}

/// 充电保护策略中文标签。
pub const fn battery_mode_label(mode: BatteryMode) -> &'static str {
    match mode {
        BatteryMode::High => "长效满电",
        BatteryMode::Middle => "平衡护电",
        BatteryMode::Low => "工作站养护",
    }
}

/// 判定启动首轮是否需要一次性自动恢复用户保存的充电保护策略（`0x07A6`）。
pub fn should_auto_restore_battery_mode(
    auto_restore: bool,
    saved: Option<BatteryMode>,
    health: &HealthSnapshot,
    state: &DeviceState,
) -> Option<BatteryMode> {
    if !auto_restore {
        return None;
    }
    let target = saved?;
    if !health.driver_ok
        || health.project_id != Some(0x19)
        || !health.conflicts.is_empty()
        || !health.write_capable
    {
        return None;
    }
    if state.battery_mode == Some(target) {
        return None;
    }
    Some(target)
}

pub fn format_hotkey_event(event: HotkeyEvent) -> &'static str {
    match event {
        HotkeyEvent::FanModeSwitch => "性能模式切换键 (0xB0)",
        HotkeyEvent::FanBoostUpdate => "强冷风扇切换键 (0xA7)",
        HotkeyEvent::KeyboardLedLevel(_) => "键盘背光亮度键 (0x3B..0x3F)",
        HotkeyEvent::WinKeyLock(true) => "Win 键锁定 (0x40)",
        HotkeyEvent::WinKeyLock(false) => "Win 键解锁 (0x41)",
        HotkeyEvent::FnLockChange => "Fn 锁定状态变化 (0xB8)",
        HotkeyEvent::Unknown(_) => "未知 ACPI 热键事件",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hw_core::registers::{BatteryMode, PerfMode, ProtocolStatus, RgbColor, default_fan_table};
    use hw_core::telemetry::{KeyboardState, ProtocolVerification, RamFan1p5State};
    use std::collections::BTreeMap;

    fn sample_state(pl1: u8, pl2: u8, pl4: u8, boost: bool) -> DeviceState {
        let table = default_fan_table(PresetMode::Gaming);
        DeviceState {
            project_id: 0x19,
            mode: Some(PerfMode::Gaming),
            mode_register_0x0751: if boost { 0x40 } else { 0x00 },
            custom_mode_flag_0x0726: 0,
            fan_boost: boost,
            power_limits: PowerLimits { pl1, pl2, pl4 },
            default_power_limits: BTreeMap::new(),
            official_power_limit_reference: BTreeMap::new(),
            battery_mode: Some(BatteryMode::High),
            battery_register_0x07a6: 0x00,
            keyboard: KeyboardState {
                raw_0x078c: 0x62,
                raw_hex: "0x62".to_string(),
                enabled: true,
                power_disabled: false,
                brightness: 0,
                brightness_in_range_0_4: true,
                setter_valid_flag_bit4: false,
                rgb_levels: RgbColor { r: 0, g: 0, b: 0 },
                trigger_raw_0x0767: 0,
                protocol_status: ProtocolStatus::Verified,
                write_blocked: false,
                observed_register_0x078c: 0x62,
            },
            ramfan1p5: RamFan1p5State {
                enabled: false,
                raw_0x07c6: 0,
                enable_mask: 0x04,
                support: true,
            },
            myfancci_mode_index_0x07ab: 0,
            fan_table: table,
            default_fan_tables: BTreeMap::new(),
            protocol_verification: ProtocolVerification::default(),
            read_only: true,
            write_capable: false,
            conflicts: Vec::new(),
        }
    }

    #[test]
    fn dirty_drafts_are_not_overwritten_by_polling() {
        let mut store = AppStore::new(
            NavTab::Performance,
            UiThemeMode::Dark,
            true,
            true,
            false,
            "mock.jsonl".to_string(),
        );
        // 首次刷新正常初始化草稿。
        store.apply_state(sample_state(65, 65, 100, false));
        assert_eq!(
            store.draft_pl,
            Some(PowerLimits {
                pl1: 65,
                pl2: 65,
                pl4: 100
            })
        );
        assert!(store.draft_fan.initialized);

        // 用户修改 PL 与风扇曲线草稿并标脏。
        store.draft_pl = Some(PowerLimits {
            pl1: 45,
            pl2: 55,
            pl4: 85,
        });
        store.draft_pl_dirty = true;
        store.draft_fan.cpu[3].duty = 55;
        store.draft_fan.dirty = true;

        // 后台轮询返回新硬件状态，必须保留未提交草稿。
        store.apply_state(sample_state(90, 90, 100, true));
        assert_eq!(
            store.draft_pl,
            Some(PowerLimits {
                pl1: 45,
                pl2: 55,
                pl4: 85
            })
        );
        assert_eq!(store.draft_fan.cpu[3].duty, 55);
        assert_eq!(store.state.as_ref().unwrap().fan_boost, true);

        // 放弃草稿后应恢复到最新硬件状态。
        store.discard_pl_draft();
        store.discard_fan_draft();
        assert_eq!(
            store.draft_pl,
            Some(PowerLimits {
                pl1: 90,
                pl2: 90,
                pl4: 100
            })
        );
        assert!(!store.draft_pl_dirty);
        assert!(!store.draft_fan.dirty);
    }

    #[test]
    fn nav_tab_aliases_support_legacy_ui_json() {
        let a: NavTab = serde_json::from_str("\"fan_curve\"").unwrap();
        let b: NavTab = serde_json::from_str("\"battery_keyboard\"").unwrap();
        let c: NavTab = serde_json::from_str("\"diagnostics\"").unwrap();
        assert_eq!(a, NavTab::Performance);
        assert_eq!(b, NavTab::BatteryPower);
        assert_eq!(c, NavTab::Settings);
    }

    #[test]
    fn history_ring_caps_at_60_samples() {
        let mut hist = TelemetryHistory::default();
        for i in 0..80 {
            let mut snap = TelemetrySnapshot {
                timestamp: "2026-12-22T06:00:00Z".to_string(),
                bus_mode: "mock".to_string(),
                cpu_temp: 40,
                cpu_temp_c: Some(40.0),
                ec_cpu_temp_candidate: 40,
                cpu_temp_verified: false,
                cpu_temp_source: "ec".to_string(),
                cpu_usage: f64::from(i),
                cpu_logical_cores: 16,
                gpu_temp: 50,
                gpu_temp_verified: true,
                gpu_temp_source: "nvml".to_string(),
                gpu_available: true,
                nvml: hw_core::NvmlReport::unavailable(None, "none"),
                cpu_fan_rpm: 2000,
                gpu_fan_rpm: 2100,
                memory: hw_core::MemoryInfo {
                    total_mb: Some(16384.0),
                    used_mb: Some(8192.0),
                    available_mb: Some(8192.0),
                    percent: Some(50.0),
                },
                battery: hw_core::BatteryStatus {
                    percent: Some(90),
                    source: Some("mock".to_string()),
                    ac_online: Some(true),
                    charging: Some(false),
                    battery_flag: None,
                    battery_life_time_s: None,
                },
                battery_deep: hw_core::BatteryDeepInfo::default(),
                battery_ec_temp_c: Some(28.9),
                battery_cycle_count: Some(14),
                disks: Vec::new(),
                ec_gpu_temp_candidate: 45,
            };
            snap.nvml.power_w = Some(12.5);
            hist.push(&snap);
        }
        assert_eq!(hist.cpu_usage.len(), HISTORY_CAPACITY);
        assert_eq!(*hist.cpu_usage.front().unwrap(), 20.0);
        assert_eq!(*hist.cpu_usage.back().unwrap(), 79.0);
    }

    #[test]
    fn zero_sentinel_pl_falls_back_to_preset_reference() {
        let mut store = AppStore::new(
            NavTab::Performance,
            UiThemeMode::Dark,
            true,
            true,
            false,
            "mock.jsonl".to_string(),
        );
        store.apply_state(sample_state(0, 0, 0, false));
        assert_eq!(
            store.draft_pl,
            Some(PowerLimits {
                pl1: 65,
                pl2: 65,
                pl4: 100
            })
        );
        store.discard_pl_draft();
        assert_eq!(
            store.draft_pl,
            Some(PowerLimits {
                pl1: 65,
                pl2: 65,
                pl4: 100
            })
        );
    }

    #[test]
    fn auto_restore_battery_mode_checks_safety_gates() {
        let mut health = HealthSnapshot {
            status: "ok".to_string(),
            mode: "live".to_string(),
            driver_ok: true,
            nvml_ok: true,
            project_id: Some(0x19),
            read_only: true,
            write_capable: true,
            conflicts: Vec::new(),
            error: None,
        };
        let mut state = sample_state(65, 65, 100, false);
        state.battery_mode = Some(BatteryMode::High);

        // 正常条件：需要从 High 恢复为 Low
        assert_eq!(
            should_auto_restore_battery_mode(true, Some(BatteryMode::Low), &health, &state),
            Some(BatteryMode::Low)
        );
        // 关闭开关或未保存策略时不恢复
        assert_eq!(
            should_auto_restore_battery_mode(false, Some(BatteryMode::Low), &health, &state),
            None
        );
        assert_eq!(
            should_auto_restore_battery_mode(true, None, &health, &state),
            None
        );
        // 当前已经一致时不重复写 EC
        assert_eq!(
            should_auto_restore_battery_mode(true, Some(BatteryMode::High), &health, &state),
            None
        );
        // 任一安全门禁不满足时禁止恢复
        health.conflicts = vec!["GCUService.exe".to_string()];
        assert_eq!(
            should_auto_restore_battery_mode(true, Some(BatteryMode::Low), &health, &state),
            None
        );
        health.conflicts.clear();
        health.write_capable = false;
        assert_eq!(
            should_auto_restore_battery_mode(true, Some(BatteryMode::Low), &health, &state),
            None
        );
        health.write_capable = true;
        health.project_id = Some(0x20);
        assert_eq!(
            should_auto_restore_battery_mode(true, Some(BatteryMode::Low), &health, &state),
            None
        );
        health.project_id = Some(0x19);
        health.driver_ok = false;
        assert_eq!(
            should_auto_restore_battery_mode(true, Some(BatteryMode::Low), &health, &state),
            None
        );
    }
}
