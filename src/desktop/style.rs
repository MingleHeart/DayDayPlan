use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    component::{
        IconName, Sizable,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        tooltip::Tooltip,
    },
    *,
};

pub const PAPER: u32 = 0xf5f9f9;
pub const SIDEBAR: u32 = 0xf0f6f5;
pub const CARD: u32 = 0xffffff;
pub const INK: u32 = 0x172f35;
pub const MUTED: u32 = 0x50666c;
pub const LINE: u32 = 0xdbe7e5;
pub const FOREST: u32 = 0x096c64;
pub const ACCENT: u32 = 0xcceee7;
pub const HOVER: u32 = 0xe2efed;
pub const WARM: u32 = 0xffedd6;
pub const ERROR: u32 = 0xa53224;

pub fn action(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    Button::new(id)
        .label(label)
        .custom(
            ButtonCustomVariant::new(cx)
                .color(rgb(FOREST).into())
                .foreground(rgb(CARD).into())
                .hover(rgb(0x075e56).into())
                .active(rgb(0x124943).into()),
        )
        // GPUI Component blends the normal custom background with transparency.
        // Set the resting fill explicitly, leaving hover and pressed styles intact.
        .bg(rgb(FOREST))
        .text_color(rgb(CARD))
        .cursor_pointer()
        .flex_shrink_0()
}

pub fn subtle(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id)
        .label(label)
        .ghost()
        .small()
        .cursor_pointer()
}

pub fn icon_button(id: impl Into<ElementId>, icon: IconName, label: &'static str) -> Button {
    Button::new(id)
        .icon(icon)
        .ghost()
        .tooltip(label)
        .accessibility_label(label)
        .cursor_pointer()
        .w(px(32.))
        .h(px(32.))
        .flex_shrink_0()
}

pub fn check(id: impl Into<ElementId>, completed: bool, cx: &App) -> Button {
    let (label, bg, fg) = if completed {
        ("恢复为待办", FOREST, CARD)
    } else {
        ("标记完成", CARD, MUTED)
    };
    // A completion click can remove the whole row. Tie the tooltip to its element lifetime.
    let mut button = Button::new(id);
    button
        .interactivity()
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx));
    button
        .accessibility_label(label)
        .toggled(completed)
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(rgb(fg).into())
                .color(rgb(bg).into())
                .hover(rgb(if completed { 0x075e56 } else { HOVER }).into())
                .active(rgb(if completed { 0x124943 } else { ACCENT }).into()),
        )
        .bg(rgb(bg))
        .cursor_pointer()
        .flex_shrink_0()
        .rounded_full()
        .w(px(26.))
        .h(px(26.))
        .p_0()
        .border_1()
        .border_color(rgb(if completed { FOREST } else { 0x718985 }))
        .when(completed, |button| button.icon(IconName::Check))
}

pub fn today_button(id: impl Into<ElementId>, included: bool, show_label: bool) -> Button {
    let label = if included {
        "移出今日计划"
    } else {
        "加入今日计划"
    };
    icon_button(id, IconName::Sun, label)
        .toggled(included)
        .text_color(rgb(if included { FOREST } else { MUTED }))
        .when(included, |button| button.bg(rgb(ACCENT)))
        .when(show_label, |button| button.label(label).w_full())
}

pub fn notice(message: &str) -> Div {
    div()
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(0xf8e8e2))
        .text_color(rgb(ERROR))
        .text_sm()
        .child(message.to_owned())
}
