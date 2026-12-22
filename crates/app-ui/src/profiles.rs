//! 多套自定义场景方案（Profiles）持久化至 `%APPDATA%\mechrevo-control\profiles.json`。

use std::fs;
use std::path::PathBuf;

use hw_core::registers::{
    DualFanTable, PerfMode, PowerLimits, PresetMode, default_fan_table,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UserProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub mode: PerfMode,
    pub power_limits: Option<PowerLimits>,
    pub fan_boost: bool,
    pub refresh_hz: Option<u32>,
    pub apply_fan_curve: bool,
    pub fan_table: Option<DualFanTable>,
}

impl UserProfile {
    pub fn is_builtin(&self) -> bool {
        matches!(
            self.id.as_str(),
            "silent-battery" | "balanced-gaming" | "custom-cool"
        )
    }
}

/// 内置 3 套即用默认场景方案。
pub fn default_profiles() -> Vec<UserProfile> {
    vec![
        UserProfile {
            id: "silent-battery".to_string(),
            name: "静音续航".to_string(),
            description: "离电办公与影音低噪方案，自动切换 60 Hz 省电刷新率".to_string(),
            mode: PerfMode::Office,
            power_limits: None,
            fan_boost: false,
            refresh_hz: Some(60),
            apply_fan_curve: false,
            fan_table: None,
        },
        UserProfile {
            id: "balanced-gaming".to_string(),
            name: "均衡游戏".to_string(),
            description: "日常游戏与生产力甜点方案，兼顾温控与 240 Hz 流畅体验".to_string(),
            mode: PerfMode::Gaming,
            power_limits: None,
            fan_boost: false,
            refresh_hz: Some(240),
            apply_fan_curve: false,
            fan_table: None,
        },
        UserProfile {
            id: "custom-cool".to_string(),
            name: "自定义低温满血".to_string(),
            description: "Custom 65/75/95W 功耗墙 + 官方 Gaming 16 档风扇曲线 + 240 Hz".to_string(),
            mode: PerfMode::Custom,
            power_limits: Some(PowerLimits {
                pl1: 65,
                pl2: 75,
                pl4: 95,
            }),
            fan_boost: false,
            refresh_hz: Some(240),
            apply_fan_curve: true,
            fan_table: Some(default_fan_table(PresetMode::Gaming)),
        },
    ]
}

pub fn profiles_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)?;
    Some(base.join("mechrevo-control").join("profiles.json"))
}

pub fn load_profiles() -> Vec<UserProfile> {
    let Some(path) = profiles_path() else {
        return default_profiles();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return default_profiles();
    };
    match serde_json::from_str::<Vec<UserProfile>>(&raw) {
        Ok(list) if !list.is_empty() => list,
        _ => default_profiles(),
    }
}

pub fn save_profiles(profiles: &[UserProfile]) {
    let Some(path) = profiles_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(profiles) {
        let _ = fs::write(path, json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profiles_round_trip_json() {
        let list = default_profiles();
        assert_eq!(list.len(), 3);
        assert!(list[0].is_builtin());
        assert_eq!(list[2].mode, PerfMode::Custom);
        assert_eq!(
            list[2].power_limits,
            Some(PowerLimits {
                pl1: 65,
                pl2: 75,
                pl4: 95
            })
        );
        assert!(list[2].apply_fan_curve);

        let json = serde_json::to_string(&list).unwrap();
        let parsed: Vec<UserProfile> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, list);
    }
}
