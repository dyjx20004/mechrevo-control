//! Obsidian Prism 烟熏黑曜多皮肤主题系统与 UI 偏好持久化。
//!
//! 默认旗舰皮肤为 `UiSkin::Obsidian`（黑曜棱镜），保留 `IceBlade`、`CyberGlass`、`MechaHud` 兼容，
//! 并支持 4 档 `ambient_glow`（`0 / 35 / 70 / 100`，默认 `35`）动态缩放微光浓度。

use std::fs;
use std::path::PathBuf;

use gpui::{App, BoxShadow, Hsla, point, px, rgb, rgba};
use gpui_component::{Theme, ThemeMode};
use hw_core::registers::{BatteryMode, PerfMode};
use serde::{Deserialize, Serialize};

use crate::power_ctl::{CpuBoostMode, WinPowerMode};
use crate::state::NavTab;

pub const UI_FONT_FAMILY: &str = "Microsoft YaHei UI";
pub const MONO_FONT_FAMILY: &str = "Cascadia Code";

pub const AMBIENT_GLOW_LEVELS: [u8; 4] = [0, 35, 70, 100];

pub const fn default_ambient_glow() -> u8 {
    35
}

pub const fn default_true() -> bool {
    true
}

/// 将任意 `ambient_glow` 百分比归一化到合法档位（0 / 35 / 70 / 100）。
pub fn normalize_ambient_glow(raw: u8) -> u8 {
    match raw {
        0..=17 => 0,
        18..=52 => 35,
        53..=85 => 70,
        _ => 100,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiThemeMode {
    #[default]
    Dark,
    Light,
}

impl UiThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiSkin {
    #[default]
    Obsidian,
    IceBlade,
    CyberGlass,
    MechaHud,
}

impl UiSkin {
    pub const ALL: [UiSkin; 4] = [
        Self::Obsidian,
        Self::IceBlade,
        Self::CyberGlass,
        Self::MechaHud,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Obsidian => 0,
            Self::IceBlade => 1,
            Self::CyberGlass => 2,
            Self::MechaHud => 3,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Obsidian,
            1 => Self::IceBlade,
            2 => Self::CyberGlass,
            _ => Self::MechaHud,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Obsidian => "黑曜棱镜",
            Self::IceBlade => "冰刃仪表",
            Self::CyberGlass => "赛博玻璃",
            Self::MechaHud => "机甲 HUD",
        }
    }
}

/// 皮肤 × 深浅色 × 背景微光完整色板 Token。
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    #[allow(dead_code)]
    pub skin: UiSkin,
    pub is_dark: bool,
    #[allow(dead_code)]
    pub ambient_glow: u8,
    pub glow_factor: f32,
    pub bg: Hsla,
    pub surface: Hsla,
    pub surface_elevated: Hsla,
    pub card: Hsla,
    pub card_hover: Hsla,
    pub track_bg: Hsla,
    pub pill_active_bg: Hsla,
    pub pill_active_border: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub fg: Hsla,
    pub fg_muted: Hsla,
    pub fg_subtle: Hsla,
    pub accent: Hsla,
    pub accent_secondary: Hsla,
    pub accent_soft: Hsla,
    #[allow(dead_code)]
    pub accent_border: Hsla,
    pub success: Hsla,
    pub success_soft: Hsla,
    pub warning: Hsla,
    pub warning_soft: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub turbo: Hsla,
    pub violet: Hsla,
    pub danger_zone_fill: Hsla,
    pub backdrop: Hsla,
    pub card_radius: f32,
}

impl Palette {
    #[allow(dead_code)]
    pub fn for_mode(mode: UiThemeMode) -> Self {
        Self::for_skin_glow(UiSkin::Obsidian, mode, default_ambient_glow())
    }

    #[allow(dead_code)]
    pub fn for_skin(skin: UiSkin, mode: UiThemeMode) -> Self {
        Self::for_skin_glow(skin, mode, default_ambient_glow())
    }

    pub fn for_skin_glow(skin: UiSkin, mode: UiThemeMode, ambient_glow: u8) -> Self {
        let is_dark = mode.is_dark();
        let norm_glow = normalize_ambient_glow(ambient_glow);
        let glow_factor = f32::from(norm_glow) / 100.0;

        let base = match (skin, is_dark) {
            // 旗舰默认：Obsidian 黑曜棱镜（Dark）
            (UiSkin::Obsidian, true) => Self {
                skin,
                is_dark,
                ambient_glow: norm_glow,
                glow_factor,
                bg: rgb(0x0E0E11).into(),
                surface: rgb(0x09090B).into(),
                surface_elevated: rgb(0x18181D).into(),
                card: rgb(0x131316).into(),
                card_hover: rgb(0x1F1F24).into(),
                track_bg: rgb(0x0B0B0E).into(),
                pill_active_bg: rgb(0x2C2C32).into(),
                pill_active_border: rgb(0x52525B).into(),
                border: rgb(0x242429).into(),
                border_strong: rgb(0x3F3F46).into(),
                fg: rgb(0xFAFAFA).into(),
                fg_muted: rgb(0x8E8E98).into(),
                fg_subtle: rgb(0x666670).into(),
                accent: rgb(0x38BDF8).into(),
                accent_secondary: rgb(0x818CF8).into(),
                accent_soft: rgba(0x38BDF81C).into(),
                accent_border: rgba(0x38BDF855).into(),
                success: rgb(0x10B981).into(),
                success_soft: rgba(0x10B9811F).into(),
                warning: rgb(0xF59E0B).into(),
                warning_soft: rgba(0xF59E0B1F).into(),
                danger: rgb(0xEF4444).into(),
                danger_soft: rgba(0xEF44441F).into(),
                turbo: rgb(0xF97316).into(),
                violet: rgb(0xA78BFA).into(),
                danger_zone_fill: rgba(0xEF444424).into(),
                backdrop: rgba(0x050507C2).into(),
                card_radius: 12.0,
            },
            // 旗舰默认：Obsidian 白昼冷晶（Light）
            (UiSkin::Obsidian, false) => Self {
                skin,
                is_dark,
                ambient_glow: norm_glow,
                glow_factor,
                bg: rgb(0xF4F7FB).into(),
                surface: rgb(0xE8EEF6).into(),
                surface_elevated: rgb(0xEEF3F9).into(),
                card: rgb(0xFFFFFF).into(),
                card_hover: rgb(0xE2E8F0).into(),
                track_bg: rgb(0xE6EAF0).into(),
                pill_active_bg: rgb(0xFFFFFF).into(),
                pill_active_border: rgb(0xCBD5E1).into(),
                border: rgb(0xD8DEE8).into(),
                border_strong: rgb(0x94A3B8).into(),
                fg: rgb(0x0F172A).into(),
                fg_muted: rgb(0x475569).into(),
                fg_subtle: rgb(0x64748B).into(),
                accent: rgb(0x0284C7).into(),
                accent_secondary: rgb(0x6366F1).into(),
                accent_soft: rgba(0x0284C718).into(),
                accent_border: rgba(0x0284C755).into(),
                success: rgb(0x059669).into(),
                success_soft: rgba(0x0596691A).into(),
                warning: rgb(0xD97706).into(),
                warning_soft: rgba(0xD977061A).into(),
                danger: rgb(0xDC2626).into(),
                danger_soft: rgba(0xDC26261A).into(),
                turbo: rgb(0xEA580C).into(),
                violet: rgb(0x7C3AED).into(),
                danger_zone_fill: rgba(0xEF444422).into(),
                backdrop: rgba(0x0F172A6E).into(),
                card_radius: 12.0,
            },

            // 冰刃仪表
            (UiSkin::IceBlade, true) => Self {
                skin,
                is_dark,
                ambient_glow: norm_glow,
                glow_factor,
                bg: rgb(0x070A0F).into(),
                surface: rgb(0x0A0F17).into(),
                surface_elevated: rgb(0x131B26).into(),
                card: rgb(0x0E141D).into(),
                card_hover: rgb(0x16202F).into(),
                track_bg: rgb(0x080C12).into(),
                pill_active_bg: rgb(0x1C2838).into(),
                pill_active_border: rgb(0x38BDF8).into(),
                border: rgb(0x1E293B).into(),
                border_strong: rgb(0x334155).into(),
                fg: rgb(0xF8FAFC).into(),
                fg_muted: rgb(0x94A3B8).into(),
                fg_subtle: rgb(0x64748B).into(),
                accent: rgb(0x38BDF8).into(),
                accent_secondary: rgb(0x60A5FA).into(),
                accent_soft: rgba(0x38BDF81C).into(),
                accent_border: rgba(0x38BDF866).into(),
                success: rgb(0x10B981).into(),
                success_soft: rgba(0x10B9811F).into(),
                warning: rgb(0xF59E0B).into(),
                warning_soft: rgba(0xF59E0B1F).into(),
                danger: rgb(0xEF4444).into(),
                danger_soft: rgba(0xEF44441F).into(),
                turbo: rgb(0xFF6B2B).into(),
                violet: rgb(0x818CF8).into(),
                danger_zone_fill: rgba(0xEF444424).into(),
                backdrop: rgba(0x020617B8).into(),
                card_radius: 12.0,
            },
            (UiSkin::IceBlade, false) => Self {
                skin,
                is_dark,
                ambient_glow: norm_glow,
                glow_factor,
                bg: rgb(0xF1F5F9).into(),
                surface: rgb(0xE2EAF2).into(),
                surface_elevated: rgb(0xEDF2F7).into(),
                card: rgb(0xFFFFFF).into(),
                card_hover: rgb(0xE2E8F0).into(),
                track_bg: rgb(0xE5ECF4).into(),
                pill_active_bg: rgb(0xFFFFFF).into(),
                pill_active_border: rgb(0x0284C7).into(),
                border: rgb(0xCBD5E1).into(),
                border_strong: rgb(0x94A3B8).into(),
                fg: rgb(0x0F172A).into(),
                fg_muted: rgb(0x475569).into(),
                fg_subtle: rgb(0x64748B).into(),
                accent: rgb(0x0284C7).into(),
                accent_secondary: rgb(0x2563EB).into(),
                accent_soft: rgba(0x0284C718).into(),
                accent_border: rgba(0x0284C766).into(),
                success: rgb(0x059669).into(),
                success_soft: rgba(0x0596691A).into(),
                warning: rgb(0xD97706).into(),
                warning_soft: rgba(0xD977061A).into(),
                danger: rgb(0xDC2626).into(),
                danger_soft: rgba(0xDC26261A).into(),
                turbo: rgb(0xEA580C).into(),
                violet: rgb(0x6366F1).into(),
                danger_zone_fill: rgba(0xEF444422).into(),
                backdrop: rgba(0x0F172A75).into(),
                card_radius: 12.0,
            },

            // 赛博玻璃
            (UiSkin::CyberGlass, true) => Self {
                skin,
                is_dark,
                ambient_glow: norm_glow,
                glow_factor,
                bg: rgb(0x070712).into(),
                surface: rgb(0x0B0B1A).into(),
                surface_elevated: rgb(0x161730).into(),
                card: rgb(0x111226).into(),
                card_hover: rgb(0x1D1E3E).into(),
                track_bg: rgb(0x0A0A16).into(),
                pill_active_bg: rgb(0x25264A).into(),
                pill_active_border: rgb(0x8B5CF6).into(),
                border: rgb(0x2A2B4F).into(),
                border_strong: rgb(0x4C3D85).into(),
                fg: rgb(0xF5F3FF).into(),
                fg_muted: rgb(0xA5A6C9).into(),
                fg_subtle: rgb(0x70729B).into(),
                accent: rgb(0x22D3EE).into(),
                accent_secondary: rgb(0xA855F7).into(),
                accent_soft: rgba(0x22D3EE1E).into(),
                accent_border: rgba(0xA855F770).into(),
                success: rgb(0x34D399).into(),
                success_soft: rgba(0x34D3991F).into(),
                warning: rgb(0xFBBF24).into(),
                warning_soft: rgba(0xFBBF241F).into(),
                danger: rgb(0xFB7185).into(),
                danger_soft: rgba(0xFB71851F).into(),
                turbo: rgb(0xEC4899).into(),
                violet: rgb(0xC084FC).into(),
                danger_zone_fill: rgba(0xFB718526).into(),
                backdrop: rgba(0x05040FC2).into(),
                card_radius: 14.0,
            },
            (UiSkin::CyberGlass, false) => Self {
                skin,
                is_dark,
                ambient_glow: norm_glow,
                glow_factor,
                bg: rgb(0xF3F2FA).into(),
                surface: rgb(0xE9E6F5).into(),
                surface_elevated: rgb(0xF0EEFC).into(),
                card: rgb(0xFFFFFF).into(),
                card_hover: rgb(0xECE8FD).into(),
                track_bg: rgb(0xE6E2F5).into(),
                pill_active_bg: rgb(0xFFFFFF).into(),
                pill_active_border: rgb(0x9333EA).into(),
                border: rgb(0xDDD6FE).into(),
                border_strong: rgb(0xA78BFA).into(),
                fg: rgb(0x1E1B4B).into(),
                fg_muted: rgb(0x5B5780).into(),
                fg_subtle: rgb(0x7B779E).into(),
                accent: rgb(0x0891B2).into(),
                accent_secondary: rgb(0x9333EA).into(),
                accent_soft: rgba(0x9333EA14).into(),
                accent_border: rgba(0x9333EA55).into(),
                success: rgb(0x059669).into(),
                success_soft: rgba(0x0596691A).into(),
                warning: rgb(0xD97706).into(),
                warning_soft: rgba(0xD977061A).into(),
                danger: rgb(0xE11D48).into(),
                danger_soft: rgba(0xE11D481A).into(),
                turbo: rgb(0xDB2777).into(),
                violet: rgb(0x9333EA).into(),
                danger_zone_fill: rgba(0xE11D4822).into(),
                backdrop: rgba(0x1E1B4B6E).into(),
                card_radius: 14.0,
            },

            // 机甲 HUD
            (UiSkin::MechaHud, true) => Self {
                skin,
                is_dark,
                ambient_glow: norm_glow,
                glow_factor,
                bg: rgb(0x06090B).into(),
                surface: rgb(0x080D10).into(),
                surface_elevated: rgb(0x111A20).into(),
                card: rgb(0x0C1216).into(),
                card_hover: rgb(0x142026).into(),
                track_bg: rgb(0x070B0E).into(),
                pill_active_bg: rgb(0x182A33).into(),
                pill_active_border: rgb(0x00E5FF).into(),
                border: rgb(0x1E333B).into(),
                border_strong: rgb(0x00E5FF).into(),
                fg: rgb(0xE6F7FA).into(),
                fg_muted: rgb(0x7DA3AD).into(),
                fg_subtle: rgb(0x4E737D).into(),
                accent: rgb(0x00E5FF).into(),
                accent_secondary: rgb(0xFFB020).into(),
                accent_soft: rgba(0x00E5FF1A).into(),
                accent_border: rgba(0x00E5FF6E).into(),
                success: rgb(0x00E676).into(),
                success_soft: rgba(0x00E6761F).into(),
                warning: rgb(0xFFB020).into(),
                warning_soft: rgba(0xFFB02022).into(),
                danger: rgb(0xFF3B30).into(),
                danger_soft: rgba(0xFF3B3022).into(),
                turbo: rgb(0xFF5722).into(),
                violet: rgb(0x00B8D4).into(),
                danger_zone_fill: rgba(0xFF3B3028).into(),
                backdrop: rgba(0x020405C2).into(),
                card_radius: 6.0,
            },
            (UiSkin::MechaHud, false) => Self {
                skin,
                is_dark,
                ambient_glow: norm_glow,
                glow_factor,
                bg: rgb(0xEEF3F5).into(),
                surface: rgb(0xE2EAED).into(),
                surface_elevated: rgb(0xEAF0F2).into(),
                card: rgb(0xFFFFFF).into(),
                card_hover: rgb(0xDCE6EA).into(),
                track_bg: rgb(0xDFE8EC).into(),
                pill_active_bg: rgb(0xFFFFFF).into(),
                pill_active_border: rgb(0x008FA3).into(),
                border: rgb(0xBFD0D6).into(),
                border_strong: rgb(0x0891B2).into(),
                fg: rgb(0x0B1E24).into(),
                fg_muted: rgb(0x46636B).into(),
                fg_subtle: rgb(0x6C8890).into(),
                accent: rgb(0x008FA3).into(),
                accent_secondary: rgb(0xD97706).into(),
                accent_soft: rgba(0x008FA316).into(),
                accent_border: rgba(0x008FA360).into(),
                success: rgb(0x059669).into(),
                success_soft: rgba(0x0596691A).into(),
                warning: rgb(0xD97706).into(),
                warning_soft: rgba(0xD977061C).into(),
                danger: rgb(0xDC2626).into(),
                danger_soft: rgba(0xDC26261C).into(),
                turbo: rgb(0xEA580C).into(),
                violet: rgb(0x0284C7).into(),
                danger_zone_fill: rgba(0xDC262622).into(),
                backdrop: rgba(0x0B1E2470).into(),
                card_radius: 6.0,
            },
        };
        base
    }

    pub fn glow_shadow(&self, color: Hsla, blur: f32) -> BoxShadow {
        let f = self.glow_factor;
        BoxShadow {
            color: color.opacity(color.a * f),
            offset: point(px(0.), px(0.)),
            blur_radius: px(blur * (0.35 + 0.65 * f)),
            spread_radius: px(0.),
            inset: false,
        }
    }
}

/// 根据当前性能模式与强冷状态返回统一语义强调色。
pub fn mode_atmosphere_color(
    mode: Option<PerfMode>,
    fan_boost: bool,
    palette: &Palette,
) -> Hsla {
    if fan_boost {
        return palette.danger;
    }
    match mode {
        Some(PerfMode::Office) => palette.success,
        Some(PerfMode::Gaming) => palette.accent,
        Some(PerfMode::Turbo) => palette.turbo,
        Some(PerfMode::Custom) => palette.violet,
        None => palette.accent,
    }
}

/// 将选定皮肤、明暗模式、微光浓度与字体同步至 `gpui-component` 全局主题。
pub fn apply_to_gpui(skin: UiSkin, mode: UiThemeMode, ambient_glow: u8, cx: &mut App) {
    let target = match mode {
        UiThemeMode::Dark => ThemeMode::Dark,
        UiThemeMode::Light => ThemeMode::Light,
    };
    Theme::change(target, None, cx);
    let p = Palette::for_skin_glow(skin, mode, ambient_glow);
    Theme::update(cx, |theme| {
        theme.font_family = UI_FONT_FAMILY.into();
        theme.mono_font_family = MONO_FONT_FAMILY.into();
        theme.colors.background = p.bg;
        theme.colors.foreground = p.fg;
        theme.colors.border = p.border;
        theme.colors.input = p.border_strong;
        theme.colors.muted = p.surface_elevated;
        theme.colors.muted_foreground = p.fg_muted;
        theme.colors.popover = p.card;
        theme.colors.popover_foreground = p.fg;
        // 主按钮避免刺眼大白块，统一使用烟熏强调或沉稳亮边风格
        theme.colors.primary = p.accent;
        theme.colors.primary_foreground = if mode.is_dark() {
            rgb(0x09090B).into()
        } else {
            rgb(0xFFFFFF).into()
        };
        theme.colors.secondary = p.pill_active_bg;
        theme.colors.secondary_foreground = p.fg;
        theme.colors.accent = p.card_hover;
        theme.colors.accent_foreground = p.fg;
        theme.colors.sidebar = p.surface;
        theme.colors.sidebar_border = p.border;
        theme.colors.sidebar_foreground = p.fg;
        theme.colors.success = p.success;
        theme.colors.warning = p.warning;
        theme.colors.danger = p.danger;
        theme.colors.info = p.accent;
        theme.colors.ring = p.accent;
    });
}

/// 插电 / 拔电自动化单侧规则（`None` = 切换时保持不变）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerSceneRule {
    pub perf_mode: Option<PerfMode>,
    pub refresh_hz: Option<u32>,
    pub keyboard_on: Option<bool>,
    pub cpu_boost: Option<CpuBoostMode>,
    pub win_power_mode: Option<WinPowerMode>,
}

impl Default for PowerSceneRule {
    fn default() -> Self {
        Self::default_ac()
    }
}

impl PowerSceneRule {
    pub const fn default_ac() -> Self {
        Self {
            perf_mode: Some(PerfMode::Gaming),
            refresh_hz: Some(240),
            keyboard_on: Some(true),
            cpu_boost: Some(CpuBoostMode::EfficientAggressive),
            win_power_mode: Some(WinPowerMode::Balanced),
        }
    }

    pub const fn default_dc() -> Self {
        Self {
            perf_mode: Some(PerfMode::Office),
            refresh_hz: Some(60),
            keyboard_on: Some(false),
            cpu_boost: Some(CpuBoostMode::Disabled),
            win_power_mode: Some(WinPowerMode::BestPowerEfficiency),
        }
    }
}

/// 持久化至 `%APPDATA%\mechrevo-control\ui.json` 的用户界面偏好。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPrefs {
    pub skin: UiSkin,
    pub theme: UiThemeMode,
    #[serde(default = "default_ambient_glow")]
    #[allow(dead_code)]
    pub ambient_glow: u8,
    pub minimize_to_tray: bool,
    pub last_tab: NavTab,
    pub auto_refresh_on_power: bool,
    pub ac_refresh_hz: u32,
    pub dc_refresh_hz: u32,
    pub sync_refresh_with_mode: bool,
    pub sync_win_power_with_mode: bool,
    pub power_auto_enabled: Option<bool>,
    #[serde(default = "PowerSceneRule::default_ac")]
    pub ac_rule: PowerSceneRule,
    #[serde(default = "PowerSceneRule::default_dc")]
    pub dc_rule: PowerSceneRule,
    pub geek_mode: bool,
    pub osd_enabled: bool,
    pub quick_unlock_mode: bool,
    #[serde(default)]
    pub saved_battery_mode: Option<BatteryMode>,
    #[serde(default = "default_true")]
    pub auto_restore_battery_mode: bool,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            skin: UiSkin::Obsidian,
            theme: UiThemeMode::Dark,
            ambient_glow: default_ambient_glow(),
            minimize_to_tray: true,
            last_tab: NavTab::Overview,
            auto_refresh_on_power: false,
            ac_refresh_hz: 240,
            dc_refresh_hz: 60,
            sync_refresh_with_mode: false,
            sync_win_power_with_mode: false,
            power_auto_enabled: None,
            ac_rule: PowerSceneRule::default_ac(),
            dc_rule: PowerSceneRule::default_dc(),
            geek_mode: false,
            osd_enabled: true,
            quick_unlock_mode: true,
            saved_battery_mode: None,
            auto_restore_battery_mode: true,
        }
    }
}

impl UiPrefs {
    /// 获取有效 AC/DC 自动化总开关（首次迁移自动继承旧 `auto_refresh_on_power`）。
    pub fn effective_power_auto_enabled(&self) -> bool {
        self.power_auto_enabled.unwrap_or(self.auto_refresh_on_power)
    }

    pub fn path() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(PathBuf::from)?;
        Some(base.join("mechrevo-control").join("ui.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut prefs: Self = serde_json::from_str(&content).unwrap_or_default();
        prefs.ambient_glow = normalize_ambient_glow(prefs.ambient_glow);
        // 兼容旧版只配置了 `auto_refresh_on_power / ac_refresh_hz / dc_refresh_hz` 的 ui.json。
        if prefs.power_auto_enabled.is_none() {
            prefs.power_auto_enabled = Some(prefs.auto_refresh_on_power);
            prefs.ac_rule.refresh_hz = Some(prefs.ac_refresh_hz);
            prefs.dc_rule.refresh_hz = Some(prefs.dc_refresh_hz);
        }
        prefs
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_prefs_deserializes_legacy_json_with_defaults() {
        let legacy = r#"{"theme":"light","minimize_to_tray":false,"last_tab":"fan_curve"}"#;
        let prefs: UiPrefs = serde_json::from_str(legacy).unwrap();
        assert_eq!(prefs.skin, UiSkin::Obsidian);
        assert_eq!(prefs.ambient_glow, 35);
        assert_eq!(prefs.theme, UiThemeMode::Light);
        assert!(!prefs.minimize_to_tray);
        assert_eq!(prefs.last_tab, NavTab::Performance);
        assert!(!prefs.auto_refresh_on_power);
        assert_eq!(prefs.ac_refresh_hz, 240);
        assert_eq!(prefs.dc_refresh_hz, 60);
        assert!(!prefs.sync_refresh_with_mode);
        assert!(!prefs.geek_mode);
        assert!(prefs.osd_enabled);
        assert!(prefs.quick_unlock_mode);
        assert_eq!(prefs.saved_battery_mode, None);
        assert!(prefs.auto_restore_battery_mode);
    }

    #[test]
    fn ui_prefs_round_trips_saved_battery_mode() {
        let mut prefs = UiPrefs::default();
        prefs.saved_battery_mode = Some(BatteryMode::Low);
        prefs.auto_restore_battery_mode = false;
        prefs.power_auto_enabled = Some(true);
        prefs.sync_win_power_with_mode = true;
        prefs.ac_rule.perf_mode = Some(PerfMode::Turbo);
        prefs.dc_rule.cpu_boost = Some(CpuBoostMode::Disabled);
        let json = serde_json::to_string(&prefs).unwrap();
        let parsed: UiPrefs = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.saved_battery_mode, Some(BatteryMode::Low));
        assert!(!parsed.auto_restore_battery_mode);
        assert!(parsed.effective_power_auto_enabled());
        assert!(parsed.sync_win_power_with_mode);
        assert_eq!(parsed.ac_rule.perf_mode, Some(PerfMode::Turbo));
        assert_eq!(parsed.dc_rule.cpu_boost, Some(CpuBoostMode::Disabled));
    }

    #[test]
    fn power_scene_rule_defaults_and_legacy_migration() {
        let legacy = r#"{"auto_refresh_on_power":true,"ac_refresh_hz":120,"dc_refresh_hz":60}"#;
        let prefs: UiPrefs = serde_json::from_str(legacy).unwrap();
        assert!(prefs.effective_power_auto_enabled());
        assert!(!prefs.sync_win_power_with_mode);
        assert_eq!(prefs.ac_rule, PowerSceneRule::default_ac());
        assert_eq!(prefs.dc_rule, PowerSceneRule::default_dc());
    }

    #[test]
    fn obsidian_default_and_ambient_glow_normalization() {
        assert_eq!(UiSkin::default(), UiSkin::Obsidian);
        assert_eq!(default_ambient_glow(), 35);
        assert_eq!(normalize_ambient_glow(0), 0);
        assert_eq!(normalize_ambient_glow(12), 0);
        assert_eq!(normalize_ambient_glow(35), 35);
        assert_eq!(normalize_ambient_glow(50), 35);
        assert_eq!(normalize_ambient_glow(70), 70);
        assert_eq!(normalize_ambient_glow(90), 100);
        assert_eq!(normalize_ambient_glow(255), 100);

        for skin in UiSkin::ALL {
            assert_eq!(UiSkin::from_index(skin.index()), skin);
            let json = serde_json::to_string(&skin).unwrap();
            let parsed: UiSkin = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, skin);
            for mode in [UiThemeMode::Dark, UiThemeMode::Light] {
                for glow in AMBIENT_GLOW_LEVELS {
                    let p = Palette::for_skin_glow(skin, mode, glow);
                    assert_eq!(p.ambient_glow, glow);
                    assert_eq!(p.is_dark, mode.is_dark());
                    assert!((p.glow_factor - (glow as f32 / 100.0)).abs() < f32::EPSILON);
                }
            }
        }
    }
}
