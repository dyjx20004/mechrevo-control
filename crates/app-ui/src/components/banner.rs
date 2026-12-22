//! 顶部优先级状态横幅：离线/驱动异常/机型不符 > OEM 冲突 > 硬只读/软只读提示。

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Icon, IconName, Sizable as _};

use crate::state::AppStore;
use crate::theme::Palette;

pub enum BannerAction {
    OpenWriteLock,
    Retry,
}

pub fn render_banner<F>(
    store: &AppStore,
    palette: &Palette,
    on_action: F,
) -> Option<AnyElement>
where
    F: Fn(BannerAction, &mut App) + 'static,
{
    let (icon, title, detail, accent, soft, action_label, action_kind) =
        if let Some(err) = &store.offline_error {
            (
                IconName::CircleX,
                "硬件通道离线或读取失败",
                err.clone(),
                palette.danger,
                palette.danger_soft,
                Some("重新连接"),
                Some(BannerAction::Retry),
            )
        } else if let Some(health) = &store.health {
            if !health.driver_ok {
                (
                    IconName::CircleAlert,
                    "ACPIDriver 驱动未连接",
                    health
                        .error
                        .clone()
                        .unwrap_or_else(|| "无法打开 \\\\.\\ACPIDriver，请确认驱动状态或使用 --mock 预览。".to_string()),
                    palette.danger,
                    palette.danger_soft,
                    Some("重试连接"),
                    Some(BannerAction::Retry),
                )
            } else if health.project_id != Some(0x19) {
                let pid = health
                    .project_id
                    .map(|v| format!("0x{v:02X}"))
                    .unwrap_or_else(|| "未知".to_string());
                (
                    IconName::TriangleAlert,
                    "机型标识不匹配，写入已永久锁定",
                    format!("检测到 ProjectID={pid}，本工具仅针对机械革命翼龙 15 Pro (GM5HG0A / 0x19) 核实。"),
                    palette.danger,
                    palette.danger_soft,
                    None,
                    None,
                )
            } else if !health.conflicts.is_empty() {
                (
                    IconName::TriangleAlert,
                    "检测到原厂控制进程冲突",
                    format!(
                        "正在运行: {}。为避免抢写 EC，所有写入操作已被护栏拦截，请先退出原厂控制台。",
                        health.conflicts.join(", ")
                    ),
                    palette.warning,
                    palette.warning_soft,
                    Some("重新检测"),
                    Some(BannerAction::Retry),
                )
            } else if !health.write_capable {
                (
                    IconName::Info,
                    "当前处于硬只读安全模式",
                    "底层总线在 IOCTL 前拦截全部写入，零风险监控实时遥测。如需实机控制，请使用 --allow-write 参数重启。".to_string(),
                    palette.accent,
                    palette.accent_soft,
                    Some("查看说明"),
                    Some(BannerAction::OpenWriteLock),
                )
            } else if health.read_only {
                (
                    IconName::Info,
                    "软件写入锁保护中",
                    "当前已阻止全部 EC 写入操作；如需切换性能模式、强冷或自定义风扇曲线，请先显式输入口令解锁。".to_string(),
                    palette.accent,
                    palette.accent_soft,
                    Some("解锁写入"),
                    Some(BannerAction::OpenWriteLock),
                )
            } else {
                return None;
            }
        } else {
            return None;
        };

    let mut row = div()
        .w_full()
        .px(px(16.))
        .py(px(11.))
        .rounded(px(12.))
        .bg(soft)
        .border_1()
        .border_color(accent.opacity(0.35))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .gap(px(10.))
                .min_w_0()
                .child(Icon::new(icon).size(px(18.)).text_color(accent).flex_shrink_0())
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .flex_col()
                        .gap(px(2.))
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(palette.fg_muted)
                                .child(detail),
                        ),
                ),
        );

    if let (Some(label), Some(kind)) = (action_label, action_kind) {
        row = row.child(
            Button::new("banner-action")
                .small()
                .secondary()
                .label(label)
                .on_click(move |_, _, cx| match kind {
                    BannerAction::OpenWriteLock => on_action(BannerAction::OpenWriteLock, cx),
                    BannerAction::Retry => on_action(BannerAction::Retry, cx),
                }),
        );
    }

    Some(row.into_any_element())
}
