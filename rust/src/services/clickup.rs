//! Tus tareas abiertas de ClickUp, leídas con Claude (`claude_read`). Solo lectura.

use super::claude_read::{self as reader, text, Source};
pub use super::claude_read::{find, Error};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

/// La única herramienta permitida.
pub const TOOL: &str = "mcp__claude_ai_ClickUp__clickup_filter_tasks";

const PROMPT: &str = "Call the ClickUp filter tasks tool exactly once with assignees [\"me\"], \
fields [\"status\",\"priority\",\"due_date\",\"date_updated\",\"list\"], order_by \"updated\". Then reply only: ok";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub name: String,
    pub status: String,
    pub priority: Option<String>,
    pub list: String,
    pub url: Option<String>,
    /// Vencimiento, en segundos epoch.
    pub due: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    pub tasks: Vec<Task>,
    /// Hay más de las que caben en una respuesta (unas 100).
    pub more: bool,
}

impl Source for List {
    const TOOL: &'static str = TOOL;
    const NAME: &'static str = "ClickUp";
    const FILE: &'static str = "clickup.json";
    const EVERY: f64 = 300.0;

    fn prompt() -> String {
        PROMPT.into()
    }

    fn read(data: &Value) -> Option<Self> {
        let tasks = data["tasks"].as_array()?;
        Some(Self { tasks: tasks.iter().filter_map(task).collect(), more: data["has_more"] == true })
    }
}

pub type Feed = reader::Feed<List>;

pub fn args(exclude: &[String]) -> Vec<String> {
    reader::args(TOOL, exclude)
}

pub fn parse(out: &str) -> Result<List, Error> {
    reader::parse(out)
}

pub fn fetch(bin: &Path, cwd: &Path, exclude: &mut Vec<String>, limit: Duration) -> Result<List, Error> {
    reader::fetch(bin, cwd, exclude, limit)
}

/// («vence hoy», color) de un vencimiento.
pub fn due_text(due: i64, now: f64) -> (String, Option<&'static str>) {
    use crate::services::daytasks::day;
    let (d, today) = (day(due as f64), day(now)); // AAAA-MM-DD se compara como texto
    let date = crate::fmt::fecha_corta(due as f64);
    if d < today {
        (format!("venció el {date}"), Some("red"))
    } else if d == today {
        ("vence hoy".into(), Some("orange"))
    } else if d == day(now + 86_400.0) {
        ("vence mañana".into(), None)
    } else {
        (format!("vence el {date}"), None)
    }
}

fn task(v: &Value) -> Option<Task> {
    let (id, name) = (text(v, "id"), text(v, "name"));
    let valid = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    (valid && !name.is_empty()).then(|| Task {
        id,
        name,
        status: text(v, "status"),
        priority: Some(text(v, "priority")).filter(|p| !p.is_empty()),
        list: text(&v["list"], "name"),
        url: Some(text(v, "url")).filter(|u| u.starts_with("https://app.clickup.com/")),
        due: v["due_date"].as_str().and_then(|ms| ms.parse::<i64>().ok()).map(|ms| ms / 1000),
    })
}
