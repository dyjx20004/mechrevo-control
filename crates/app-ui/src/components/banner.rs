//! 顶部异常横幅：降噪后仅在真正异常时出现（离线/驱动异常/机型不符/原厂冲突）。

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;

use crate::state::AppStore;
use crate::theme::Palette;

pub enum BannerAction {
    Retry,
    KillConflicts,
}

pub fn render_banner<F>(
    store: &AppStore,
    palette: &Palette,
    on_action: F,
) -> Option<AnyElement>
where
    F: Fn(BannerAction, &mut App) + Clone + 'static,
{
    let mut show_kill_conflicts = false;
    let (icon, title, detail, accent, soft, action_label) = if let Some(err) = &store.offline_error
    {
        (
            IconName::CircleX,
            "硬件通道离线或读取失败",
            err.clone(),
            palette.danger,
            palette.danger_soft,
            Some("重试连接"),
        )
    } else if let Some(health) = &store.health {
        if !health.driver_ok {
            (
                IconName::CircleAlert,
                "ACPIDriver 驱动未连接",
                health
                    .error
                    .clone()
                    .unwrap_or_else(|| "无法打开硬件驱动，请确认驱动状态或使用 --mock 预览。".to_string()),
                palette.danger,
                palette.danger_soft,
                Some("重试连接"),
            )
        } else if health.project_id != Some(0x19) {
            let pid = health
                .project_id
                .map(|v| format!("0x{v:02X}"))
                .unwrap_or_else(|| "未知".to_string());
            (
                IconName::TriangleAlert,
                "机型标识不匹配，写入已永久锁定",
                format!("检测到标识 {pid}，本控制台仅适配机械革命翼龙 15 Pro (GM5HG0A)。"),
                palette.danger,
                palette.danger_soft,
                None,
            )
        } else if !health.conflicts.is_empty() {
            show_kill_conflicts = true;
            (
                IconName::TriangleAlert,
                "检测到原厂控制中心正在运行",
                format!(
                    "冲突进程: {}。为避免抢写 EC，硬件修改已被安全护栏拦截，请先退出原厂控制台。",
                    health.conflicts.join(", ")
                ),
                palette.warning,
                palette.warning_soft,
                Some("重新检测"),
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
        .py(px(10.))
        .rounded(px(12.))
        .bg(soft)
        .border_1()
        .border_color(accent.opacity(0.32))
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
                .child(Icon::new(icon).size(px(17.)).text_color(accent).flex_shrink_0())
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .flex_col()
                        .gap(px(1.))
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

    if show_kill_conflicts {
        let retry_cb = on_action.clone();
        let kill_cb = on_action;
        let killing = store.killing_conflicts;
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .flex_shrink_0()
                .child(
                    Button::new("banner-retry")
                        .small()
                        .secondary()
                        .label("重新检测")
                        .disabled(killing)
                        .on_click(move |_, _, cx| retry_cb(BannerAction::Retry, cx)),
                )
                .child(
                    Button::new("banner-kill-conflicts")
                        .small()
                        .danger()
                        .label(if killing {
                            "正在结束..."
                        } else {
                            "一键结束冲突"
                        })
                        .loading(killing)
                        .disabled(killing)
                        .on_click(move |_, _, cx| kill_cb(BannerAction::KillConflicts, cx)),
                ),
        );
    } else if let Some(label) = action_label {
        row = row.child(
            Button::new("banner-retry")
                .small()
                .secondary()
                .label(label)
                .on_click(move |_, _, cx| on_action(BannerAction::Retry, cx)),
        );
    }

    Some(row.into_any_element())
}
