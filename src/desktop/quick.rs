use crate::{
    model::Model,
    style::*,
    titlebar::{Bar, titlebar},
    windows,
};
use dayplan::store::{INBOX, INBOX_NAME};
use gpui_kit::component::{Icon, IconName};
use gpui_kit::{base::StyledExt, prelude::FluentBuilder};
use gpui_kit::{
    component::input::{Input, InputEvent, InputState},
    *,
};

pub struct QuickView {
    data: Entity<Model>,
    title: Entity<InputState>,
    project: i64,
    choose_project: bool,
    error: Option<String>,
}

impl QuickView {
    pub fn new(data: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("添加今天的计划"));
        cx.subscribe_in(&title, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.add(window, cx);
            }
        })
        .detach();
        cx.observe(&data, |this, model, cx| {
            if !model
                .read(cx)
                .projects
                .iter()
                .any(|project| project.id == this.project)
            {
                this.project = INBOX;
            }
            cx.notify();
        })
        .detach();
        title.update(cx, |state, cx| state.focus(window, cx));
        Self {
            data,
            title,
            project: INBOX,
            choose_project: false,
            error: None,
        }
    }

    fn apply_change(&mut self, result: anyhow::Result<()>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => {
                self.error = None;
                self.data.update(cx, |model, cx| model.refresh(cx));
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.title.read(cx).value();
        if title.trim().is_empty() {
            return;
        }
        let model = self.data.read(cx);
        match model
            .store
            .create_plan(self.project, &title, "", Some(&model.date))
        {
            Ok(_) => {
                self.error = None;
                self.title.update(cx, |state, cx| {
                    state.set_value("", window, cx);
                    state.focus(window, cx);
                });
                self.data.update(cx, |model, cx| model.refresh(cx));
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
        cx.notify();
    }
}

impl Render for QuickView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.data.read(cx);
        let plans: Vec<_> = model
            .plans
            .iter()
            .filter(|plan| !plan.completed && plan.in_today)
            .map(|plan| (plan.id, plan.title.clone()))
            .collect();
        let projects = model.projects.clone();
        let current_project = projects
            .iter()
            .find(|project| project.id == self.project)
            .map(|project| project.name.clone())
            .unwrap_or_else(|| INBOX_NAME.into());
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(PAPER))
            .text_color(rgb(INK))
            .text_sm()
            .child(titlebar(Bar::Quick, window))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .p_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(Input::new(&self.title)))
                            .child(
                                action("quick-add", "添加", cx)
                                    .icon(IconName::Plus)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.add(window, cx)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_xs().text_color(rgb(MUTED)).child("添加到"))
                            .child(
                                subtle("quick-project", current_project)
                                    .dropdown_caret(true)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.choose_project = !this.choose_project;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(self.choose_project, |body| {
                        body.child(
                            div()
                                .id("quick-project-list")
                                .max_h(px(100.))
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .p_1()
                                .rounded_md()
                                .bg(rgb(SIDEBAR))
                                .children(projects.into_iter().map(|project| {
                                    let id = project.id;
                                    subtle(("quick-project-item", id as u64), project.name)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.project = id;
                                            this.choose_project = false;
                                            cx.notify();
                                        }))
                                })),
                        )
                    })
                    .when_some(
                        self.error.as_ref().or(model.error.as_ref()),
                        |body, error| body.child(notice(error)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .pt_1()
                            .pb_1()
                            .child(
                                Icon::new(IconName::Sun)
                                    .size(px(17.))
                                    .text_color(rgb(FOREST)),
                            )
                            .child(div().font_semibold().child("今天待办"))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(MUTED))
                                    .child(plans.len().to_string()),
                            ),
                    )
                    .child(
                        div()
                            .id("quick-list")
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .when(plans.is_empty(), |list| {
                                list.child(
                                    div()
                                        .py_4()
                                        .text_sm()
                                        .text_color(rgb(MUTED))
                                        .child("今天没有待完成的计划。"),
                                )
                            })
                            .children(plans.into_iter().map(|(id, title)| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_2()
                                    .rounded_md()
                                    .flex_shrink_0()
                                    .border_1()
                                    .border_color(rgb(LINE))
                                    .bg(rgb(CARD))
                                    .child(
                                        check(("quick-complete", id as u64), false, cx).on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let result = this
                                                    .data
                                                    .read(cx)
                                                    .store
                                                    .complete_plan(id, true);
                                                this.apply_change(result, cx);
                                            }),
                                        ),
                                    )
                                    .child(div().flex_1().min_w_0().child(title))
                                    .child(
                                        today_button(("quick-today", id as u64), true, false)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let result = this
                                                    .data
                                                    .read(cx)
                                                    .store
                                                    .set_plan_today(id, false);
                                                this.apply_change(result, cx);
                                            })),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(windows::HOTKEY),
                    ),
            )
    }
}
