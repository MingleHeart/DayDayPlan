use anyhow::Result;
use dayplan::store::{Plan, Project, Store, today};
use gpui_kit::Context;

pub struct Model {
    pub store: Store,
    pub projects: Vec<Project>,
    pub plans: Vec<Plan>,
    pub date: String,
    pub error: Option<String>,
    version: i64,
}

impl Model {
    pub fn new(store: Store) -> Result<Self> {
        Ok(Self {
            version: store.data_version()?,
            projects: store.projects()?,
            plans: store.plans(None, false)?,
            store,
            date: today(),
            error: None,
        })
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let date = today();
        match self.snapshot() {
            Ok((version, projects, plans)) => {
                self.version = version;
                self.projects = projects;
                self.plans = plans;
                self.date = date;
                self.error = None;
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
        cx.notify();
    }

    fn snapshot(&self) -> Result<(i64, Vec<Project>, Vec<Plan>)> {
        Ok((
            self.store.data_version()?,
            self.store.projects()?,
            self.store.plans(None, false)?,
        ))
    }

    pub fn poll(&mut self, cx: &mut Context<Self>) {
        if self.error.is_some()
            || today() != self.date
            || self
                .store
                .data_version()
                .is_ok_and(|version| version != self.version)
        {
            self.refresh(cx);
        }
    }
}
