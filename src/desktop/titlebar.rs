use crate::{show_main, show_quick, style::*, windows};
use gpui_kit::{
    base::StyledExt,
    component::{Icon, IconName},
    prelude::FluentBuilder,
    *,
};
use std::sync::{Arc, LazyLock};

static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        include_bytes!("../../assets/dayplan.svg").to_vec(),
    ))
});

pub enum Bar {
    Main,
    Quick,
}

fn control(
    id: &'static str,
    label: &'static str,
    area: WindowControlArea,
    icon: IconName,
    width: Pixels,
) -> impl IntoElement {
    let close = matches!(area, WindowControlArea::Close);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .h_full()
        .w(width)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .window_control_area(area)
        .hover(move |s| {
            if close {
                s.bg(rgb(0xc42b36)).text_color(rgb(CARD))
            } else {
                s.bg(rgb(HOVER))
            }
        })
        .active(move |s| {
            if close {
                s.bg(rgb(ERROR)).text_color(rgb(CARD))
            } else {
                s.bg(rgb(ACCENT))
            }
        })
        .child(Icon::new(icon).size(px(16.)))
}

pub fn titlebar(kind: Bar, window: &Window) -> impl IntoElement + use<> {
    let quick = matches!(kind, Bar::Quick);
    let width = px(if quick { 34. } else { 46. });
    let maximize = if window.is_maximized() {
        IconName::WindowRestore
    } else {
        IconName::WindowMaximize
    };
    // Keep app actions outside the native caption hitbox so they receive clicks.
    div()
        .flex()
        .items_center()
        .h(px(if quick { 40. } else { 48. }))
        .flex_shrink_0()
        .bg(rgb(CARD))
        .border_b_1()
        .border_color(rgb(LINE))
        .child(
            div()
                .id("caption")
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .pl_4()
                .items_center()
                .gap_2()
                .window_control_area(WindowControlArea::Drag)
                .child(
                    img(LOGO.clone())
                        .size(px(if quick { 21. } else { 26. }))
                        .flex_shrink_0(),
                )
                .child(div().font_semibold().child(if quick {
                    "快捷计划"
                } else {
                    "日程簿"
                }))
                .when(!quick, |row| {
                    row.child(div().text_sm().text_color(rgb(MUTED)).child("Dayplan"))
                }),
        )
        .child(div().flex().items_center().pr_2().child(if quick {
            icon_button("open-main", IconName::ExternalLink, "打开主窗口").on_click(
                |_, window, cx| {
                    window.remove_window();
                    show_main(cx);
                },
            )
        } else {
            subtle("quick-window", "快捷计划")
                .icon(IconName::PanelRightOpen)
                .tooltip(windows::HOTKEY)
                .on_click(|_, _, cx| show_quick(cx))
        }))
        .child(div().h(px(18.)).w(px(1.)).bg(rgb(LINE)))
        .child(control(
            "minimize",
            "最小化",
            WindowControlArea::Min,
            IconName::WindowMinimize,
            width,
        ))
        .child(control(
            "maximize",
            if window.is_maximized() {
                "还原"
            } else {
                "最大化"
            },
            WindowControlArea::Max,
            maximize,
            width,
        ))
        .child(control(
            "close",
            "关闭",
            WindowControlArea::Close,
            IconName::WindowClose,
            width,
        ))
}
