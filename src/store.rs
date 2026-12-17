use anyhow::{Context, Result, ensure};
use chrono::{Local, NaiveDate};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

mod history;
use history::Capture;
pub use history::{HistoryEntry, HistoryPage};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub const INBOX: i64 = 1;
pub const INBOX_NAME: &str = "临时代办";

#[derive(Clone, Debug, Serialize)]
pub struct Project {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    pub id: i64,
    pub project_id: i64,
    pub title: String,
    pub notes: String,
    pub due_date: Option<String>,
    pub completed: bool,
    pub in_today: bool,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Step {
    pub id: i64,
    pub title: String,
    pub notes: String,
    pub completed: bool,
}

pub struct Store(Connection, RefCell<String>);

// Manual choices take precedence for one local day. Both list and single-plan
// reads use this projection, including queries from the MCP service.
const PLAN_SELECT: &str = "
    SELECT p.id, p.project_id, p.title, p.notes, p.due_date, p.completed,
           COALESCE(d.included, p.due_date = ?1 OR (p.due_date < ?1 AND p.completed = 0), 0) AS in_today
    FROM plans p
    LEFT JOIN plan_day_overrides d ON d.plan_id = p.id AND d.day = ?1";

pub fn database_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("DAYPLAN_DB") {
        return Ok(PathBuf::from(path));
    }
    let base = std::env::var_os("LOCALAPPDATA").context("请设置 LOCALAPPDATA 或 DAYPLAN_DB")?;
    Ok(PathBuf::from(base).join("Dayplan").join("plans.sqlite3"))
}

pub fn today() -> String {
    Local::now().date_naive().to_string()
}

fn title(value: &str) -> Result<&str> {
    let value = value.trim();
    ensure!(!value.is_empty(), "名称不能为空");
    ensure!(value.chars().count() <= 200, "名称最多 200 个字符");
    Ok(value)
}

fn validate_date(value: Option<&str>) -> Result<Option<&str>> {
    if let Some(date) = value {
        let parsed =
            NaiveDate::parse_from_str(date, "%Y-%m-%d").context("日期格式为 YYYY-MM-DD")?;
        ensure!(
            date.len() == 10 && parsed.to_string() == date,
            "日期格式为 YYYY-MM-DD"
        );
    }
    Ok(value)
}

impl Store {
    pub fn data_version(&self) -> Result<i64> {
        Ok(self
            .0
            .query_row("PRAGMA data_version", [], |row| row.get(0))?)
    }

    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        Self::initialize(Connection::open(path)?)
    }

    fn initialize(db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(3))?;
        db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        ensure!(version <= 3, "数据库来自较新版本，请升级 Dayplan");
        if version == 0 {
            let tx = db.unchecked_transaction()?;
            tx.execute_batch(
                "
                CREATE TABLE IF NOT EXISTS projects (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE
                );
                CREATE TABLE IF NOT EXISTS plans (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                    title TEXT NOT NULL,
                    notes TEXT NOT NULL DEFAULT '',
                    due_date TEXT,
                    completed INTEGER NOT NULL DEFAULT 0 CHECK (completed IN (0, 1))
                );
                CREATE TABLE IF NOT EXISTS steps (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    plan_id INTEGER NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
                    title TEXT NOT NULL,
                    notes TEXT NOT NULL DEFAULT '',
                    completed INTEGER NOT NULL DEFAULT 0 CHECK (completed IN (0, 1))
                );
                CREATE INDEX IF NOT EXISTS plans_project ON plans(project_id);
                CREATE INDEX IF NOT EXISTS steps_plan ON steps(plan_id);
                PRAGMA user_version = 1;",
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO projects(id, name) VALUES (?, ?)",
                params![INBOX, INBOX_NAME],
            )?;
            tx.commit()?;
        } else {
            // Only rename the built-in project. Leave existing user projects intact.
            let mut suffix = 0;
            while db.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id = ? AND name = '收件箱')",
                [INBOX],
                |row| row.get::<_, bool>(0),
            )? {
                let name = match suffix {
                    0 => INBOX_NAME.to_owned(),
                    1 => format!("{INBOX_NAME}（默认）"),
                    n => format!("{INBOX_NAME}（默认 {n}）"),
                };
                if db.execute(
                    "UPDATE OR IGNORE projects SET name = ? WHERE id = ? AND name = '收件箱'",
                    params![name, INBOX],
                )? == 1
                {
                    break;
                }
                suffix += 1;
            }
        }
        if version < 2 {
            let tx = db.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS plan_day_overrides (
                    plan_id INTEGER PRIMARY KEY REFERENCES plans(id) ON DELETE CASCADE,
                    day TEXT NOT NULL,
                    included INTEGER NOT NULL CHECK (included IN (0, 1))
                );
                PRAGMA user_version = 2;",
            )?;
            tx.commit()?;
        }
        let store = Self(db, RefCell::default());
        if version < 3 {
            store.migrate_history()?;
        }
        store.ensure_today()?;
        Ok(store)
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut query = self
            .0
            .prepare("SELECT id, name FROM projects ORDER BY id")?;
        Ok(query
            .query_map([], |row| {
                Ok(Project {
                    id: row.get(0)?,
                    name: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_project(&self, name: &str) -> Result<i64> {
        self.0
            .execute("INSERT INTO projects(name) VALUES (?)", [title(name)?])
            .context("无法新建项目，请确认项目名称未使用")?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn rename_project(&self, id: i64, name: &str) -> Result<()> {
        self.write(|db, _| {
            ensure!(id != INBOX, "{INBOX_NAME}名称固定");
            let changed = db
                .execute(
                    "UPDATE projects SET name = ? WHERE id = ?",
                    params![title(name)?, id],
                )
                .context("无法重命名项目，请确认名称未使用")?;
            ensure!(changed == 1, "项目不存在");
            Ok(((), Capture::Day))
        })
    }

    pub fn delete_project(&self, id: i64) -> Result<()> {
        self.write(|db, _| {
            ensure!(id != INBOX, "{INBOX_NAME}不能删除");
            db.execute(
                "UPDATE plans SET project_id = ? WHERE project_id = ?",
                [INBOX, id],
            )?;
            let changed = db.execute("DELETE FROM projects WHERE id = ?", [id])?;
            ensure!(changed == 1, "项目不存在");
            Ok(((), Capture::Day))
        })
    }

    pub fn create_plan(
        &self,
        project: i64,
        name: &str,
        notes: &str,
        due: Option<&str>,
    ) -> Result<i64> {
        self.write(|db, _| {
            db.execute(
                "INSERT INTO plans(project_id, title, notes, due_date) VALUES (?, ?, ?, ?)",
                params![project, title(name)?, notes, validate_date(due)?],
            )
            .context("无法新建计划，请确认项目存在")?;
            let id = db.last_insert_rowid();
            Ok((id, Capture::Plan(id)))
        })
    }

    pub fn update_plan(
        &self,
        id: i64,
        project: i64,
        name: &str,
        notes: &str,
        due: Option<&str>,
    ) -> Result<()> {
        self.write(|db, _| {
            let changed = db.execute(
                "UPDATE plans SET project_id = ?, title = ?, notes = ?, due_date = ? WHERE id = ?",
                params![project, title(name)?, notes, validate_date(due)?, id],
            ).context("无法保存计划，请确认项目存在")?;
            ensure!(changed == 1, "计划不存在");
            Ok(((), Capture::Plan(id)))
        })
    }

    pub fn set_plan_today(&self, id: i64, included: bool) -> Result<()> {
        self.write(|db, day| {
            let changed = db.execute(
                "INSERT INTO plan_day_overrides(plan_id, day, included)
             SELECT id, ?2, ?3 FROM plans WHERE id = ?1
             ON CONFLICT(plan_id) DO UPDATE SET day = excluded.day, included = excluded.included",
                params![id, day, included],
            )?;
            ensure!(changed == 1, "计划不存在");
            Ok(((), Capture::Plan(id)))
        })
    }

    pub fn complete_plan(&self, id: i64, completed: bool) -> Result<()> {
        self.write(|db, _| {
            let changed = db.execute(
                "UPDATE plans SET completed = ? WHERE id = ?",
                params![completed, id],
            )?;
            ensure!(changed == 1, "计划不存在");
            Ok(((), Capture::Plan(id)))
        })
    }

    pub fn save_plan(
        &self,
        original: &Plan,
        project: i64,
        name: &str,
        notes: &str,
        due: Option<&str>,
    ) -> Result<()> {
        self.write(|db, _| {
            let changed = db
                .execute(
                    "UPDATE plans SET project_id = ?1, title = ?2, notes = ?3, due_date = ?4
             WHERE id = ?5 AND project_id = ?6 AND title = ?7 AND notes = ?8 AND due_date IS ?9",
                    params![
                        project,
                        title(name)?,
                        notes,
                        validate_date(due)?,
                        original.id,
                        original.project_id,
                        original.title,
                        original.notes,
                        original.due_date
                    ],
                )
                .context("无法保存计划，请确认项目存在")?;
            ensure!(
                changed == 1,
                "计划已更新或删除。请保留需要的修改，再重新打开计划"
            );
            Ok(((), Capture::Plan(original.id)))
        })
    }

    pub fn delete_plan(&self, id: i64) -> Result<()> {
        let changed = self.0.execute("DELETE FROM plans WHERE id = ?", [id])?;
        ensure!(changed == 1, "计划不存在");
        Ok(())
    }

    pub fn plans(&self, project: Option<i64>, today_only: bool) -> Result<Vec<Plan>> {
        self.plans_on(&self.ensure_today()?, project, today_only)
    }

    fn plans_on(&self, day: &str, project: Option<i64>, today_only: bool) -> Result<Vec<Plan>> {
        let transaction = self.0.unchecked_transaction()?;
        let mut plans = {
            let mut query = transaction.prepare(&format!(
                "SELECT * FROM ({PLAN_SELECT})
                 WHERE (?2 IS NULL OR project_id = ?2) AND (NOT ?3 OR in_today)
                 ORDER BY completed, due_date IS NULL, due_date, id DESC"
            ))?;
            query
                .query_map(params![day, project, today_only], Self::read_plan)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for plan in &mut plans {
            plan.steps = Self::steps(&transaction, plan.id)?;
        }
        transaction.commit()?;
        Ok(plans)
    }

    pub fn plan(&self, id: i64) -> Result<Plan> {
        let day = self.ensure_today()?;
        let transaction = self.0.unchecked_transaction()?;
        let mut plan = transaction
            .query_row(
                &format!("{PLAN_SELECT} WHERE p.id = ?2"),
                params![day, id],
                Self::read_plan,
            )
            .optional()?
            .context("计划不存在")?;
        plan.steps = Self::steps(&transaction, id)?;
        transaction.commit()?;
        Ok(plan)
    }

    fn read_plan(row: &Row<'_>) -> rusqlite::Result<Plan> {
        Ok(Plan {
            id: row.get(0)?,
            project_id: row.get(1)?,
            title: row.get(2)?,
            notes: row.get(3)?,
            due_date: row.get(4)?,
            completed: row.get(5)?,
            in_today: row.get(6)?,
            steps: Vec::new(),
        })
    }

    fn steps(db: &Connection, plan: i64) -> Result<Vec<Step>> {
        let mut query = db.prepare_cached(
            "SELECT id, title, notes, completed FROM steps WHERE plan_id = ? ORDER BY id",
        )?;
        Ok(query
            .query_map([plan], |row| {
                Ok(Step {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    notes: row.get(2)?,
                    completed: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_step(&self, plan: i64, name: &str, notes: &str) -> Result<i64> {
        self.write(|db, _| {
            db.execute(
                "INSERT INTO steps(plan_id, title, notes) VALUES (?, ?, ?)",
                params![plan, title(name)?, notes],
            )
            .context("无法添加步骤，请确认计划存在")?;
            Ok((db.last_insert_rowid(), Capture::Plan(plan)))
        })
    }

    pub fn update_step(&self, id: i64, name: &str, notes: &str) -> Result<()> {
        self.write(|db, _| {
            let plan = db
                .query_row(
                    "UPDATE steps SET title = ?, notes = ? WHERE id = ? RETURNING plan_id",
                    params![title(name)?, notes, id],
                    |row| row.get(0),
                )
                .optional()?
                .context("步骤不存在")?;
            Ok(((), Capture::Plan(plan)))
        })
    }

    pub fn complete_step(&self, id: i64, completed: bool) -> Result<()> {
        self.write(|db, _| {
            let plan = db
                .query_row(
                    "UPDATE steps SET completed = ? WHERE id = ? RETURNING plan_id",
                    params![completed, id],
                    |row| row.get(0),
                )
                .optional()?
                .context("步骤不存在")?;
            Ok(((), Capture::Plan(plan)))
        })
    }

    pub fn delete_step(&self, id: i64) -> Result<()> {
        self.write(|db, _| {
            let plan = db
                .query_row(
                    "DELETE FROM steps WHERE id = ? RETURNING plan_id",
                    [id],
                    |row| row.get(0),
                )
                .optional()?
                .context("步骤不存在")?;
            Ok(((), Capture::Plan(plan)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_project_rename_preserves_work_and_handles_name_conflicts() -> Result<()> {
        for collision in [false, true] {
            let store = Store::initialize(Connection::open_in_memory()?)?;
            assert_eq!(store.projects()?[0].name, "临时代办");
            store
                .0
                .execute("UPDATE projects SET name = '收件箱' WHERE id = ?", [INBOX])?;
            let plan = store.create_plan(INBOX, "整理资料", "保留记录", None)?;
            store.create_step(plan, "核对", "保留步骤")?;
            if collision {
                store.create_project(INBOX_NAME)?;
            }
            let store = Store::initialize(store.0)?;
            let store = Store::initialize(store.0)?;
            let projects = store.projects()?;
            assert_eq!(projects[0].id, INBOX);
            if collision {
                assert_eq!(projects[0].name, "临时代办（默认）");
                assert_eq!(projects[1].name, INBOX_NAME);
            } else {
                assert_eq!(projects[0].name, INBOX_NAME);
            }
            let saved = store.plan(plan)?;
            assert_eq!(saved.project_id, INBOX);
            assert_eq!(saved.notes, "保留记录");
            assert_eq!(saved.steps[0].notes, "保留步骤");
        }
        Ok(())
    }

    #[test]
    fn organizes_work_and_preserves_plans_when_a_project_is_deleted() -> Result<()> {
        let store = Store::initialize(Connection::open_in_memory()?)?;
        let project = store.create_project("交付")?;
        let plan = store.create_plan(project, "准备材料", "邮件和报告", Some(&today()))?;
        let step = store.create_step(plan, "复核", "检查数字")?;
        store.update_step(step, "复核资料", "检查数字和日期")?;
        store.complete_step(step, true)?;
        assert!(store.plan(plan)?.steps[0].completed);
        assert_eq!(store.plan(plan)?.steps[0].notes, "检查数字和日期");
        assert_eq!(store.plans(Some(project), true)?.len(), 1);
        store.delete_project(project)?;
        assert_eq!(store.plan(plan)?.project_id, INBOX);
        assert_eq!(store.plan(plan)?.notes, "邮件和报告");
        store.delete_plan(plan)?;
        assert!(store.complete_step(step, false).is_err());
        Ok(())
    }

    #[test]
    fn today_includes_overdue_unfinished_work_and_validates_dates() -> Result<()> {
        let store = Store::initialize(Connection::open_in_memory()?)?;
        let overdue = store.create_plan(INBOX, "逾期", "", Some("2000-01-01"))?;
        store.create_plan(INBOX, "待安排", "", None)?;
        assert!(
            store
                .create_plan(INBOX, "无效日期", "", Some("2024-02-30"))
                .is_err()
        );
        assert_eq!(store.plans(None, true)?[0].id, overdue);
        store.complete_plan(overdue, true)?;
        assert!(store.plans(None, true)?.is_empty());
        Ok(())
    }

    #[test]
    fn today_is_a_reference_and_survives_reopen_and_project_changes() -> Result<()> {
        let store = Store::initialize(Connection::open_in_memory()?)?;
        let project = store.create_project("研发")?;
        let id = store.create_plan(project, "评审", "原记录", Some("2099-01-01"))?;
        let step = store.create_step(id, "校对", "保留")?;
        // Simulate a pre-upgrade database with existing plans and steps.
        store
            .0
            .execute_batch("DROP TABLE plan_day_overrides; PRAGMA user_version = 1;")?;
        let store = Store::initialize(store.0)?;
        let draft = store.plan(id)?;
        assert!(!draft.in_today);
        store.set_plan_today(id, true)?;
        store.set_plan_today(id, true)?;
        let store = Store::initialize(store.0)?;
        assert!(store.plan(id)?.in_today);
        assert_eq!(store.plans(Some(project), true)?.len(), 1);
        assert_eq!(store.plans(None, false)?.len(), 1);
        store.save_plan(&draft, project, "已更新", "同步", Some("2099-01-01"))?;
        store.complete_step(step, true)?;
        store.complete_plan(id, true)?;
        let saved = &store.plans(None, true)?[0];
        assert_eq!(saved.id, id);
        assert_eq!(saved.project_id, project);
        assert_eq!(saved.title, "已更新");
        assert!(saved.completed && saved.steps[0].completed);
        store.delete_project(project)?;
        assert_eq!(store.plans(None, true)?[0].project_id, INBOX);
        store.set_plan_today(id, false)?;
        assert!(store.plans(None, true)?.is_empty());
        let saved = store.plan(id)?;
        assert_eq!(saved.notes, "同步");
        assert_eq!(saved.due_date.as_deref(), Some("2099-01-01"));
        assert!(saved.completed && saved.steps[0].completed);
        store.delete_plan(id)?;
        assert!(store.set_plan_today(id, true).is_err());
        let count: i64 = store
            .0
            .query_row("SELECT COUNT(*) FROM plan_day_overrides", [], |r| r.get(0))?;
        assert_eq!(count, 0);
        Ok(())
    }

    #[test]
    fn today_manual_choices_override_due_rules_for_one_day() -> Result<()> {
        let store = Store::initialize(Connection::open_in_memory()?)?;
        let day = today();
        let due = store.create_plan(INBOX, "今天", "", Some(&day))?;
        let late = store.create_plan(INBOX, "逾期", "", Some("2000-01-01"))?;
        let undated = store.create_plan(INBOX, "无日期", "", None)?;
        for id in [due, late] {
            assert!(store.plan(id)?.in_today);
            store.set_plan_today(id, false)?;
            store.set_plan_today(id, false)?;
            assert!(!store.plan(id)?.in_today);
        }
        store.set_plan_today(undated, true)?;
        let visible = store.plans(None, true)?;
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, undated);
        assert_eq!(visible[0].due_date, None);
        assert_eq!(store.plan(due)?.due_date, Some(day.clone()));
        let next_day = NaiveDate::parse_from_str(&day, "%Y-%m-%d")?
            .succ_opt()
            .unwrap()
            .to_string();
        let next = store.plans_on(&next_day, None, true)?;
        assert_eq!(next.len(), 2);
        assert!(next.iter().all(|plan| plan.id == due || plan.id == late));
        store.set_plan_today(due, true)?;
        assert!(store.plan(due)?.in_today);
        Ok(())
    }

    #[test]
    fn stale_desktop_form_preserves_other_edits() -> Result<()> {
        let store = Store::initialize(Connection::open_in_memory()?)?;
        let id = store.create_plan(INBOX, "原计划", "原记录", None)?;
        let draft = store.plan(id)?;
        store.update_plan(id, INBOX, "Agent 的修改", "新记录", None)?;
        assert!(
            store
                .save_plan(&draft, INBOX, "桌面修改", "", None)
                .is_err()
        );
        assert_eq!(store.plan(id)?.notes, "新记录");
        Ok(())
    }
}
