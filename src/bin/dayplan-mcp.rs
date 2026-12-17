use anyhow::{Context, Result, ensure};
use dayplan::store::{INBOX, Store, database_path};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

#[derive(Default, PartialEq)]
enum Session {
    #[default]
    New,
    Initializing,
    Ready,
}

#[derive(Deserialize)]
struct CreatePlan {
    project_id: Option<i64>,
    title: String,
    #[serde(default)]
    notes: String,
    due_date: Option<String>,
}

#[derive(Deserialize)]
struct UpdatePlan {
    plan_id: i64,
    project_id: i64,
    title: String,
    #[serde(default)]
    notes: String,
    due_date: Option<String>,
}

#[derive(Deserialize)]
struct HistorySearch {
    start_date: Option<String>,
    end_date: Option<String>,
    keyword: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
}

#[derive(Deserialize)]
struct ListPlans {
    project_id: Option<i64>,
    #[serde(default)]
    today_only: bool,
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name, "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required }
    })
}

fn tools() -> Value {
    let id = json!({"type":"integer","minimum":1});
    let title = json!({"type":"string","minLength":1,"maxLength":200});
    let notes = json!({"type":"string","description":"Work notes"});
    let due = json!({"type":["string","null"],"description":"Local date YYYY-MM-DD, or null"});
    let completed = json!({"type":"boolean"});
    json!({"tools": [
        tool("list_projects", "List projects. Project 1 is the default project (临时代办).", json!({}), &[]),
        tool("create_project", "Create a project.", json!({"name":title}), &["name"]),
        tool("rename_project", "Rename a project.", json!({"project_id":id,"name":title}), &["project_id","name"]),
        tool("list_plans", "List plans with work notes and steps. in_today reflects manual choices for the local day, otherwise due today or unfinished overdue. Set today_only to filter.",
            json!({"project_id":id,"today_only":{"type":"boolean"}}), &[]),
        tool("search_today_history", "Search read-only Today snapshots by inclusive local dates (YYYY-MM-DD) and text in projects, plans, steps and notes. Latest first. legacy=true means the content was reconstructed at upgrade. Includes removed plans.",
            json!({"start_date":{"type":"string"},"end_date":{"type":"string"},"keyword":{"type":"string"},
                   "limit":{"type":"integer","minimum":1,"maximum":100,"default":30},"offset":{"type":"integer","minimum":0}}), &[]),
        tool("get_plan", "Read one plan including notes and steps.", json!({"plan_id":id}), &["plan_id"]),
        tool("create_plan", "Create a plan. Omit project_id for the default project (临时代办).",
            json!({"project_id":id,"title":title,"notes":notes,"due_date":due}), &["title"]),
        tool("update_plan", "Replace a plan's project, title, notes and due date. Read the plan before editing to preserve values.",
            json!({"plan_id":id,"project_id":id,"title":title,"notes":notes,"due_date":due}), &["plan_id","project_id","title","notes","due_date"]),
        tool("set_plan_today", "Include or exclude an existing plan in Today for the current local day without changing its project, due date or completion.",
            json!({"plan_id":id,"included":{"type":"boolean"}}), &["plan_id","included"]),
        tool("set_plan_completed", "Complete or reopen a plan.", json!({"plan_id":id,"completed":completed}), &["plan_id","completed"]),
        tool("add_step", "Append a step to a plan.", json!({"plan_id":id,"title":title,"notes":notes}), &["plan_id","title"]),
        tool("update_step", "Replace the title and work notes of a step.", json!({"step_id":id,"title":title,"notes":notes}), &["step_id","title","notes"]),
        tool("set_step_completed", "Complete or reopen a step.", json!({"step_id":id,"completed":completed}), &["step_id","completed"])
    ]})
}

fn argument<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T> {
    let value = args
        .get(key)
        .with_context(|| format!("Missing argument: {key}"))?;
    serde_json::from_value(value.clone()).with_context(|| format!("Invalid argument: {key}"))
}

fn call(store: &Store, name: &str, args: &Value) -> Result<Value> {
    match name {
        "list_projects" => Ok(json!({"projects": store.projects()?})),
        "create_project" => {
            let name: String = argument(args, "name")?;
            Ok(json!({"project_id": store.create_project(&name)?}))
        }
        "rename_project" => {
            let name: String = argument(args, "name")?;
            store.rename_project(argument(args, "project_id")?, &name)?;
            Ok(json!({"ok": true}))
        }
        "list_plans" => {
            let args: ListPlans = serde_json::from_value(args.clone())?;
            Ok(json!({"plans": store.plans(args.project_id, args.today_only)?}))
        }
        "search_today_history" => {
            let args: HistorySearch = serde_json::from_value(args.clone())?;
            Ok(serde_json::to_value(store.search_today_history(
                args.start_date.as_deref(),
                args.end_date.as_deref(),
                args.keyword.as_deref().unwrap_or_default(),
                args.limit.unwrap_or(30),
                args.offset.unwrap_or(0),
            )?)?)
        }
        "get_plan" => Ok(json!({"plan": store.plan(argument(args, "plan_id")?)?})),
        "create_plan" => {
            let args: CreatePlan = serde_json::from_value(args.clone())?;
            let id = store.create_plan(
                args.project_id.unwrap_or(INBOX),
                &args.title,
                &args.notes,
                args.due_date.as_deref(),
            )?;
            Ok(json!({"plan": store.plan(id)?}))
        }
        "update_plan" => {
            let _: Option<String> = argument(args, "due_date")?;
            let _: String = argument(args, "notes")?;
            let args: UpdatePlan = serde_json::from_value(args.clone())?;
            store.update_plan(
                args.plan_id,
                args.project_id,
                &args.title,
                &args.notes,
                args.due_date.as_deref(),
            )?;
            Ok(json!({"plan": store.plan(args.plan_id)?}))
        }
        "set_plan_today" => {
            store.set_plan_today(argument(args, "plan_id")?, argument(args, "included")?)?;
            Ok(json!({"ok": true}))
        }
        "set_plan_completed" => {
            let id = argument(args, "plan_id")?;
            store.complete_plan(id, argument(args, "completed")?)?;
            Ok(json!({"plan": store.plan(id)?}))
        }
        "add_step" => {
            let title: String = argument(args, "title")?;
            let notes: String = args.get("notes").map_or_else(
                || Ok(String::new()),
                |value| serde_json::from_value(value.clone()),
            )?;
            Ok(json!({"step_id": store.create_step(argument(args, "plan_id")?, &title, &notes)?}))
        }
        "update_step" => {
            let title: String = argument(args, "title")?;
            let notes: String = argument(args, "notes")?;
            store.update_step(argument(args, "step_id")?, &title, &notes)?;
            Ok(json!({"ok": true}))
        }
        "set_step_completed" => {
            store.complete_step(argument(args, "step_id")?, argument(args, "completed")?)?;
            Ok(json!({"ok": true}))
        }
        _ => anyhow::bail!("Unknown tool: {name}"),
    }
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn request(store: &Store, session: &mut Session, input: &Value) -> Option<Value> {
    let id = &input["id"];
    let method = input["method"].as_str();
    if input["jsonrpc"] != "2.0"
        || method.is_none()
        || (input.get("id").is_some() && !id.is_string() && !id.is_i64() && !id.is_u64())
    {
        return Some(error(&Value::Null, -32600, "Invalid Request"));
    }
    let method = method.unwrap();
    if input.get("id").is_none() {
        if method == "notifications/initialized" && *session == Session::Initializing {
            *session = Session::Ready;
        }
        return None;
    }

    let params = &input["params"];
    let result = match method {
        "initialize" => {
            if *session != Session::New {
                return Some(error(id, -32600, "Already initialized"));
            }
            let Some(proposal) = params["protocolVersion"].as_str() else {
                return Some(error(id, -32602, "Missing protocolVersion"));
            };
            let protocol = if VERSIONS.contains(&proposal) {
                proposal
            } else {
                VERSIONS[0]
            };
            *session = Session::Initializing;
            json!({
                "protocolVersion": protocol,
                "serverInfo":{"name":"dayplan","version":env!("CARGO_PKG_VERSION")},
                "capabilities":{"tools":{}}
            })
        }
        "ping" => json!({}),
        _ if *session != Session::Ready => {
            return Some(error(id, -32002, "Server not initialized"));
        }
        "tools/list" => tools(),
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return Some(error(id, -32602, "Missing tool name"));
            };
            let empty = json!({});
            let args = params.get("arguments").unwrap_or(&empty);
            if !args.is_object() {
                return Some(error(id, -32602, "Tool arguments must be an object"));
            }
            match call(store, name, args) {
                Ok(value) => {
                    json!({"content":[{"type":"text","text":value.to_string()}],"structuredContent":value})
                }
                Err(err) => {
                    json!({"isError":true,"content":[{"type":"text","text":format!("{err:#}")}]})
                }
            }
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn main() -> Result<()> {
    let path = database_path()?;
    ensure!(!path.as_os_str().is_empty(), "DAYPLAN_DB cannot be empty");
    let store = Store::open(&path)?;
    let mut session = Session::default();
    let mut stdout = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str(&line) {
            Ok(value) => request(&store, &mut session, &value),
            Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
        };
        if let Some(value) = response {
            serde_json::to_writer(&mut stdout, &value)?;
            stdout.write_all(b"\n")?;
            stdout.flush()?;
        }
    }
    Ok(())
}
