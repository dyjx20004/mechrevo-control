//! 多皮肤主题 Token 系统、模式氛围色与 UI 偏好持久化。
//!
//! 内置 3 套视觉皮肤：`IceBlade`（冰刃电竞）、`CyberGlass`（赛博玻璃）、`MechaHud`（硬核机甲 HUD），
//! 均完整支持 Dark / Light 双色系并实时热切换。

use std::fs;
use std::path::PathBuf;

use gpui::{App, BoxShadow, Hsla, linear_color_stop, linear_gradient, point, px, rgb, rgba};
use gpui_component::{Theme, ThemeMode};
use hw_core::registers::PerfMode;
use serde::{Deserialize, Serialize};

use crate::state::NavTab;

pub const UI_FONT_FAMILY: &str = "Microsoft YaHei UI";
pub const MONO_FONT_FAMILY: &str = "Cascadia Code";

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
    IceBlade,
    CyberGlass,
    MechaHud,
}

impl UiSkin {
    pub const ALL: [UiSkin; 3] = [Self::IceBlade, Self::CyberGlass, Self::MechaHud];

    pub const fn label(self) -> &'static str {
        match self {
            Self::IceBlade => "冰刃仪表",
            Self::CyberGlass => "赛博玻璃",
            Self::MechaHud => "机甲 HUD",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::IceBlade => "跑车 240° 矢量弧形仪表舱 · 冷金属蓝灰",
            Self::CyberGlass => "极光双色渐变玻璃卡 · 霓虹微光折线",
            Self::MechaHud => "战术 L 型角标 · 分段式彩色 LED 电平格",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::IceBlade => Self::CyberGlass,
            Self::CyberGlass => Self::MechaHud,
            Self::MechaHud => Self::IceBlade,
        }
    }
}

/// 皮肤 × 深浅色完整色板 Token。
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub skin: UiSkin,
    pub is_dark: bool,
    pub bg: Hsla,
    pub surface: Hsla,
    pub card: Hsla,
    pub card_top: Hsla,
    pub card_bottom: Hsla,
    pub card_hover: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub fg: Hsla,
    pub fg_muted: Hsla,
    pub fg_subtle: Hsla,
    pub accent: Hsla,
    pub accent_secondary: Hsla,
    pub accent_soft: Hsla,
    pub accent_border: Hsla,
    pub success: Hsla,
    pub success_soft: Hsla,
    pub warning: Hsla,
    pub warning_soft: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub turbo: Hsla,
    pub violet: Hsla,
    #[allow(dead_code)]
    pub glow: Hsla,
    pub danger_zone_fill: Hsla,
    pub backdrop: Hsla,
    pub card_radius: f32,
}

impl Palette {
    #[allow(dead_code)]
    pub fn for_mode(mode: UiThemeMode) -> Self {
        Self::for_skin(UiSkin::IceBlade, mode)
    }

    pub fn for_skin(skin: UiSkin, mode: UiThemeMode) -> Self {
        let is_dark = mode.is_dark();
        match (skin, is_dark) {
            // 方案 A：冰刃电竞 · 跑车仪表舱
            (UiSkin::IceBlade, true) => Self {
                skin,
                is_dark,
                bg: rgb(0x070A0F).into(),
                surface: rgb(0x0A0F17).into(),
                card: rgb(0x0E141D).into(),
                card_top: rgb(0x111926).into(),
                card_bottom: rgb(0x0B0F17).into(),
                card_hover: rgb(0x16202F).into(),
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
                glow: rgba(0x38BDF838).into(),
                danger_zone_fill: rgba(0xEF444424).into(),
                backdrop: rgba(0x020617B8).into(),
                card_radius: 14.0,
            },
            (UiSkin::IceBlade, false) => Self {
                skin,
                is_dark,
                bg: rgb(0xF1F5F9).into(),
                surface: rgb(0xF8FAFC).into(),
                card: rgb(0xFFFFFF).into(),
                card_top: rgb(0xFFFFFF).into(),
                card_bottom: rgb(0xF4F7FB).into(),
                card_hover: rgb(0xE8EEF5).into(),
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
                glow: rgba(0x0284C726).into(),
                danger_zone_fill: rgba(0xEF444422).into(),
                backdrop: rgba(0x0F172A75).into(),
                card_radius: 14.0,
            },

            // 方案 B：赛博玻璃 · 极光流光
            (UiSkin::CyberGlass, true) => Self {
                skin,
                is_dark,
                bg: rgb(0x070712).into(),
                surface: rgb(0x0B0B1A).into(),
                card: rgb(0x111226).into(),
                card_top: rgb(0x161732).into(),
                card_bottom: rgb(0x0C0D1C).into(),
                card_hover: rgb(0x1D1E3E).into(),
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
                glow: rgba(0xA855F740).into(),
                danger_zone_fill: rgba(0xFB718526).into(),
                backdrop: rgba(0x05040FC2).into(),
                card_radius: 16.0,
            },
            (UiSkin::CyberGlass, false) => Self {
                skin,
                is_dark,
                bg: rgb(0xF3F2FA).into(),
                surface: rgb(0xF9F8FE).into(),
                card: rgb(0xFFFFFF).into(),
                card_top: rgb(0xFFFFFF).into(),
                card_bottom: rgb(0xF5F3FF).into(),
                card_hover: rgb(0xECE8FD).into(),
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
                glow: rgba(0x9333EA28).into(),
                danger_zone_fill: rgba(0xE11D4822).into(),
                backdrop: rgba(0x1E1B4B6E).into(),
                card_radius: 16.0,
            },

            // 方案 C：硬核机甲 · 战机 HUD
            (UiSkin::MechaHud, true) => Self {
                skin,
                is_dark,
                bg: rgb(0x06090B).into(),
                surface: rgb(0x080D10).into(),
                card: rgb(0x0C1216).into(),
                card_top: rgb(0x10181D).into(),
                card_bottom: rgb(0x090E11).into(),
                card_hover: rgb(0x142026).into(),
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
                glow: rgba(0x00E5FF38).into(),
                danger_zone_fill: rgba(0xFF3B3028).into(),
                backdrop: rgba(0x020405C2).into(),
                card_radius: 6.0,
            },
            (UiSkin::MechaHud, false) => Self {
                skin,
                is_dark,
                bg: rgb(0xEEF3F5).into(),
                surface: rgb(0xF6F9FA).into(),
                card: rgb(0xFFFFFF).into(),
                card_top: rgb(0xFFFFFF).into(),
                card_bottom: rgb(0xF1F6F8).into(),
                card_hover: rgb(0xE2ECEF).into(),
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
                glow: rgba(0x008FA326).into(),
                danger_zone_fill: rgba(0xDC262622).into(),
                backdrop: rgba(0x0B1E2470).into(),
                card_radius: 6.0,
            },
        }
    }

    pub fn card_gradient(&self) -> gpui::Background {
        let angle = match self.skin {
            UiSkin::IceBlade => 165.0,
            UiSkin::CyberGlass => 140.0,
            UiSkin::MechaHud => 180.0,
        };
        linear_gradient(
            angle,
            linear_color_stop(self.card_top, 0.0),
            linear_color_stop(self.card_bottom, 1.0),
        )
    }

    pub fn glow_shadow(&self, color: Hsla, blur: f32) -> BoxShadow {
        BoxShadow {
            color,
            offset: point(px(0.), px(0.)),
            blur_radius: px(blur),
            spread_radius: px(0.),
            inset: false,
        }
    }
}

/// 根据当前性能模式与强冷状态返回皮肤协调的氛围色。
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

/// 将选定皮肤、深浅主题与字体同步至 `gpui-component` 全局主题。
pub fn apply_to_gpui(skin: UiSkin, mode: UiThemeMode, cx: &mut App) {
    let target = match mode {
        UiThemeMode::Dark => ThemeMode::Dark,
        UiThemeMode::Light => ThemeMode::Light,
    };
    Theme::change(target, None, cx);
    let p = Palette::for_skin(skin, mode);
    Theme::update(cx, |theme| {
        theme.font_family = UI_FONT_FAMILY.into();
        theme.mono_font_family = MONO_FONT_FAMILY.into();
        theme.colors.background = p.bg;
        theme.colors.foreground = p.fg;
        theme.colors.border = p.border;
        theme.colors.input = p.border;
        theme.colors.muted = p.card_hover;
        theme.colors.muted_foreground = p.fg_muted;
        theme.colors.popover = p.card;
        theme.colors.popover_foreground = p.fg;
        theme.colors.primary = p.accent;
        theme.colors.primary_foreground = if mode.is_dark() {
            rgb(0x070A0F).into()
        } else {
            rgb(0xFFFFFF).into()
        };
        theme.colors.secondary = p.card_hover;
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

/// 持久化至 `%APPDATA%\mechrevo-control\ui.json` 的用户界面偏好。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPrefs {
    pub skin: UiSkin,
    pub theme: UiThemeMode,
    pub minimize_to_tray: bool,
    pub last_tab: NavTab,
    pub auto_refresh_on_power: bool,
    pub ac_refresh_hz: u32,
    pub dc_refresh_hz: u32,
    pub sync_refresh_with_mode: bool,
    pub geek_mode: bool,
    pub osd_enabled: bool,
    pub quick_unlock_mode: bool,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            skin: UiSkin::IceBlade,
            theme: UiThemeMode::Dark,
            minimize_to_tray: true,
            last_tab: NavTab::Overview,
            auto_refresh_on_power: false,
            ac_refresh_hz: 240,
            dc_refresh_hz: 60,
            sync_refresh_with_mode: false,
            geek_mode: false,
            osd_enabled: true,
            quick_unlock_mode: true,
        }
    }
}

impl UiPrefs {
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
        serde_json::from_str(&content).unwrap_or_default()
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
        assert_eq!(prefs.skin, UiSkin::IceBlade);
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
    }

    #[test]
    fn all_skins_round_trip_and_build_palettes() {
        assert_eq!(UiSkin::IceBlade.next(), UiSkin::CyberGlass);
        assert_eq!(UiSkin::CyberGlass.next(), UiSkin::MechaHud);
        assert_eq!(UiSkin::MechaHud.next(), UiSkin::IceBlade);

        for skin in UiSkin::ALL {
            let json = serde_json::to_string(&skin).unwrap();
            let parsed: UiSkin = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, skin);

            for mode in [UiThemeMode::Dark, UiThemeMode::Light] {
                let p = Palette::for_skin(skin, mode);
                assert_eq!(p.skin, skin);
                assert_eq!(p.is_dark, mode.is_dark());
                assert!(p.card_radius > 0.0);
                let _ = mode_atmosphere_color(Some(PerfMode::Turbo), false, &p);
                let _ = mode_atmosphere_color(Some(PerfMode::Gaming), true, &p);
            }
        }
    }
}
