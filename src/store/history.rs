use super::{PLAN_SELECT, Plan, Store, today, validate_date};
use anyhow::{Result, ensure};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct HistoryEntry {
    pub day: String,
    pub project_name: String,
    pub legacy: bool,
    pub plan: Plan,
}

#[derive(Default, Serialize)]
pub struct HistoryPage {
    pub entries: Vec<HistoryEntry>,
    pub has_more: bool,
}

pub(super) enum Capture {
    Legacy,
    Day,
    Plan(i64),
}

impl Store {
    pub(super) fn migrate_history(&self) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS today_history (
                day TEXT NOT NULL,
                plan_id INTEGER NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
                project_name TEXT NOT NULL,
                snapshot TEXT NOT NULL,
                search_text TEXT NOT NULL,
                active INTEGER NOT NULL,
                legacy INTEGER NOT NULL,
                PRIMARY KEY(day, plan_id)
            ) WITHOUT ROWID;
            CREATE INDEX IF NOT EXISTS history_plan ON today_history(plan_id);",
        )?;
        // v2 retained just the latest explicit choice. A due date on its own
        // cannot tell us when a plan was created, edited or finished.
        Self::capture_day(&tx, &today(), Capture::Legacy)?;
        tx.pragma_update(None, "user_version", 3)?;
        tx.commit()?;
        Ok(())
    }

    pub(super) fn ensure_today(&self) -> Result<String> {
        let day = today();
        if *self.1.borrow() != day {
            let tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
            Self::capture_day(&tx, &day, Capture::Day)?;
            tx.commit()?;
            self.1.replace(day.clone());
        }
        Ok(day)
    }

    pub(super) fn write<T>(
        &self,
        change: impl FnOnce(&Connection, &str) -> Result<(T, Capture)>,
    ) -> Result<T> {
        let day = self.ensure_today()?;
        let tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
        let (result, affected) = change(&tx, &day)?;
        Self::capture_day(&tx, &day, affected)?;
        tx.commit()?;
        Ok(result)
    }

    // Keep one entry per local date and plan. On removal, record the final state
    // once (including overdue completions), then freeze it until re-added.
    fn capture_day(db: &Connection, day: &str, scope: Capture) -> Result<()> {
        let legacy = matches!(scope, Capture::Legacy);
        let selection = if legacy {
            "SELECT p.*, j.name, d.day FROM current_plans p
             JOIN projects j ON j.id=p.project_id
             JOIN plan_day_overrides d ON d.plan_id=p.id
             WHERE d.included=1 AND d.day < ?1"
        } else {
            "SELECT p.*, j.name, ?1 FROM current_plans p
             JOIN projects j ON j.id=p.project_id
             LEFT JOIN today_history h ON h.day=?1 AND h.plan_id=p.id
             WHERE p.in_today OR h.active=1"
        };
        // A single edit should only serialize that plan and its steps.
        let filter = if matches!(scope, Capture::Plan(_)) {
            " WHERE p.id=?2"
        } else {
            ""
        };
        let mut query = db.prepare_cached(&format!(
            "WITH current_plans AS ({PLAN_SELECT}{filter}) {selection}"
        ))?;
        let read = |row: &rusqlite::Row<'_>| {
            Ok((
                Self::read_plan(row)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
            ))
        };
        let plans = match scope {
            Capture::Plan(id) => query.query_map(params![day, id], read)?,
            _ => query.query_map([day], read)?,
        }
        .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut save = db.prepare_cached(
            "INSERT INTO today_history(day,plan_id,project_name,snapshot,search_text,active,legacy)
             VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(day,plan_id) DO UPDATE SET
                project_name=excluded.project_name, snapshot=excluded.snapshot,
                search_text=excluded.search_text, active=excluded.active, legacy=0
             WHERE excluded.legacy=0 AND (today_history.snapshot <> excluded.snapshot OR
                   today_history.project_name <> excluded.project_name OR today_history.legacy=1)",
        )?;
        for (mut plan, project, date) in plans {
            if legacy {
                plan.in_today = true;
            }
            plan.steps = Self::steps(db, plan.id)?;
            let mut fields = vec![project.as_str(), plan.title.as_str(), plan.notes.as_str()];
            for step in &plan.steps {
                fields.extend([step.title.as_str(), step.notes.as_str()]);
            }
            save.execute(params![
                date,
                plan.id,
                project,
                serde_json::to_string(&plan)?,
                fields.join("\n").to_lowercase(),
                plan.in_today,
                legacy
            ])?;
        }
        Ok(())
    }

    pub fn search_today_history(
        &self,
        start: Option<&str>,
        end: Option<&str>,
        keyword: &str,
        limit: usize,
        offset: usize,
    ) -> Result<HistoryPage> {
        let start = validate_date(start)?.unwrap_or("0001-01-01");
        let end = validate_date(end)?.unwrap_or("9999-12-31");
        ensure!(start <= end, "开始日期不能晚于结束日期");
        ensure!((1..=100).contains(&limit), "每页可查询 1 到 100 条记录");
        self.ensure_today()?;
        let mut query = self.0.prepare_cached(
            "SELECT day, project_name, legacy, snapshot FROM today_history
             WHERE day BETWEEN ?1 AND ?2 AND (?3='' OR instr(search_text,?3)>0)
             ORDER BY day DESC, plan_id DESC LIMIT ?4 OFFSET ?5",
        )?;
        let mut rows = query.query(params![
            start,
            end,
            keyword.trim().to_lowercase(),
            limit + 1,
            offset
        ])?;
        let mut page = HistoryPage::default();
        while let Some(row) = rows.next()? {
            if page.entries.len() == limit {
                page.has_more = true;
                break;
            }
            page.entries.push(HistoryEntry {
                day: row.get(0)?,
                project_name: row.get(1)?,
                legacy: row.get(2)?,
                plan: serde_json::from_str(&row.get::<_, String>(3)?)?,
            });
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::INBOX;

    #[test]
    fn searches_content_with_literal_text_and_keeps_one_snapshot_per_day() -> Result<()> {
        let store = Store::initialize(Connection::open_in_memory()?)?;
        let project = store.create_project("研发组")?;
        let id = store.create_plan(project, "审查", "接口兼容", None)?;
        assert!(
            store
                .search_today_history(None, None, "", 30, 0)?
                .entries
                .is_empty()
        );
        store.set_plan_today(id, true)?;
        let step = store.create_step(id, "回归", "API_100%")?;
        store.complete_step(step, true)?;
        store.complete_plan(id, true)?;
        let day = today();
        for word in ["", "研发组", "审查", "接口", "回归", "api_100%"] {
            let results = store.search_today_history(Some(&day), Some(&day), word, 30, 0)?;
            assert_eq!(results.entries.len(), 1);
            let item = &results.entries[0];
            assert!(!item.legacy);
            assert!(item.plan.completed && item.plan.steps[0].completed);
        }
        store.set_plan_today(id, false)?;
        store.update_plan(id, project, "其他工作", "其他", None)?;
        store.rename_project(project, "新名称")?;
        let store = Store::initialize(store.0)?;
        let page = store.search_today_history(None, None, "研发组", 30, 0)?;
        assert_eq!(page.entries[0].plan.title, "审查");
        assert!(!page.entries[0].plan.in_today);
        store.set_plan_today(id, true)?;
        let page = store.search_today_history(None, None, "", 30, 0)?;
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0].project_name, "新名称");
        store.delete_plan(id)?;
        assert!(
            store
                .search_today_history(None, None, "", 30, 0)?
                .entries
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn snapshots_freeze_across_dates_and_search_paginates() -> Result<()> {
        let store = Store::initialize(Connection::open_in_memory()?)?;
        let id = store.create_plan(INBOX, "开发", "原始", Some("2001-01-01"))?;
        Store::capture_day(&store.0, "2001-01-01", Capture::Day)?;
        store.update_plan(id, INBOX, "发布", "新记录", Some("2001-01-01"))?;
        store.complete_plan(id, true)?;
        let page = store.search_today_history(None, None, "", 1, 0)?;
        assert!(page.has_more && page.entries[0].plan.completed);
        let older = store.search_today_history(None, None, "", 1, 1)?;
        assert!(!older.has_more);
        assert_eq!(older.entries[0].plan.title, "开发");
        assert!(!older.entries[0].plan.completed);
        assert!(
            store
                .search_today_history(None, Some("2000-12-31"), "", 1, 0)?
                .entries
                .is_empty()
        );
        assert!(
            store
                .search_today_history(Some("2020-02-31"), None, "", 1, 0)
                .is_err()
        );
        assert!(
            store
                .search_today_history(Some("2020-01-02"), Some("2020-01-01"), "", 1, 0)
                .is_err()
        );
        assert!(store.search_today_history(None, None, "", 0, 0).is_err());
        Ok(())
    }

    #[test]
    fn step_edits_keep_the_current_snapshot_in_sync() -> Result<()> {
        let store = Store::initialize(Connection::open_in_memory()?)?;
        let id = store.create_plan(INBOX, "今日任务", "", Some(&today()))?;
        let step = store.create_step(id, "步骤一", "初稿")?;
        store.update_step(step, "步骤一", "定稿")?;
        assert_eq!(
            store
                .search_today_history(None, None, "定稿", 20, 0)?
                .entries
                .len(),
            1
        );
        store.delete_step(step)?;
        let page = store.search_today_history(None, None, "", 20, 0)?;
        assert!(page.entries[0].plan.steps.is_empty());
        assert!(
            store
                .search_today_history(None, None, "定稿", 20, 0)?
                .entries
                .is_empty()
        );
        assert!(store.delete_step(step).is_err());
        Ok(())
    }

    #[test]
    fn legacy_import_only_uses_positive_membership_evidence() -> Result<()> {
        let store = Store::initialize(Connection::open_in_memory()?)?;
        let id = store.create_plan(INBOX, "已加入", "旧版", None)?;
        let other = store.create_plan(INBOX, "已排除", "", Some("2002-02-02"))?;
        store
            .0
            .execute_batch("DROP TABLE today_history; PRAGMA user_version=2;")?;
        store.0.execute(
            "INSERT INTO plan_day_overrides VALUES (?1,'2002-02-02',1), (?2,'2002-02-02',0)",
            params![id, other],
        )?;
        let store = Store::initialize(store.0)?;
        store.set_plan_today(id, true)?;
        let page = store.search_today_history(None, Some("2002-02-02"), "", 30, 0)?;
        assert_eq!(page.entries.len(), 1);
        assert!(page.entries[0].legacy);
        assert_eq!(page.entries[0].plan.id, id);
        Ok(())
    }
}
