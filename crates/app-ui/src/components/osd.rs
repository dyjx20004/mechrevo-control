//! 热键 OSD 轻提示浮层（窗口内居中半透明胶囊，1.8 秒自动消退）。

use std::time::{Duration, Instant};

use gpui::{AnyElement, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::Icon;
use gpui_kit_assets::IconName;
use hw_core::HotkeyEvent;

use crate::theme::Palette;

pub const OSD_TTL: Duration = Duration::from_millis(1800);

#[derive(Debug, Clone)]
pub struct OsdState {
    pub title: String,
    pub detail: String,
    pub icon: IconName,
    pub created_at: Instant,
}

impl OsdState {
    pub fn from_hotkey(ev: HotkeyEvent) -> Self {
        let (icon, title, detail) = match ev {
            HotkeyEvent::FanModeSwitch => (
                IconName::Gauge,
                "性能模式已切换".to_string(),
                "已触发 Fn+模式快捷键，正在同步最新状态".to_string(),
            ),
            HotkeyEvent::FanBoostUpdate => (
                IconName::Fan,
                "强冷风扇状态更新".to_string(),
                "已收到强冷快捷键事件".to_string(),
            ),
            HotkeyEvent::KeyboardLedLevel(lvl) => (
                IconName::Keyboard,
                format!("键盘背光 · {lvl} 档"),
                "已同步背光亮度按键事件".to_string(),
            ),
            HotkeyEvent::WinKeyLock(true) => (
                IconName::Lock,
                "Win 键已锁定".to_string(),
                "游戏防误触已开启".to_string(),
            ),
            HotkeyEvent::WinKeyLock(false) => (
                IconName::LockOpen,
                "Win 键已解锁".to_string(),
                "可正常呼出开始菜单".to_string(),
            ),
            HotkeyEvent::FnLockChange => (
                IconName::Keyboard,
                "Fn 锁状态变化".to_string(),
                "功能键模式已切换".to_string(),
            ),
            HotkeyEvent::Unknown(code) => (
                IconName::Info,
                "系统热键事件".to_string(),
                format!("事件码 0x{code:02X}"),
            ),
        };
        Self {
            title,
            detail,
            icon,
            created_at: Instant::now(),
        }
    }

    pub fn is_expired(&self) -> bool {
        self.created_at.elapsed() >= OSD_TTL
    }
}

pub fn render_osd(osd: Option<&OsdState>, enabled: bool, palette: &Palette) -> Option<AnyElement> {
    if !enabled {
        return None;
    }
    let state = osd?;
    if state.is_expired() {
        return None;
    }

    Some(
        div()
            .absolute()
            .top(px(76.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .px(px(18.))
                    .py(px(11.))
                    .rounded(px(999.))
                    .bg(palette.card.opacity(0.96))
                    .border_1()
                    .border_color(palette.accent_border)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .size(px(28.))
                            .rounded(px(999.))
                            .bg(palette.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(state.icon).size(px(15.)).text_color(palette.accent)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.fg)
                                    .child(state.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(palette.fg_muted)
                                    .child(state.detail.clone()),
                            ),
                    ),
            )
            .into_any_element(),
    )
}
