//! CI en vivo: checks del último commit de la rama actual de cada repo vigilado (espejo de `services/ci.py`).
//!
//! Una sola consulta GraphQL por vuelta: cada 30 s con algo en curso, si no cada 2 min.

use serde_json::Value;

pub const BUSY: f64 = 25.0;
pub const CALM: f64 = 115.0;
pub const MAX_REPOS: usize = 15;
/// Tras avisar del CI de un repo, el aviso de CI de su PR se calla 10 min.
pub const TOLD_FOR: f64 = 600.0;
const BAD: [&str; 5] = ["FAILURE", "TIMED_OUT", "STARTUP_FAILURE", "ERROR", "ACTION_REQUIRED"];
const FIELDS: &str = "target { ... on Commit { oid url statusCheckRollup { contexts(first: 30) { nodes { \
  ... on CheckRun { name status conclusion detailsUrl steps(first: 60) { nodes { name conclusion } } } \
  ... on StatusContext { context state targetUrl } } } } } }";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Failed {
    pub check: String,
    pub step: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Item {
    pub slug: String,
    pub branch: String,
    pub oid: String,
    pub url: Option<String>,
    /// SUCCESS | FAILURE | PENDING
    pub state: String,
    pub done: u32,
    pub total: u32,
    pub failed: Option<Failed>,
}

/// Consulta para [(«owner/repo», rama)]. Nombres y rama van citados como JSON: admiten cualquier carácter.
pub fn build_query(targets: &[(String, String)]) -> String {
    let q = |s: &str| Value::from(s).to_string();
    let parts: Vec<String> = targets
        .iter()
        .enumerate()
        .map(|(i, (slug, branch))| {
            let (owner, name) = slug.split_once('/').unwrap_or((slug, ""));
            format!(
                "r{i}: repository(owner: {}, name: {}) {{ ref(qualifiedName: {}) {{ {FIELDS} }} }}",
                q(owner),
                q(name),
                q(&format!("refs/heads/{branch}"))
            )
        })
        .collect();
    format!("query {{ {} }}", parts.join(" "))
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(String::from)
}

/// Un repo de la respuesta, o None si el commit no tiene CI.
pub fn parse_ref(slug: &str, branch: &str, node: &Value) -> Option<Item> {
    let target = node.pointer("/ref/target")?;
    let checks: Vec<&Value> = target
        .pointer("/statusCheckRollup/contexts/nodes")
        .and_then(Value::as_array)?
        .iter()
        .filter(|c| c.is_object())
        .collect();
    let state = super::github::ci_state(Some(&Value::Array(checks.iter().map(|c| (*c).clone()).collect())))?;
    let result = |c: &Value| s(c, "conclusion").or_else(|| s(c, "state")).unwrap_or_default();
    let failed = checks.iter().find(|c| BAD.contains(&result(c).as_str())).map(|c| Failed {
        check: s(c, "name").or_else(|| s(c, "context")).unwrap_or_else(|| "CI".into()),
        step: c
            .pointer("/steps/nodes")
            .and_then(Value::as_array)
            .and_then(|st| st.iter().find(|x| BAD.contains(&x["conclusion"].as_str().unwrap_or(""))))
            .and_then(|x| s(x, "name")),
        url: s(c, "detailsUrl").or_else(|| s(c, "targetUrl")),
    });
    let done = checks
        .iter()
        .filter(|c| s(c, "conclusion").is_some() || matches!(result(c).as_str(), "SUCCESS") || BAD.contains(&result(c).as_str()))
        .count() as u32;
    Some(Item {
        slug: slug.into(),
        branch: branch.into(),
        oid: s(target, "oid").unwrap_or_default(),
        url: s(target, "url"),
        state,
        done,
        total: checks.len() as u32,
        failed,
    })
}

/// ¿Se avisa? Solo al terminar un commit nuevo o uno que estaba en curso; lo que ya había al arrancar, no.
pub fn finished(old: Option<&Item>, new: &Item) -> bool {
    new.state != "PENDING" && !old.is_some_and(|o| o.oid == new.oid && o.state == new.state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(checks: Value) -> Value {
        json!({"ref": {"target": {"oid": "abc", "url": "https://github.com/o/r/commit/abc",
            "statusCheckRollup": {"contexts": {"nodes": checks}}}}})
    }

    #[test]
    fn consulta_cita_rama() {
        let q = build_query(&[("o/r".into(), "fix/\"x\"".into())]);
        assert!(q.contains(r#"r0: repository(owner: "o", name: "r")"#));
        assert!(q.contains(r#"qualifiedName: "refs/heads/fix/\"x\"""#));
    }

    #[test]
    fn fallo_con_paso() {
        let n = node(json!([
            {"name": "lint", "status": "COMPLETED", "conclusion": "SUCCESS"},
            {"name": "test", "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": "https://x",
             "steps": {"nodes": [{"name": "setup", "conclusion": "SUCCESS"}, {"name": "cargo test", "conclusion": "FAILURE"}]}},
            {"name": "build", "status": "IN_PROGRESS", "conclusion": null}
        ]));
        let it = parse_ref("o/r", "main", &n).unwrap();
        assert_eq!(it.state, "FAILURE");
        assert_eq!((it.done, it.total), (2, 3));
        let f = it.failed.unwrap();
        assert_eq!((f.check.as_str(), f.step.as_deref(), f.url.as_deref()), ("test", Some("cargo test"), Some("https://x")));
    }

    #[test]
    fn sin_ci_y_avisos() {
        assert!(parse_ref("o/r", "main", &node(json!([]))).is_none());
        assert!(parse_ref("o/r", "main", &json!({"ref": null})).is_none());
        let run = parse_ref("o/r", "main", &node(json!([{"context": "ci/x", "state": "PENDING"}]))).unwrap();
        assert_eq!((run.state.as_str(), run.done), ("PENDING", 0));
        let ok = Item { state: "SUCCESS".into(), ..run.clone() };
        assert!(!finished(None, &run));
        assert!(finished(Some(&run), &ok));
        assert!(!finished(Some(&ok), &ok));
    }
}
