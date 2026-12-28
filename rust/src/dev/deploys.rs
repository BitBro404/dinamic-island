//! Despliegues recientes: parseo de GraphQL, filtros y transiciones para avisos.

use serde_json::Value;

use super::fmt::iso_ts;
use super::safety::safe_web_url;

const ACTIVE_STATES: [&str; 4] = ["IN_PROGRESS", "QUEUED", "PENDING", "WAITING"];
const DONE_STATES: [&str; 3] = ["SUCCESS", "FAILURE", "ERROR"];
const STUCK_AFTER: i64 = 45 * 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Deploy {
    pub id: String,
    pub repo: String,
    pub name: String,
    pub env: String,
    pub project: String,
    pub state: String,
    pub created: f64,
    pub changed: f64,
    pub url: String,
    pub commit: String,
    pub by: String,
}

fn text(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
}

/// Enlace seguro del despliegue: log, web informada o lista de despliegues del repo.
pub fn deploy_url(status: Option<&Value>, repo: &str) -> String {
    if let Some(st) = status {
        for key in ["logUrl", "environmentUrl"] {
            if let Some(url) = text(st.get(key)) {
                if safe_web_url(url) {
                    return url.to_string();
                }
            }
        }
    }
    format!("https://github.com/{repo}/deployments")
}

/// Nodo de GraphQL → despliegue.
pub fn item(repo: &str, node: &Value, now: i64) -> Option<Deploy> {
    let id = text(node.get("id"))?.to_string();
    let status = node.get("latestStatus");
    let env = text(node.get("environment")).unwrap_or("");
    let (project, environment) = env.split_once(" / ").map_or(("", env), |(p, e)| (p, e));
    let created_at = text(node.get("createdAt")).unwrap_or("");
    let changed_at = text(status.and_then(|s| s.get("createdAt"))).unwrap_or(created_at);
    let commit = text(node.pointer("/commit/messageHeadline")).unwrap_or("");
    Some(Deploy {
        id,
        repo: repo.to_string(),
        name: repo.rsplit('/').next().unwrap_or(repo).to_string(),
        env: environment.to_string(),
        project: project.to_string(),
        state: text(status.and_then(|s| s.get("state")))
            .or_else(|| text(node.get("state")))
            .filter(|s| !s.is_empty())
            .unwrap_or("PENDING")
            .to_string(),
        created: iso_ts(Some(created_at), now) as f64,
        changed: iso_ts(Some(changed_at), now) as f64,
        url: deploy_url(status, repo),
        commit: commit.chars().take(80).collect(),
        by: text(node.pointer("/creator/login"))
            .unwrap_or("")
            .to_string(),
    })
}

/// Un despliegue activo demasiado tiempo es probable que esté trabado.
pub fn stuck(d: &Deploy, now: i64) -> bool {
    ACTIVE_STATES.contains(&d.state.as_str()) && now as f64 - d.created > STUCK_AFTER as f64
}

/// Activos (no trabados), del más viejo al más nuevo.
pub fn active(items: &[Deploy], now: i64) -> Vec<Deploy> {
    let mut out: Vec<Deploy> = items
        .iter()
        .filter(|d| ACTIVE_STATES.contains(&d.state.as_str()) && !stuck(d, now))
        .cloned()
        .collect();
    out.sort_by(|a, b| a.created.total_cmp(&b.created));
    out
}

/// Terminados (o trabados), del más reciente al más viejo.
pub fn recent(items: &[Deploy], n: usize, now: i64) -> Vec<Deploy> {
    let mut out: Vec<Deploy> = items
        .iter()
        .filter(|d| !ACTIVE_STATES.contains(&d.state.as_str()) || stuck(d, now))
        .cloned()
        .collect();
    out.sort_by(|a, b| b.changed.total_cmp(&a.changed));
    out.truncate(n);
    out
}

/// Evento que debe avisarse al actualizar (`start` / `done`), si hay cambio respetable.
pub fn transition(
    old: Option<&Deploy>,
    new: &Deploy,
    now: i64,
    loading: bool,
) -> Option<&'static str> {
    if loading {
        return None;
    }
    let was_active = old.is_some_and(|o| ACTIVE_STATES.contains(&o.state.as_str()));
    let fresh_done = old.is_none() && now as f64 - new.changed < 600.0;
    if DONE_STATES.contains(&new.state.as_str()) && (was_active || fresh_done) {
        return Some("done");
    }
    if ACTIVE_STATES.contains(&new.state.as_str()) && old.is_none() {
        return Some("start");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estados() {
        let d = Deploy {
            id: "D".into(),
            repo: "o/r".into(),
            name: "r".into(),
            env: "api".into(),
            project: "PROD".into(),
            state: "SUCCESS".into(),
            created: 100.0,
            changed: 100.0,
            url: "u".into(),
            commit: "c".into(),
            by: "ana".into(),
        };
        assert!(!stuck(&d, 100));
        assert_eq!(transition(None, &d, 100, false), Some("done"));
    }
}
