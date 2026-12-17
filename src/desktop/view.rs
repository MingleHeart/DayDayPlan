use crate::{
    history::HistoryView,
    model::Model,
    style::*,
    titlebar::{Bar, titlebar},
    windows,
};
use anyhow::Result;
use std::sync::{Arc, LazyLock};

static EMPTY_LIST: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        include_bytes!("../../assets/empty-list.svg").to_vec(),
    ))
});

use dayplan::store::{INBOX, INBOX_NAME, Plan, Step};
use gpui_kit::component::{Icon, IconName, link::Link};
use gpui_kit::{base::StyledExt, prelude::FluentBuilder};
use gpui_kit::{
    component::input::{Input, InputEvent, InputState, Textarea, TextareaState},
    *,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Today,
    History,
    All,
    Project(i64),
}

struct ProjectForm {
    id: Option<i64>,
    name: Entity<InputState>,
}

struct StepForm {
    id: i64,
    title: Entity<InputState>,
    notes: Entity<TextareaState>,
}

struct Detail {
    id: i64,
    original: Plan,
    project: i64,
    title: Entity<InputState>,
    due: Entity<InputState>,
    notes: Entity<TextareaState>,
    step: Entity<InputState>,
    step_form: Option<StepForm>,
    moving: bool,
    confirm_delete: bool,
}

pub struct MainView {
    data: Entity<Model>,
    scope: Scope,
    history: Entity<HistoryView>,
    capture: Entity<InputState>,
    detail: Option<Detail>,
    project_form: Option<ProjectForm>,
    confirm_project_delete: bool,
    settings: bool,
    startup: Option<bool>,
    tray_available: bool,
    shell_warning: Option<String>,
    error: Option<String>,
}

impl MainView {
    pub fn new(
        data: Entity<Model>,
        tray_available: bool,
        shell_warning: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let history = cx.new(|cx| HistoryView::new(data.clone(), window, cx));
        let capture =
            cx.new(|cx| InputState::new(window, cx).placeholder("写下一项计划，按 Enter 添加"));
        cx.subscribe_in(&capture, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.add_plan(window, cx);
            }
        })
        .detach();
        cx.observe(&data, |this, model, cx| {
            if this.scope == Scope::History {
                this.history.update(cx, |view, cx| view.refresh(cx));
            }
            let model = model.read(cx);
            if let Scope::Project(id) = this.scope
                && !model.projects.iter().any(|project| project.id == id)
            {
                this.scope = Scope::Today;
                this.project_form = None;
            }
            if let Some(detail) = &this.detail
                && !model.plans.iter().any(|plan| plan.id == detail.id)
            {
                this.detail = None;
            }
            cx.notify();
        })
        .detach();

        Self {
            data,
            scope: Scope::Today,
            history,
            capture,
            detail: None,
            project_form: None,
            confirm_project_delete: false,
            settings: false,
            startup: windows::startup_enabled().ok(),
            tray_available,
            shell_warning,
            error: None,
        }
    }

    fn changed<T>(&mut self, result: Result<T>, cx: &mut Context<Self>) -> Option<T> {
        match result {
            Ok(value) => {
                self.error = None;
                self.data.update(cx, |model, cx| model.refresh(cx));
                Some(value)
            }
            Err(err) => {
                self.error = Some(format!("{err:#}"));
                cx.notify();
                None
            }
        }
    }

    fn select_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.settings = false;
        self.scope = scope;
        if scope == Scope::History {
            self.history.update(cx, |view, cx| view.refresh(cx));
        }
        self.detail = None;
        self.project_form = None;
        self.confirm_project_delete = false;
        self.error = None;
        cx.notify();
    }

    fn add_plan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.capture.read(cx).value();
        if title.trim().is_empty() {
            return;
        }
        let model = self.data.read(cx);
        let (project, date) = match self.scope {
            Scope::History => return,
            Scope::Today => (INBOX, Some(model.date.as_str())),
            Scope::All => (INBOX, None),
            Scope::Project(project) => (project, None),
        };
        let result = model.store.create_plan(project, &title, "", date);
        if self.changed(result, cx).is_some() {
            self.capture
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
    }

    fn project_form(
        &mut self,
        id: Option<i64>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings = false;
        let state = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("项目名称")
                .default_value(name)
        });
        cx.subscribe_in(&state, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_project(cx);
            }
        })
        .detach();
        state.update(cx, |state, cx| state.focus(window, cx));
        self.project_form = Some(ProjectForm { id, name: state });
        cx.notify();
    }

    fn save_project(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.project_form else {
            return;
        };
        let name = form.name.read(cx).value();
        let model = self.data.read(cx);
        let result = match form.id {
            Some(id) => model.store.rename_project(id, &name).map(|_| id),
            None => model.store.create_project(&name),
        };
        if let Some(id) = self.changed(result, cx) {
            self.select_scope(Scope::Project(id), cx);
        }
    }

    fn open_detail(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.detail.as_ref().is_some_and(|detail| detail.id == id) {
            return;
        }
        let Some(plan) = self
            .data
            .read(cx)
            .plans
            .iter()
            .find(|plan| plan.id == id)
            .cloned()
        else {
            return;
        };
        let title = cx.new(|cx| InputState::new(window, cx).default_value(plan.title.clone()));
        let due = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("YYYY-MM-DD")
                .default_value(plan.due_date.clone().unwrap_or_default())
        });
        let notes = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(4)
                .placeholder("写下工作内容、结果或待跟进事项")
                .default_value(plan.notes.clone())
        });
        let step = cx.new(|cx| InputState::new(window, cx).placeholder("添加步骤"));
        cx.subscribe_in(&step, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.add_step(window, cx);
            }
        })
        .detach();
        self.detail = Some(Detail {
            id,
            project: plan.project_id,
            original: plan,
            title,
            due,
            notes,
            step,
            moving: false,
            confirm_delete: false,
            step_form: None,
        });
        self.error = None;
        cx.notify();
    }

    fn save_detail(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = &self.detail else { return };
        let title = detail.title.read(cx).value();
        let notes = detail.notes.read(cx).value();
        let due = detail.due.read(cx).value();
        let due = due.trim();
        let result = self.data.read(cx).store.save_plan(
            &detail.original,
            detail.project,
            &title,
            &notes,
            (!due.is_empty()).then_some(due),
        );
        if self.changed(result, cx).is_some() {
            self.detail = None;
            // Reopening reads the saved values and resets the form's original snapshot.
            cx.notify();
        }
    }

    fn add_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = &self.detail else { return };
        let title = detail.step.read(cx).value();
        if title.trim().is_empty() {
            return;
        }
        let step = detail.step.clone();
        let result = self.data.read(cx).store.create_step(detail.id, &title, "");
        if self.changed(result, cx).is_some() {
            step.update(cx, |state, cx| state.set_value("", window, cx));
        }
    }

    fn toggle_startup(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.startup.unwrap_or(false);
        match windows::set_startup(enabled) {
            Ok(()) => {
                self.startup = Some(enabled);
                self.error = None;
            }
            Err(error) => self.error = Some(format!("无法更新开机自启：{error}")),
        }
        cx.notify();
    }

    fn nav(
        &self,
        scope: Scope,
        name: impl Into<SharedString>,
        count: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, mark) = match scope {
            Scope::Today => ("today".to_owned(), IconName::Sun),
            Scope::History => ("history".to_owned(), IconName::Calendar),
            Scope::All => ("all".to_owned(), IconName::FileText),
            Scope::Project(INBOX) => ("inbox".to_owned(), IconName::Inbox),
            Scope::Project(id) => (format!("project-{id}"), IconName::Folder),
        };
        let selected = !self.settings && scope == self.scope;
        div()
            .id(id)
            .role(Role::Button)
            .h(px(42.))
            .flex_shrink_0()
            .px_3()
            .rounded_md()
            .flex()
            .gap_3()
            .items_center()
            .bg(rgb(if selected { ACCENT } else { SIDEBAR }))
            .when(selected, |row| row.text_color(rgb(FOREST)).font_semibold())
            .when(!selected, |row| row.hover(|style| style.bg(rgb(HOVER))))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.select_scope(scope, cx)))
            .child(Icon::new(mark).size(px(18.)).text_color(rgb(if selected {
                FOREST
            } else {
                MUTED
            })))
            .child(div().flex_1().min_w_0().truncate().child(name.into()))
            .when_some(count, |row, count| {
                row.child(
                    div()
                        .text_xs()
                        .text_color(rgb(if selected { FOREST } else { MUTED }))
                        .child(count.to_string()),
                )
            })
            .into_any_element()
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.data.read(cx);
        let today = model
            .plans
            .iter()
            .filter(|plan| !plan.completed && plan.in_today)
            .count();
        let total = model.plans.iter().filter(|plan| !plan.completed).count();
        let projects: Vec<_> = model
            .projects
            .iter()
            .map(|project| {
                let count = model
                    .plans
                    .iter()
                    .filter(|plan| plan.project_id == project.id && !plan.completed)
                    .count();
                (project.id, project.name.clone(), count)
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .w(px(212.))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(SIDEBAR))
            .border_r_1()
            .border_color(rgb(LINE))
            .px_3()
            .py_4()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(self.nav(Scope::Today, "今天", Some(today), cx))
                    .child(self.nav(Scope::All, "全部计划", Some(total), cx))
                    .child(self.nav(Scope::History, "今日历史", None, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .border_t_1()
                            .border_color(rgb(LINE))
                            .pt_3()
                            .pl_3()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(rgb(MUTED))
                                    .child("项目"),
                            )
                            .child(
                                icon_button("new-project", IconName::Plus, "新建项目").on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.project_form(None, String::new(), window, cx)
                                    }),
                                ),
                            ),
                    )
                    .when_some(self.project_form.as_ref(), |panel, form| {
                        panel.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(Input::new(&form.name))
                                .child(
                                    div()
                                        .flex()
                                        .gap_1()
                                        .child(action("save-project", "保存", cx).on_click(
                                            cx.listener(|this, _, _, cx| this.save_project(cx)),
                                        ))
                                        .child(subtle("cancel-project", "取消").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.project_form = None;
                                                cx.notify();
                                            }),
                                        )),
                                ),
                        )
                    })
                    .child(
                        div()
                            .id("project-scroll")
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .overflow_y_scroll()
                            .gap_1()
                            .children(projects.into_iter().map(|(id, name, count)| {
                                self.nav(Scope::Project(id), name, Some(count), cx)
                            })),
                    ),
            )
            .child(
                subtle(
                    "settings",
                    if self.settings {
                        "关闭设置"
                    } else {
                        "设置"
                    },
                )
                .icon(IconName::Settings)
                .h(px(36.))
                .when(self.settings, |b| b.bg(rgb(ACCENT)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings = !this.settings;
                    cx.notify();
                })),
            )
    }

    fn set_today(&mut self, id: i64, included: bool, cx: &mut Context<Self>) {
        // Keep the detail editor and any unsaved fields intact even after removal.
        let result = self.data.read(cx).store.set_plan_today(id, included);
        self.changed(result, cx);
    }

    fn task_row(&self, plan: &Plan, cx: &mut Context<Self>) -> AnyElement {
        let id = plan.id;
        let done = plan.completed;
        let in_today = plan.in_today;
        let progress = plan.steps.iter().filter(|step| step.completed).count();
        let mut info = Vec::new();
        if !matches!(self.scope, Scope::Project(_))
            && let Some(project) = self
                .data
                .read(cx)
                .projects
                .iter()
                .find(|project| project.id == plan.project_id)
        {
            info.push(project.name.clone());
        }
        let overdue = !done
            && plan
                .due_date
                .as_ref()
                .is_some_and(|date| date < &self.data.read(cx).date);
        if let Some(date) = &plan.due_date {
            if overdue {
                info.insert(0, format!("已逾期 · {date}"));
            } else if self.scope != Scope::Today || date != &self.data.read(cx).date {
                info.push(date.clone());
            }
        }
        if !plan.steps.is_empty() {
            info.push(format!("步骤 {progress}/{}", plan.steps.len()));
        }
        let selected = self.detail.as_ref().is_some_and(|detail| detail.id == id);
        div()
            .flex()
            .items_center()
            .gap_3()
            .min_h(px(62.))
            .flex_shrink_0()
            .px_3()
            .py_2()
            .rounded_lg()
            .border_1()
            .border_color(rgb(if selected { FOREST } else { LINE }))
            .bg(rgb(if selected { 0xedfbf7 } else { CARD }))
            .hover(|row| row.border_color(rgb(FOREST)))
            .child(
                check(("complete-plan", id as u64), done, cx).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let result = this.data.read(cx).store.complete_plan(id, !done);
                        this.changed(result, cx);
                    },
                )),
            )
            .child(
                div()
                    .id(("plan", id as u64))
                    .role(Role::Button)
                    .aria_label(format!("编辑计划：{}", plan.title))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .cursor_pointer()
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open_detail(id, window, cx)),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_medium()
                            .when(done, |text| text.text_color(rgb(MUTED)).line_through())
                            .child(plan.title.clone()),
                    )
                    .when(!info.is_empty(), |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(rgb(if overdue { ERROR } else { MUTED }))
                                .truncate()
                                .child(info.join("  ·  ")),
                        )
                    }),
            )
            .child(
                today_button(("plan-today", id as u64), in_today, false)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_today(id, !in_today, cx))),
            )
            .child(
                icon_button(("open-plan", id as u64), IconName::ChevronRight, "编辑计划").on_click(
                    cx.listener(move |this, _, window, cx| this.open_detail(id, window, cx)),
                ),
            )
            .into_any_element()
    }

    fn overview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.data.read(cx);
        let project = match self.scope {
            Scope::Project(id) => model
                .projects
                .iter()
                .find(|project| project.id == id)
                .cloned(),
            _ => None,
        };
        let title = match self.scope {
            Scope::History => unreachable!("history has its own view"),
            Scope::Today => "今天".to_owned(),
            Scope::All => "全部计划".to_owned(),
            Scope::Project(_) => project
                .as_ref()
                .map(|project| project.name.clone())
                .unwrap_or_default(),
        };
        let date = LocalDate::formatted(&model.date);
        let plans: Vec<_> = model
            .plans
            .iter()
            .filter(|plan| match self.scope {
                Scope::History => false,
                Scope::Today => plan.in_today,
                Scope::All => true,
                Scope::Project(id) => plan.project_id == id,
            })
            .cloned()
            .collect();
        let done = plans.iter().filter(|plan| plan.completed).count();
        let ratio = if plans.is_empty() {
            0.
        } else {
            done as f32 / plans.len() as f32
        };

        let mut header = div().flex().items_center().justify_between().gap_2().child(
            div()
                .flex_1()
                .min_w_0()
                .text_2xl()
                .font_semibold()
                .truncate()
                .child(title),
        );
        if !matches!(self.scope, Scope::Project(id) if id != INBOX) {
            header = header.child(
                div()
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(date),
            );
        }
        if let Some(project) = project.filter(|project| project.id != INBOX) {
            if self.confirm_project_delete {
                header = div().flex().flex_wrap().gap_1();
            }
            let id = project.id;
            let name = project.name;
            header = header.child(
                div()
                    .flex()
                    .gap_1()
                    .when(!self.confirm_project_delete, |row| {
                        row.child(subtle("rename-project", "重命名").on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.project_form(Some(id), name.clone(), window, cx);
                            },
                        )))
                    })
                    .child(
                        subtle(
                            "delete-project",
                            if self.confirm_project_delete {
                                let target = model
                                    .projects
                                    .iter()
                                    .find(|p| p.id == INBOX)
                                    .map_or(INBOX_NAME, |p| p.name.as_str());
                                format!("确认删除，计划移入{target}")
                            } else {
                                "删除项目".to_owned()
                            },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.confirm_project_delete {
                                let result = this.data.read(cx).store.delete_project(id);
                                if this.changed(result, cx).is_some() {
                                    this.select_scope(Scope::Project(INBOX), cx);
                                }
                            } else {
                                this.confirm_project_delete = true;
                                cx.notify();
                            }
                        })),
                    )
                    .when(self.confirm_project_delete, |header| {
                        header.child(
                            subtle("cancel-project-delete", "取消").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.confirm_project_delete = false;
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(header)
            .when(!plans.is_empty(), |body| {
                body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .text_sm()
                        .text_color(rgb(MUTED))
                        .child(
                            div()
                                .font_medium()
                                .text_color(rgb(FOREST))
                                .child(format!("已完成 {done} / {}", plans.len())),
                        )
                        .child(
                            div().flex_1().h(px(6.)).rounded_full().bg(rgb(LINE)).child(
                                div()
                                    .h_full()
                                    .w(relative(ratio))
                                    .rounded_full()
                                    .bg(rgb(FOREST)),
                            ),
                        )
                        .child(format!("{:.0}%", ratio * 100.)),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.capture)))
                    .child(
                        action("add-plan", "添加", cx)
                            .icon(IconName::Plus)
                            .on_click(cx.listener(|this, _, window, cx| this.add_plan(window, cx))),
                    ),
            )
            .when_some(
                self.error.as_ref().or(model.error.as_ref()),
                |body, message| body.child(notice(message)),
            )
            .child(
                div()
                    .id("plan-scroll")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .when(plans.is_empty(), |list| {
                        list.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .flex_1()
                                .min_h(px(210.))
                                .gap_2()
                                .child(
                                    img(EMPTY_LIST.clone())
                                        .w(px(184.))
                                        .h(px(116.))
                                        .flex_shrink_0(),
                                )
                                .child(div().mt_2().text_lg().font_semibold().child(
                                    match self.scope {
                                        Scope::Today | Scope::History => "今天还没有计划",
                                        Scope::All => "还没有计划",
                                        Scope::Project(_) => "这个项目还没有计划",
                                    },
                                ))
                                .child(div().text_sm().text_color(rgb(MUTED)).child(
                                    if self.scope == Scope::Today {
                                        "在上方添加，或点击其他计划旁的太阳图标。"
                                    } else {
                                        "在上方输入计划，按 Enter 添加。"
                                    },
                                )),
                        )
                    })
                    .children(plans.iter().map(|plan| self.task_row(plan, cx))),
            )
    }

    fn step_row(&self, step: &Step, cx: &mut Context<Self>) -> AnyElement {
        let id = step.id;
        let completed = step.completed;
        let editor = self
            .detail
            .as_ref()
            .and_then(|detail| detail.step_form.as_ref())
            .filter(|form| form.id == id);
        let row = div().flex().items_center().gap_2().py_1();
        if let Some(editor) = editor {
            let title = editor.title.clone();
            let notes = editor.notes.clone();
            return div()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .bg(rgb(SIDEBAR))
                .rounded_md()
                .child(Input::new(&title))
                .child(Textarea::new(&notes).h(px(76.)))
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            subtle(("save-step", id as u64), "保存").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let title = title.read(cx).value();
                                    let notes = notes.read(cx).value();
                                    let result =
                                        this.data.read(cx).store.update_step(id, &title, &notes);
                                    if this.changed(result, cx).is_some()
                                        && let Some(detail) = &mut this.detail
                                    {
                                        detail.step_form = None;
                                        cx.notify();
                                    }
                                },
                            )),
                        )
                        .child(
                            subtle(("cancel-step", id as u64), "取消").on_click(cx.listener(
                                |this, _, _, cx| {
                                    if let Some(detail) = &mut this.detail {
                                        detail.step_form = None;
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .into_any_element();
        }
        let title = step.title.clone();
        let notes = step.notes.clone();
        row.child(
            check(("complete-step", id as u64), completed, cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    let result = this.data.read(cx).store.complete_step(id, !completed);
                    this.changed(result, cx);
                },
            )),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .when(completed, |text| text.line_through().text_color(rgb(MUTED)))
                        .child(step.title.clone()),
                )
                .when(!step.notes.is_empty(), |body| {
                    body.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(step.notes.clone()),
                    )
                }),
        )
        .child(
            subtle(("edit-step", id as u64), "编辑")
                .tooltip("编辑步骤")
                .on_click(cx.listener(move |this, _, window, cx| {
                    let state =
                        cx.new(|cx| InputState::new(window, cx).default_value(title.clone()));
                    let notes = cx.new(|cx| {
                        TextareaState::new(window, cx)
                            .rows(3)
                            .placeholder("步骤工作记录")
                            .default_value(notes.clone())
                    });
                    state.update(cx, |state, cx| state.focus(window, cx));
                    if let Some(detail) = &mut this.detail {
                        detail.step_form = Some(StepForm {
                            id,
                            title: state,
                            notes,
                        });
                    }
                    cx.notify();
                })),
        )
        .child(
            icon_button(("delete-step", id as u64), IconName::Close, "删除步骤").on_click(
                cx.listener(move |this, _, _, cx| {
                    let result = this.data.read(cx).store.delete_step(id);
                    this.changed(result, cx);
                }),
            ),
        )
        .into_any_element()
    }

    fn details(&self, detail: &Detail, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.data.read(cx);
        let id = detail.id;
        let plan = model.plans.iter().find(|plan| plan.id == id);
        let in_today = plan.is_some_and(|plan| plan.in_today);
        let steps = plan.map(|plan| plan.steps.clone()).unwrap_or_default();
        let project_name = model
            .projects
            .iter()
            .find(|project| project.id == detail.project)
            .map(|project| project.name.clone())
            .unwrap_or_else(|| "选择项目".into());
        let projects = model.projects.clone();
        let moved = detail.project;
        div()
            .id("detail-scroll")
            .w(px(330.))
            .h_full()
            .flex_shrink_0()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(rgb(LINE))
            .bg(rgb(CARD))
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_lg().font_semibold().child("计划详情"))
                    .child(
                        icon_button("close-detail", IconName::Close, "关闭详情").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.detail = None;
                                this.error = None;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .when_some(self.error.as_ref(), |panel, message| {
                panel.child(notice(message))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_sm().font_semibold().child("计划名称"))
                    .child(Input::new(&detail.title))
                    .child(today_button("detail-today", in_today, true).on_click(
                        cx.listener(move |this, _, _, cx| this.set_today(id, !in_today, cx)),
                    ))
                    .child(div().text_sm().font_semibold().child("到期日期"))
                    .child(Input::new(&detail.due))
                    .child(div().text_sm().font_semibold().child("所属项目"))
                    .child(
                        subtle("move-plan", project_name)
                            .dropdown_caret(true)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(detail) = &mut this.detail {
                                    detail.moving = !detail.moving;
                                }
                                cx.notify();
                            })),
                    )
                    .when(detail.moving, |panel| {
                        panel.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .p_2()
                                .bg(rgb(SIDEBAR))
                                .rounded_md()
                                .children(projects.into_iter().map(|project| {
                                    let id = project.id;
                                    subtle(
                                        ("move-target", id as u64),
                                        if id == moved {
                                            format!("当前 · {}", project.name)
                                        } else {
                                            project.name
                                        },
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            if let Some(detail) = &mut this.detail {
                                                detail.project = id;
                                                detail.moving = false;
                                            }
                                            cx.notify();
                                        },
                                    ))
                                })),
                        )
                    })
                    .child(div().text_sm().font_semibold().child("工作记录"))
                    .child(Textarea::new(&detail.notes).h(px(98.))),
            )
            .child(
                action("save-detail", "保存计划", cx)
                    .on_click(cx.listener(|this, _, _, cx| this.save_detail(cx))),
            )
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().font_semibold().child("步骤"))
                    .children(steps.iter().map(|step| self.step_row(step, cx)))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(Input::new(&detail.step)))
                            .child(subtle("add-step", "添加").on_click(
                                cx.listener(|this, _, window, cx| this.add_step(window, cx)),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        subtle(
                            "delete-plan",
                            if detail.confirm_delete {
                                "确认删除计划、步骤和历史"
                            } else {
                                "删除计划"
                            },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this
                                .detail
                                .as_ref()
                                .is_some_and(|detail| detail.confirm_delete)
                            {
                                let result = this.data.read(cx).store.delete_plan(id);
                                if this.changed(result, cx).is_some() {
                                    this.detail = None;
                                }
                            } else if let Some(detail) = &mut this.detail {
                                detail.confirm_delete = true;
                            }
                            cx.notify();
                        })),
                    )
                    .when(detail.confirm_delete, |row| {
                        row.child(subtle("cancel-delete-plan", "取消").on_click(cx.listener(
                            |this, _, _, cx| {
                                if let Some(detail) = &mut this.detail {
                                    detail.confirm_delete = false;
                                }
                                cx.notify();
                            },
                        )))
                    }),
            )
    }

    fn preferences(&self, cx: &mut Context<Self>) -> impl IntoElement {
        const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

        div()
            .id("settings-scroll")
            .overflow_y_scroll()
            .flex_1()
            .min_w_0()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_3xl().font_semibold().child("设置"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(MUTED))
                            .child(concat!("日程簿 · Dayplan v", env!("CARGO_PKG_VERSION"))),
                    ),
            )
            .child(
                div()
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(CARD))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(div().font_semibold().child("登录 Windows 时自动启动"))
                            .child(
                                subtle(
                                    "startup",
                                    match self.startup {
                                        Some(true) => "已开启 · 关闭",
                                        Some(false) => "已关闭 · 开启",
                                        None => "尝试开启",
                                    },
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_startup(cx))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(div().font_semibold().child("呼出快捷计划"))
                            .child(
                                div()
                                    .rounded_md()
                                    .bg(rgb(WARM))
                                    .px_2()
                                    .py_1()
                                    .text_sm()
                                    .child(windows::HOTKEY),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .child(div().font_semibold().child("项目仓库"))
                            .child(
                                Link::new("repository")
                                    .href(REPOSITORY)
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .py_1()
                                    .text_color(rgb(FOREST))
                                    .child(REPOSITORY)
                                    .child(Icon::new(IconName::ExternalLink).size(px(15.))),
                            ),
                    )
                    .when(self.tray_available, |panel| {
                        panel.child(
                            div().text_sm().text_color(rgb(MUTED)).child(
                                "关闭主窗口后继续在托盘运行。右击托盘图标可打开计划或退出。",
                            ),
                        )
                    })
                    .when_some(self.shell_warning.as_ref(), |panel, error| {
                        panel.child(notice(error))
                    })
                    .when_some(self.error.as_ref(), |panel, error| {
                        panel.child(notice(error))
                    }),
            )
            .child(subtle("exit-app", "退出日程簿").on_click(|_, _, cx| cx.quit()))
    }
}

struct LocalDate;

impl LocalDate {
    fn formatted(date: &str) -> String {
        use chrono::Datelike;
        let Ok(date) = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") else {
            return date.to_owned();
        };
        let day = ["一", "二", "三", "四", "五", "六", "日"]
            [date.weekday().num_days_from_monday() as usize];
        format!("{}月{}日  ·  星期{day}", date.month(), date.day())
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact =
            window.viewport_size().width < px(980.) && self.detail.is_some() && !self.settings;
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(PAPER))
            .text_color(rgb(INK))
            .text_sm()
            .child(titlebar(Bar::Main, window))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!compact || self.project_form.is_some(), |row| {
                        row.child(self.sidebar(cx))
                    })
                    .when(self.settings, |row| row.child(self.preferences(cx)))
                    .when(!self.settings && self.scope == Scope::History, |row| {
                        row.child(self.history.clone())
                    })
                    .when(!self.settings && self.scope != Scope::History, |row| {
                        row.child(self.overview(cx))
                            .when_some(self.detail.as_ref(), |row, detail| {
                                row.child(self.details(detail, cx))
                            })
                    }),
            )
    }
}
