//! 主题 Token 与 UI 偏好持久化（100% 对齐 `DESIGN.md`）。

use std::fs;
use std::path::PathBuf;

use gpui::{App, Hsla, rgb, rgba};
use gpui_component::{Theme, ThemeMode};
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

/// 严格对齐 `DESIGN.md` 的核心色板 Token。
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Hsla,
    pub surface: Hsla,
    pub card: Hsla,
    pub card_hover: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub fg: Hsla,
    pub fg_muted: Hsla,
    pub fg_subtle: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub accent_border: Hsla,
    pub success: Hsla,
    pub success_soft: Hsla,
    pub warning: Hsla,
    pub warning_soft: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub violet: Hsla,
    pub danger_zone_fill: Hsla,
    pub backdrop: Hsla,
}

impl Palette {
    pub fn for_mode(mode: UiThemeMode) -> Self {
        match mode {
            UiThemeMode::Dark => Self {
                bg: rgb(0x09090B).into(),
                surface: rgb(0x0C0C0F).into(),
                card: rgb(0x111114).into(),
                card_hover: rgb(0x18181B).into(),
                border: rgb(0x27272A).into(),
                border_strong: rgb(0x3F3F46).into(),
                fg: rgb(0xFAFAFA).into(),
                fg_muted: rgb(0xA1A1AA).into(),
                fg_subtle: rgb(0x71717A).into(),
                accent: rgb(0x38BDF8).into(),
                accent_soft: rgba(0x38BDF81C).into(),
                accent_border: rgba(0x38BDF855).into(),
                success: rgb(0x10B981).into(),
                success_soft: rgba(0x10B9811F).into(),
                warning: rgb(0xF59E0B).into(),
                warning_soft: rgba(0xF59E0B1F).into(),
                danger: rgb(0xEF4444).into(),
                danger_soft: rgba(0xEF44441F).into(),
                violet: rgb(0xA78BFA).into(),
                danger_zone_fill: rgba(0xEF444424).into(),
                backdrop: rgba(0x000000A6).into(),
            },
            UiThemeMode::Light => Self {
                bg: rgb(0xF8F9FA).into(),
                surface: rgb(0xFFFFFF).into(),
                card: rgb(0xFFFFFF).into(),
                card_hover: rgb(0xF4F4F5).into(),
                border: rgb(0xE4E4E7).into(),
                border_strong: rgb(0xD4D4D8).into(),
                fg: rgb(0x09090B).into(),
                fg_muted: rgb(0x52525B).into(),
                fg_subtle: rgb(0x71717A).into(),
                accent: rgb(0x0284C7).into(),
                accent_soft: rgba(0x0284C717).into(),
                accent_border: rgba(0x0284C755).into(),
                success: rgb(0x059669).into(),
                success_soft: rgba(0x0596691A).into(),
                warning: rgb(0xD97706).into(),
                warning_soft: rgba(0xD977061A).into(),
                danger: rgb(0xDC2626).into(),
                danger_soft: rgba(0xDC26261A).into(),
                violet: rgb(0x7C3AED).into(),
                danger_zone_fill: rgba(0xEF444424).into(),
                backdrop: rgba(0x00000080).into(),
            },
        }
    }
}

/// 将选定主题与字体同步至 `gpui-component` 全局主题。
pub fn apply_to_gpui(mode: UiThemeMode, cx: &mut App) {
    let target = match mode {
        UiThemeMode::Dark => ThemeMode::Dark,
        UiThemeMode::Light => ThemeMode::Light,
    };
    Theme::change(target, None, cx);
    let p = Palette::for_mode(mode);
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
            rgb(0x09090B).into()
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
}
