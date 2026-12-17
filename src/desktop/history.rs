use crate::{model::Model, style::*};
use chrono::{Days, Local, Weekday};
use dayplan::store::{HistoryEntry, HistoryPage};
use gpui_kit::{
    base::StyledExt,
    component::{
        Icon, IconName,
        calendar::Date,
        date_picker::{DatePicker, DatePickerEvent, DatePickerState, DateRangePreset},
        input::{Input, InputEvent, InputState},
    },
    prelude::FluentBuilder,
    *,
};

const PAGE_SIZE: usize = 20;

pub struct HistoryView {
    data: Entity<Model>,
    dates: Entity<DatePickerState>,
    keyword: Entity<InputState>,
    query: String,
    offset: usize,
    page: HistoryPage,
    error: Option<String>,
    scroll: ScrollHandle,
}

impl HistoryView {
    pub fn new(data: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dates = cx.new(|cx| {
            DatePickerState::range(window, cx)
                .date_format("%Y-%m-%d")
                .first_day_of_week(Weekday::Mon)
        });
        let keyword =
            cx.new(|cx| InputState::new(window, cx).placeholder("搜索项目、计划、步骤或工作记录"));
        cx.subscribe(&dates, |this, _, _: &DatePickerEvent, cx| this.search(cx))
            .detach();
        cx.subscribe(&keyword, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                || (matches!(event, InputEvent::Change)
                    && input.read(cx).value().is_empty()
                    && !this.query.is_empty())
            {
                this.search(cx);
            }
        })
        .detach();
        Self {
            data,
            dates,
            keyword,
            query: String::new(),
            offset: 0,
            page: HistoryPage::default(),
            error: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.query = self.keyword.read(cx).value().trim().to_owned();
        self.go_to(0, cx);
    }

    fn go_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.offset = offset;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.refresh(cx);
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let range = self.dates.read(cx).date();
        let start = range.start().map(|d| d.to_string());
        let end = range.end().or(range.start()).map(|d| d.to_string());
        let result = self.data.read(cx).store.search_today_history(
            start.as_deref(),
            end.as_deref(),
            &self.query,
            PAGE_SIZE,
            self.offset,
        );
        match result {
            Ok(page) if page.entries.is_empty() && self.offset > 0 => return self.go_to(0, cx),
            Ok(page) => {
                self.page = page;
                self.error = None;
            }
            Err(error) => {
                self.page = HistoryPage::default();
                self.error = Some(format!("查询失败，{error:#}"));
            }
        }
        cx.notify();
    }
}

fn record(entry: &HistoryEntry) -> Div {
    let plan = &entry.plan;
    let status = match (plan.completed, plan.in_today) {
        (true, true) => "已完成",
        (true, false) => "已完成 · 已移出",
        (false, false) => "已移出",
        (false, true) => "未完成",
    };
    let mut context = entry.project_name.clone();
    if let Some(due) = &plan.due_date {
        context.push_str(&format!("   ·   到期 {due}"));
    }
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap_2()
        .rounded_lg()
        .bg(rgb(CARD))
        .border_1()
        .border_color(rgb(LINE))
        .px_4()
        .py_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_semibold()
                        .child(plan.title.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .flex_shrink_0()
                        .rounded_md()
                        .px_2()
                        .py_1()
                        .bg(rgb(if plan.completed {
                            ACCENT
                        } else if !plan.in_today {
                            WARM
                        } else {
                            SIDEBAR
                        }))
                        .text_color(rgb(if plan.completed { FOREST } else { INK }))
                        .child(status),
                ),
        )
        .child(div().text_xs().text_color(rgb(MUTED)).child(context))
        .when(entry.legacy, |card| {
            card.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child("旧版加入记录 · 内容和完成状态取自升级时"),
            )
        })
        .when(!plan.notes.is_empty(), |card| {
            card.child(div().child(plan.notes.clone()))
        })
        .when(!plan.steps.is_empty(), |card| {
            card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .children(plan.steps.iter().map(|step| {
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Icon::new(if step.completed {
                                    IconName::CircleCheck
                                } else {
                                    IconName::Minus
                                })
                                .size(px(16.))
                                .text_color(rgb(if step.completed { FOREST } else { MUTED })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(div().child(step.title.clone()))
                                    .when(!step.notes.is_empty(), |item| {
                                        item.child(
                                            div().text_color(rgb(MUTED)).child(step.notes.clone()),
                                        )
                                    }),
                            )
                    })),
            )
        })
}

impl Render for HistoryView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Local::now().date_naive();
        let yesterday = now - Days::new(1);
        let mut rows = div()
            .id("history-records")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .gap_2();
        let mut previous = None;
        for entry in &self.page.entries {
            if previous != Some(&entry.day) {
                rows = rows.child(
                    div()
                        .flex_shrink_0()
                        .pt_2()
                        .pb_1()
                        .text_color(rgb(FOREST))
                        .font_semibold()
                        .child(entry.day.clone()),
                );
                previous = Some(&entry.day);
            }
            rows = rows.child(record(entry));
        }
        let offset = self.offset;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_4()
            .p_6()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_2xl().font_semibold().child("今日历史"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(MUTED))
                            .child("按日期倒序 · 只读"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        DatePicker::new(&self.dates)
                            .w(px(238.))
                            .cleanable(true)
                            .placeholder("全部日期")
                            .presets(vec![
                                DateRangePreset::range("今天", now, now),
                                DateRangePreset::range("昨天", yesterday, yesterday),
                                DateRangePreset::range("近 7 天", now - Days::new(6), now),
                                DateRangePreset::range("近 30 天", now - Days::new(29), now),
                            ]),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.keyword).cleanable(true)),
                    )
                    .child(
                        action("history-search", "查找", cx)
                            .icon(IconName::Search)
                            .on_click(cx.listener(|this, _, _, cx| this.search(cx))),
                    )
                    .child(subtle("history-reset", "重置").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.dates.update(cx, |state, cx| {
                                state.set_date(Date::Range(None, None), window, cx)
                            });
                            this.keyword
                                .update(cx, |state, cx| state.set_value("", window, cx));
                            this.search(cx);
                        },
                    ))),
            )
            .when_some(self.error.as_deref(), |body, message| {
                body.child(notice(message))
            })
            .when(
                self.error.is_none() && self.page.entries.is_empty(),
                |body| {
                    body.child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .flex_1()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Calendar)
                                    .size(px(32.))
                                    .text_color(rgb(FOREST)),
                            )
                            .child(div().font_semibold().child("没有找到历史记录"))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(MUTED))
                                    .child("试试其他日期或关键词。每日快照从升级后开始保存。"),
                            ),
                    )
                },
            )
            .when(!self.page.entries.is_empty(), |body| body.child(rows))
            .when(offset > 0 || self.page.has_more, |body| {
                body.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .when(offset > 0, |bar| {
                            bar.child(subtle("history-previous", "上一页").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.go_to(offset.saturating_sub(PAGE_SIZE), cx)
                                },
                            )))
                        })
                        .child(
                            div()
                                .text_color(rgb(MUTED))
                                .child(format!("第 {} 页", offset / PAGE_SIZE + 1)),
                        )
                        .when(self.page.has_more, |bar| {
                            bar.child(subtle("history-next", "下一页").on_click(cx.listener(
                                move |this, _, _, cx| this.go_to(offset + PAGE_SIZE, cx),
                            )))
                        }),
                )
            })
    }
}
