//! Obsidian Prism 4 维光学主题引擎：基础表面 × 工业强调色 × 全局圆角 × 环境光浓度。

use std::fs;
use std::path::PathBuf;

use gpui::{App, BoxShadow, Hsla, point, px, rgb, rgba};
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
    #[allow(dead_code)]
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

/// 保留旧版枚举定义以向后兼容 `ui.json` 与既有单测。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiSkin {
    #[default]
    IceBlade,
    CyberGlass,
    MechaHud,
}

/// 4 套烟熏光学基础表面。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiSurfaceTheme {
    #[default]
    Obsidian,
    WarmCharcoal,
    CrystalLight,
    AlabasterLight,
}

impl UiSurfaceTheme {
    pub const ALL: [UiSurfaceTheme; 4] = [
        Self::Obsidian,
        Self::WarmCharcoal,
        Self::CrystalLight,
        Self::AlabasterLight,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Obsidian => 0,
            Self::WarmCharcoal => 1,
            Self::CrystalLight => 2,
            Self::AlabasterLight => 3,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Obsidian,
            1 => Self::WarmCharcoal,
            2 => Self::CrystalLight,
            _ => Self::AlabasterLight,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Obsidian => "深空黑曜",
            Self::WarmCharcoal => "暖炭玄岩",
            Self::CrystalLight => "白昼冷晶",
            Self::AlabasterLight => "暖白画册",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Obsidian => "黑曜",
            Self::WarmCharcoal => "暖炭",
            Self::CrystalLight => "冷晶",
            Self::AlabasterLight => "暖白",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Obsidian => "深邃中性烟熏黑 · 专注低眩光控制",
            Self::WarmCharcoal => "微暖玄武岩灰 · 柔化夜间视觉疲劳",
            Self::CrystalLight => "清澈冷调白昼 · 高对比通透玻璃感",
            Self::AlabasterLight => "温和纸感暖白 · 柔和舒适日间读数",
        }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Obsidian | Self::WarmCharcoal)
    }

    pub const fn theme_mode(self) -> UiThemeMode {
        if self.is_dark() {
            UiThemeMode::Dark
        } else {
            UiThemeMode::Light
        }
    }

    pub const fn toggle_polarity(self) -> Self {
        if self.is_dark() {
            Self::CrystalLight
        } else {
            Self::Obsidian
        }
    }
}

/// 5 档工业强调色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiAccent {
    #[default]
    Cobalt,
    Iris,
    Amber,
    Emerald,
    Titanium,
}

impl UiAccent {
    pub const ALL: [UiAccent; 5] = [
        Self::Cobalt,
        Self::Iris,
        Self::Amber,
        Self::Emerald,
        Self::Titanium,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Cobalt => 0,
            Self::Iris => 1,
            Self::Amber => 2,
            Self::Emerald => 3,
            Self::Titanium => 4,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Cobalt,
            1 => Self::Iris,
            2 => Self::Amber,
            3 => Self::Emerald,
            _ => Self::Titanium,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cobalt => "钴蓝",
            Self::Iris => "鸢尾紫",
            Self::Amber => "琥珀金",
            Self::Emerald => "翡翠青",
            Self::Titanium => "纯银钛",
        }
    }

    pub fn color(self, is_dark: bool) -> Hsla {
        match (self, is_dark) {
            (Self::Cobalt, true) => rgb(0x38BDF8).into(),
            (Self::Cobalt, false) => rgb(0x0284C7).into(),
            (Self::Iris, true) => rgb(0xA78BFA).into(),
            (Self::Iris, false) => rgb(0x7C3AED).into(),
            (Self::Amber, true) => rgb(0xF59E0B).into(),
            (Self::Amber, false) => rgb(0xD97706).into(),
            (Self::Emerald, true) => rgb(0x10B981).into(),
            (Self::Emerald, false) => rgb(0x059669).into(),
            (Self::Titanium, true) => rgb(0xD4D4D8).into(),
            (Self::Titanium, false) => rgb(0x3F3F46).into(),
        }
    }
}

/// 3 档全局圆角。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiRadius {
    Sharp,
    #[default]
    Standard,
    Soft,
}

impl UiRadius {
    pub const ALL: [UiRadius; 3] = [Self::Sharp, Self::Standard, Self::Soft];

    pub const fn index(self) -> usize {
        match self {
            Self::Sharp => 0,
            Self::Standard => 1,
            Self::Soft => 2,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Sharp,
            1 => Self::Standard,
            _ => Self::Soft,
        }
    }

    pub const fn px_value(self) -> f32 {
        match self {
            Self::Sharp => 6.0,
            Self::Standard => 10.0,
            Self::Soft => 14.0,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sharp => "锐利 6px",
            Self::Standard => "标准 10px",
            Self::Soft => "柔和 14px",
        }
    }
}

/// 3 档环境光浓度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiGlowLevel {
    Silent,
    #[default]
    Subtle,
    Vivid,
}

impl UiGlowLevel {
    pub const ALL: [UiGlowLevel; 3] = [Self::Silent, Self::Subtle, Self::Vivid];

    pub const fn index(self) -> usize {
        match self {
            Self::Silent => 0,
            Self::Subtle => 1,
            Self::Vivid => 2,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Silent,
            1 => Self::Subtle,
            _ => Self::Vivid,
        }
    }

    pub const fn factor(self) -> f32 {
        match self {
            Self::Silent => 0.0,
            Self::Subtle => 0.55,
            Self::Vivid => 1.0,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Silent => "静默",
            Self::Subtle => "克制",
            Self::Vivid => "浓郁",
        }
    }
}

/// 4 维光学色板 Token。
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    #[allow(dead_code)]
    pub surface_theme: UiSurfaceTheme,
    #[allow(dead_code)]
    pub accent_kind: UiAccent,
    #[allow(dead_code)]
    pub radius_kind: UiRadius,
    #[allow(dead_code)]
    pub glow_level: UiGlowLevel,
    pub glow_factor: f32,
    pub is_dark: bool,
    pub bg: Hsla,
    pub surface: Hsla,
    pub surface_elevated: Hsla,
    pub card: Hsla,
    #[allow(dead_code)]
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
    pub danger_zone_fill: Hsla,
    pub backdrop: Hsla,
    pub card_radius: f32,
}

impl Palette {
    #[allow(dead_code)]
    pub fn for_mode(mode: UiThemeMode) -> Self {
        let surface = if mode.is_dark() {
            UiSurfaceTheme::Obsidian
        } else {
            UiSurfaceTheme::CrystalLight
        };
        Self::build(surface, UiAccent::Cobalt, UiRadius::Standard, UiGlowLevel::Subtle)
    }

    #[allow(dead_code)]
    pub fn for_skin(_skin: UiSkin, mode: UiThemeMode) -> Self {
        Self::for_mode(mode)
    }

    pub fn build(
        surface_theme: UiSurfaceTheme,
        accent_kind: UiAccent,
        radius_kind: UiRadius,
        glow_level: UiGlowLevel,
    ) -> Self {
        let is_dark = surface_theme.is_dark();
        let accent = accent_kind.color(is_dark);
        let accent_secondary = if accent_kind == UiAccent::Titanium {
            if is_dark {
                rgb(0xA1A1AA).into()
            } else {
                rgb(0x71717A).into()
            }
        } else if accent_kind == UiAccent::Iris {
            if is_dark {
                rgb(0x60A5FA).into()
            } else {
                rgb(0x2563EB).into()
            }
        } else if is_dark {
            rgb(0xA78BFA).into()
        } else {
            rgb(0x6366F1).into()
        };

        let (surface, bg, card, surface_elevated, card_hover, fg, fg_muted, fg_subtle, border, border_strong, backdrop) =
            match surface_theme {
                UiSurfaceTheme::Obsidian => (
                    rgb(0x09090B).into(),
                    rgb(0x0E0E11).into(),
                    rgb(0x131317).into(),
                    rgb(0x18181D).into(),
                    rgb(0x1F1F26).into(),
                    rgb(0xF4F4F5).into(),
                    rgb(0xA1A1AA).into(),
                    rgb(0x686870).into(),
                    rgba(0xFFFFFF12).into(),
                    rgba(0xFFFFFF24).into(),
                    rgba(0x050507C2).into(),
                ),
                UiSurfaceTheme::WarmCharcoal => (
                    rgb(0x10100F).into(),
                    rgb(0x141413).into(),
                    rgb(0x1A1A18).into(),
                    rgb(0x21211E).into(),
                    rgb(0x292925).into(),
                    rgb(0xF5F5F0).into(),
                    rgb(0xA8A69E).into(),
                    rgb(0x706E67).into(),
                    rgba(0xFFFDF512).into(),
                    rgba(0xFFFDF524).into(),
                    rgba(0x090908C2).into(),
                ),
                UiSurfaceTheme::CrystalLight => (
                    rgb(0xE8EEF6).into(),
                    rgb(0xF4F7FB).into(),
                    rgb(0xFFFFFF).into(),
                    rgb(0xEEF3F9).into(),
                    rgb(0xE2E9F2).into(),
                    rgb(0x0F172A).into(),
                    rgb(0x475569).into(),
                    rgb(0x64748B).into(),
                    rgba(0x0F172A14).into(),
                    rgba(0x0F172A29).into(),
                    rgba(0x0F172A6E).into(),
                ),
                UiSurfaceTheme::AlabasterLight => (
                    rgb(0xEBE6DC).into(),
                    rgb(0xF6F4EE).into(),
                    rgb(0xFCFBF7).into(),
                    rgb(0xF1EDE4).into(),
                    rgb(0xE6E0D5).into(),
                    rgb(0x1C1917).into(),
                    rgb(0x57534E).into(),
                    rgb(0x78716C).into(),
                    rgba(0x1C191714).into(),
                    rgba(0x1C191729).into(),
                    rgba(0x1C19176E).into(),
                ),
            };

        let (success, warning, danger, turbo, violet) = if is_dark {
            (
                rgb(0x10B981).into(),
                rgb(0xF59E0B).into(),
                rgb(0xEF4444).into(),
                rgb(0xF97316).into(),
                rgb(0xA78BFA).into(),
            )
        } else {
            (
                rgb(0x059669).into(),
                rgb(0xD97706).into(),
                rgb(0xDC2626).into(),
                rgb(0xEA580C).into(),
                rgb(0x7C3AED).into(),
            )
        };

        Self {
            surface_theme,
            accent_kind,
            radius_kind,
            glow_level,
            glow_factor: glow_level.factor(),
            is_dark,
            bg,
            surface,
            surface_elevated,
            card,
            card_bottom: card,
            card_hover,
            border,
            border_strong,
            fg,
            fg_muted,
            fg_subtle,
            accent,
            accent_secondary,
            accent_soft: accent.opacity(if is_dark { 0.12 } else { 0.10 }),
            accent_border: accent.opacity(if is_dark { 0.42 } else { 0.36 }),
            success,
            success_soft: success.opacity(if is_dark { 0.14 } else { 0.11 }),
            warning,
            warning_soft: warning.opacity(if is_dark { 0.14 } else { 0.11 }),
            danger,
            danger_soft: danger.opacity(if is_dark { 0.14 } else { 0.11 }),
            turbo,
            violet,
            danger_zone_fill: rgba(0xEF444424).into(),
            backdrop,
            card_radius: radius_kind.px_value(),
        }
    }

    pub fn card_gradient(&self) -> gpui::Background {
        self.card.into()
    }

    pub fn glow_shadow(&self, color: Hsla, blur: f32) -> BoxShadow {
        let f = self.glow_factor;
        BoxShadow {
            color: color.opacity(color.a * f),
            offset: point(px(0.), px(0.)),
            blur_radius: px(blur * (0.4 + 0.6 * f)),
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

/// 将 4 维光学主题与字体同步至 `gpui-component` 全局主题。
pub fn apply_to_gpui(
    surface: UiSurfaceTheme,
    accent: UiAccent,
    radius: UiRadius,
    glow: UiGlowLevel,
    cx: &mut App,
) {
    let target = if surface.is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(target, None, cx);
    let p = Palette::build(surface, accent, radius, glow);
    let primary_fg = if surface.is_dark() {
        rgb(0x09090B).into()
    } else {
        rgb(0xFFFFFF).into()
    };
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
        theme.colors.primary = p.accent;
        theme.colors.primary_foreground = primary_fg;
        theme.colors.secondary = p.surface_elevated;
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
    pub surface_theme: UiSurfaceTheme,
    pub accent: UiAccent,
    pub radius: UiRadius,
    pub glow: UiGlowLevel,
    // 兼容旧版 ui.json 字段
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
            surface_theme: UiSurfaceTheme::Obsidian,
            accent: UiAccent::Cobalt,
            radius: UiRadius::Standard,
            glow: UiGlowLevel::Subtle,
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
        let mut prefs: Self = serde_json::from_str(&content).unwrap_or_default();
        // 旧版 ui.json 仅保存了 theme:"light"，未显式含 surface_theme 时自动映射至冷晶浅色。
        if !content.contains("\"surface_theme\"") && !prefs.theme.is_dark() {
            prefs.surface_theme = UiSurfaceTheme::CrystalLight;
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
        assert_eq!(prefs.surface_theme, UiSurfaceTheme::Obsidian);
        assert_eq!(prefs.accent, UiAccent::Cobalt);
        assert_eq!(prefs.radius, UiRadius::Standard);
        assert_eq!(prefs.glow, UiGlowLevel::Subtle);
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
    fn optical_theme_enums_round_trip_and_build_palettes() {
        let prefs = UiPrefs {
            surface_theme: UiSurfaceTheme::AlabasterLight,
            accent: UiAccent::Amber,
            radius: UiRadius::Soft,
            glow: UiGlowLevel::Vivid,
            ..UiPrefs::default()
        };
        let json = serde_json::to_string(&prefs).unwrap();
        let parsed: UiPrefs = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.surface_theme, UiSurfaceTheme::AlabasterLight);
        assert_eq!(parsed.accent, UiAccent::Amber);
        assert_eq!(parsed.radius, UiRadius::Soft);
        assert_eq!(parsed.glow, UiGlowLevel::Vivid);

        for surface in UiSurfaceTheme::ALL {
            assert_eq!(UiSurfaceTheme::from_index(surface.index()), surface);
            for accent in UiAccent::ALL {
                assert_eq!(UiAccent::from_index(accent.index()), accent);
                for radius in UiRadius::ALL {
                    assert_eq!(UiRadius::from_index(radius.index()), radius);
                    for glow in UiGlowLevel::ALL {
                        assert_eq!(UiGlowLevel::from_index(glow.index()), glow);
                        let p = Palette::build(surface, accent, radius, glow);
                        assert_eq!(p.is_dark, surface.is_dark());
                        assert!((p.card_radius - radius.px_value()).abs() < f32::EPSILON);
                        assert!((p.glow_factor - glow.factor()).abs() < f32::EPSILON);
                    }
                }
            }
        }
    }
}
