//! 系统托盘驻留与右键菜单（`tray-icon 0.28.0`，纯代码生成 32×32 RGBA 图标）。

use hw_core::registers::PerfMode;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    SetMode(PerfMode),
    SetRefreshRate(u32),
    ToggleFanBoost,
    RelockReadOnly,
    Quit,
}

pub struct TrayController {
    icon: TrayIcon,
    id_show: MenuId,
    id_office: MenuId,
    id_gaming: MenuId,
    id_turbo: MenuId,
    id_hz_60: MenuId,
    id_hz_120: MenuId,
    id_hz_240: MenuId,
    id_boost: MenuId,
    id_relock: MenuId,
    id_quit: MenuId,
    item_office: MenuItem,
    item_gaming: MenuItem,
    item_turbo: MenuItem,
    item_hz_60: CheckMenuItem,
    item_hz_120: CheckMenuItem,
    item_hz_240: CheckMenuItem,
    item_boost: CheckMenuItem,
    item_relock: MenuItem,
}

impl TrayController {
    pub fn install() -> anyhow::Result<Self> {
        let menu = Menu::new();
        let item_show = MenuItem::new("显示主窗口", true, None);
        let item_office = MenuItem::new("安静 (Office)", false, None);
        let item_gaming = MenuItem::new("均衡 (Gaming)", false, None);
        let item_turbo = MenuItem::new("狂暴 (Turbo)", false, None);
        let mode_menu = Submenu::with_items(
            "性能模式",
            true,
            &[&item_office, &item_gaming, &item_turbo],
        )?;
        let item_hz_60 = CheckMenuItem::new("60 Hz (省电)", true, false, None);
        let item_hz_120 = CheckMenuItem::new("120 Hz (均衡)", true, false, None);
        let item_hz_240 = CheckMenuItem::new("240 Hz (流畅)", true, false, None);
        let hz_menu = Submenu::with_items(
            "刷新率",
            true,
            &[&item_hz_60, &item_hz_120, &item_hz_240],
        )?;
        let item_boost = CheckMenuItem::new("一键强冷", false, false, None);
        let item_relock = MenuItem::new("重新锁定只读", false, None);
        let item_quit = MenuItem::new("退出程序", true, None);

        menu.append(&item_show)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&mode_menu)?;
        menu.append(&hz_menu)?;
        menu.append(&item_boost)?;
        menu.append(&item_relock)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&item_quit)?;

        let rgba = build_tray_rgba_icon();
        let icon = Icon::from_rgba(rgba, 32, 32)?;
        let tray = TrayIconBuilder::new()
            .with_tooltip("GM5HG0A Control | 初始化中...")
            .with_menu(Box::new(menu))
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()?;

        Ok(Self {
            icon: tray,
            id_show: item_show.id().clone(),
            id_office: item_office.id().clone(),
            id_gaming: item_gaming.id().clone(),
            id_turbo: item_turbo.id().clone(),
            id_hz_60: item_hz_60.id().clone(),
            id_hz_120: item_hz_120.id().clone(),
            id_hz_240: item_hz_240.id().clone(),
            id_boost: item_boost.id().clone(),
            id_relock: item_relock.id().clone(),
            id_quit: item_quit.id().clone(),
            item_office,
            item_gaming,
            item_turbo,
            item_hz_60,
            item_hz_120,
            item_hz_240,
            item_boost,
            item_relock,
        })
    }

    /// 非阻塞消费托盘点击与右键菜单事件。
    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = ev
            {
                actions.push(TrayAction::ShowWindow);
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            let id = ev.id;
            if id == self.id_show {
                actions.push(TrayAction::ShowWindow);
            } else if id == self.id_office {
                actions.push(TrayAction::SetMode(PerfMode::Office));
            } else if id == self.id_gaming {
                actions.push(TrayAction::SetMode(PerfMode::Gaming));
            } else if id == self.id_turbo {
                actions.push(TrayAction::SetMode(PerfMode::Turbo));
            } else if id == self.id_hz_60 {
                actions.push(TrayAction::SetRefreshRate(60));
            } else if id == self.id_hz_120 {
                actions.push(TrayAction::SetRefreshRate(120));
            } else if id == self.id_hz_240 {
                actions.push(TrayAction::SetRefreshRate(240));
            } else if id == self.id_boost {
                actions.push(TrayAction::ToggleFanBoost);
            } else if id == self.id_relock {
                actions.push(TrayAction::RelockReadOnly);
            } else if id == self.id_quit {
                actions.push(TrayAction::Quit);
            }
        }
        actions
    }

    /// 同步菜单启用状态、强冷勾选、刷新率勾选与悬停 Tooltip。
    pub fn sync_state(
        &self,
        can_write: bool,
        read_only: bool,
        fan_boost: bool,
        current_hz: u32,
        supported_hz: &[u32],
        tooltip: &str,
    ) {
        self.item_office.set_enabled(can_write);
        self.item_gaming.set_enabled(can_write);
        self.item_turbo.set_enabled(can_write);
        self.item_hz_60.set_enabled(supported_hz.contains(&60));
        self.item_hz_60.set_checked(current_hz == 60);
        self.item_hz_120.set_enabled(supported_hz.contains(&120));
        self.item_hz_120.set_checked(current_hz == 120);
        self.item_hz_240.set_enabled(supported_hz.contains(&240));
        self.item_hz_240.set_checked(current_hz == 240);
        self.item_boost.set_enabled(can_write);
        self.item_boost.set_checked(fan_boost);
        self.item_relock.set_enabled(!read_only);
        let _ = self.icon.set_tooltip(Some(tooltip));
    }
}

/// 纯代码生成 32×32 高对比度实底芯片图标（匹配 `assets/logo.svg`，零外部路径依赖）。
fn build_tray_rgba_icon() -> Vec<u8> {
    let w = 32usize;
    let h = 32usize;
    let mut buf = vec![0u8; w * h * 4];

    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) * 4;
            // 圆角外框判断 (rx = 6)
            let dx = x.max(6).min(w - 7) as i32 - x as i32;
            let dy = y.max(6).min(h - 7) as i32 - y as i32;
            let corner_dist = dx * dx + dy * dy;
            if corner_dist > 36 {
                continue;
            }

            // 渐变底色 (#0f172a -> #1e293b)
            let t = ((x + y) as f32) / ((w + h) as f32);
            let mut r = (15.0 + 15.0 * t) as u8;
            let mut g = (23.0 + 18.0 * t) as u8;
            let mut b = (42.0 + 17.0 * t) as u8;
            let a = 255u8;

            // 外边框高亮 (#38bdf8)
            let on_edge = x <= 1 || x >= w - 2 || y <= 1 || y >= h - 2 || corner_dist >= 20;
            if on_edge {
                r = 0x38;
                g = 0xBD;
                b = 0xF8;
            }

            // 芯片引脚（上下左右白色高对比度）
            let pin_x = (11..=13).contains(&x) || (18..=20).contains(&x);
            let pin_y = (11..=13).contains(&y) || (18..=20).contains(&y);
            if (pin_x && ((4..=7).contains(&y) || (24..=27).contains(&y)))
                || (pin_y && ((4..=7).contains(&x) || (24..=27).contains(&x)))
            {
                r = 0xF8;
                g = 0xFA;
                b = 0xFC;
            }

            // 内框 (#38bdf8)
            let in_outer_box = (8..=23).contains(&x) && (8..=23).contains(&y);
            let in_outer_hole = (10..=21).contains(&x) && (10..=21).contains(&y);
            if in_outer_box && !in_outer_hole {
                r = 0x38;
                g = 0xBD;
                b = 0xF8;
            }

            // 核心实块 (#38bdf8)
            if (13..=18).contains(&x) && (13..=18).contains(&y) {
                r = 0x38;
                g = 0xBD;
                b = 0xF8;
            }

            buf[idx] = r;
            buf[idx + 1] = g;
            buf[idx + 2] = b;
            buf[idx + 3] = a;
        }
    }
    buf
}
