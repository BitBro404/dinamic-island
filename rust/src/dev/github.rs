//! PR de GitHub: parseo GraphQL, texto de las filas, acciones con `gh` y consultas validadas.

use serde_json::Value;

use super::fmt::{ago_long, iso_ts};
use super::ghaccounts::token_env;

const FIELDS: &str = "... on PullRequest { id number title url isDraft updatedAt mergedAt reviewDecision headRefName repository { nameWithOwner } \
                      author { login } commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } }";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pr {
    pub id: String,
    pub num: u64,
    pub title: String,
    pub url: String,
    pub repo: String,
    pub author: String,
    pub draft: bool,
    pub updated: i64,
    pub merged: Option<i64>,
    pub review: Option<String>,
    pub ci: Option<String>,
    /// Rama de la PR.
    pub head: String,
}

/// Repo de la cuenta en GitHub, para clonarlo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remote {
    pub slug: String,
    pub desc: String,
    pub private: bool,
    pub archived: bool,
    pub pushed: i64,
}

/// Los 100 con actividad más reciente: propios, de tus organizaciones y en los que colaboras.
pub const REPOS_API: &str = "user/repos?per_page=100&sort=pushed";

pub fn parse_repos(v: &Value, now: i64) -> Vec<Remote> {
    let flag = |r: &Value, k: &str| r.get(k).and_then(Value::as_bool).unwrap_or(false);
    let Some(list) = v.as_array() else { return Vec::new() };
    list.iter()
        .filter_map(|r| {
            let slug = text(r.get("full_name")).filter(|s| valid_slug(s))?;
            Some(Remote {
                slug: slug.into(),
                desc: text(r.get("description")).unwrap_or_default().trim().into(),
                private: flag(r, "private"),
                archived: flag(r, "archived"),
                pushed: iso_ts(text(r.get("pushed_at")), now),
            })
        })
        .collect()
}

/// Los que no tienen copia en ninguno de estos repos locales (GitHub no distingue mayúsculas).
pub fn without_copy<'a>(repos: &'a [Remote], local: &[&str]) -> Vec<&'a Remote> {
    repos.iter().filter(|r| !local.iter().any(|l| l.eq_ignore_ascii_case(&r.slug))).collect()
}

/// Detalle de una PR (`gh pr view --json PR_FIELDS`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrDetail {
    pub repo: String,
    pub num: u64,
    pub title: String,
    pub body: String,
    pub author: String,
    /// OPEN | MERGED | CLOSED
    pub state: String,
    pub draft: bool,
    /// APPROVED | CHANGES_REQUESTED | REVIEW_REQUIRED | ""
    pub review: String,
    pub base: String,
    pub head: String,
    pub additions: u64,
    pub deletions: u64,
    pub files: u64,
    pub url: String,
    /// (nombre, SUCCESS | FAILURE | PENDING…)
    pub checks: Vec<(String, String)>,
    /// (autor, APPROVED | CHANGES_REQUESTED | COMMENTED…), la última de cada uno
    pub reviews: Vec<(String, String)>,
}

pub const PR_FIELDS: &str =
    "title,body,author,state,isDraft,reviewDecision,baseRefName,headRefName,additions,deletions,changedFiles,url,statusCheckRollup,reviews";

pub fn parse_pr_view(repo: &str, num: u64, v: &Value) -> Option<PrDetail> {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let n = |k: &str| v[k].as_u64().unwrap_or(0);
    let title = s("title");
    if title.is_empty() {
        return None;
    }
    let checks = v["statusCheckRollup"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            // CheckRun trae name+conclusion/status; StatusContext trae context+state
            let name = c["name"].as_str().or(c["context"].as_str()).unwrap_or("?").to_string();
            let st = c["conclusion"].as_str().filter(|x| !x.is_empty()).or(c["state"].as_str()).or(c["status"].as_str()).unwrap_or("PENDING");
            (name, st.to_uppercase())
        })
        .collect();
    let mut reviews: Vec<(String, String)> = Vec::new();
    for r in v["reviews"].as_array().into_iter().flatten() {
        let who = r["author"]["login"].as_str().unwrap_or("?").to_string();
        let st = r["state"].as_str().unwrap_or("").to_string();
        reviews.retain(|(w, _)| *w != who);
        reviews.push((who, st));
    }
    Some(PrDetail {
        repo: repo.into(),
        num,
        title,
        body: s("body"),
        author: v["author"]["login"].as_str().unwrap_or("").into(),
        state: s("state"),
        draft: v["isDraft"].as_bool().unwrap_or(false),
        review: s("reviewDecision"),
        base: s("baseRefName"),
        head: s("headRefName"),
        additions: n("additions"),
        deletions: n("deletions"),
        files: n("changedFiles"),
        url: s("url"),
        checks,
        reviews,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxItem {
    pub key: String,
    pub title: String,
    pub repo: String,
    pub kind: String,
    pub reason: String,
    pub url: String,
    pub updated: i64,
}

fn text(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
}

/// URL web de una notificación de la API (las PR usan `/pull`, no `/pulls`).
pub fn html_url(api_url: Option<&str>, repo: Option<&str>) -> String {
    let prefix = "https://api.github.com/repos/";
    let Some(url) = api_url else {
        return repo.map_or_else(
            || "https://github.com/notifications".into(),
            |r| format!("https://github.com/{r}"),
        );
    };
    let Some(rest) = url.strip_prefix(prefix) else {
        return repo.map_or_else(
            || "https://github.com/notifications".into(),
            |r| format!("https://github.com/{r}"),
        );
    };
    let mut parts: Vec<&str> = rest.split('/').collect();
    if parts.len() >= 4 && parts[2] == "pulls" {
        parts[2] = "pull";
    } else if parts.len() >= 4 && parts[2] == "commits" {
        parts[2] = "commit";
    } else if parts.len() >= 4 && parts[2] == "releases" {
        return format!("https://github.com/{}/{}/releases", parts[0], parts[1]);
    }
    format!("https://github.com/{}", parts.join("/"))
}

/// Notificación de la API → fila de la bandeja.
pub fn inbox_item(raw: &Value, now: i64) -> InboxItem {
    let subj = raw.get("subject");
    let repo = text(raw.pointer("/repository/full_name")).unwrap_or("");
    let kind = text(subj.and_then(|s| s.get("type"))).unwrap_or("");
    let reason = text(raw.get("reason")).unwrap_or("");
    let kinds = [
        ("PullRequest", "PR"),
        ("Issue", "Issue"),
        ("Commit", "Commit"),
        ("Release", "Release"),
        ("Discussion", "Discusión"),
        ("CheckSuite", "CI"),
        ("WorkflowRun", "CI"),
    ];
    let reasons = [
        ("review_requested", "te piden revisión"),
        ("mention", "te mencionaron"),
        ("team_mention", "mencionan a tu equipo"),
        ("assign", "te asignaron"),
        ("author", "novedad en lo tuyo"),
        ("comment", "nuevo comentario"),
        ("state_change", "cambió de estado"),
        ("ci_activity", "actividad de CI"),
        ("subscribed", "repo que sigues"),
        ("manual", "hilo que sigues"),
        ("security_alert", "alerta de seguridad"),
        ("invitation", "invitación"),
    ];
    let translate = |pairs: &[(&str, &str)], key: &str| -> String {
        pairs
            .iter()
            .find(|(k, _)| *k == key)
            .map_or_else(|| key.to_string(), |(_, v)| (*v).to_string())
    };
    let id = text(raw.get("id")).unwrap_or("");
    let updated_at = text(raw.get("updated_at")).unwrap_or("");
    InboxItem {
        key: format!("{id}@{updated_at}"),
        title: text(subj.and_then(|s| s.get("title")))
            .filter(|t| !t.is_empty())
            .unwrap_or("(sin título)")
            .to_string(),
        repo: repo.to_string(),
        kind: translate(&kinds, kind),
        reason: translate(&reasons, reason),
        url: html_url(text(subj.and_then(|s| s.get("url"))), Some(repo)),
        updated: iso_ts(Some(updated_at), now),
    }
}

/// Estado agregado de CI: fallo manda sobre pendiente, y pendiente sobre éxito.
pub fn ci_state(rollup: Option<&Value>) -> Option<String> {
    let mut states: Vec<String> = Vec::new();
    let mut add = |v: &Value| {
        let st = text(v.get("conclusion"))
            .or_else(|| text(v.get("state")))
            .or_else(|| text(v.get("status")))
            .unwrap_or("")
            .to_ascii_uppercase();
        if !states.contains(&st) {
            states.push(st);
        }
    };
    match rollup {
        Some(Value::Array(items)) => items.iter().for_each(add),
        Some(v @ Value::Object(_)) => add(v),
        _ => {}
    }
    if states.is_empty() {
        return None;
    }
    if states.iter().any(|s| {
        matches!(
            s.as_str(),
            "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED"
        )
    }) {
        return Some("FAILURE".into());
    }
    if states.iter().any(|s| {
        matches!(
            s.as_str(),
            "PENDING" | "IN_PROGRESS" | "QUEUED" | "EXPECTED" | "WAITING" | ""
        )
    }) {
        return Some("PENDING".into());
    }
    Some("SUCCESS".into())
}

/// Método de fusión permitido por el repo: merge, si no squash, si no rebase.
pub fn merge_flag(info: Option<&Value>) -> &'static str {
    for (key, flag) in [
        ("mergeCommitAllowed", "--merge"),
        ("squashMergeAllowed", "--squash"),
        ("rebaseMergeAllowed", "--rebase"),
    ] {
        let allowed = info
            .and_then(|v| v.get(key))
            .and_then(Value::as_bool)
            .unwrap_or(key == "mergeCommitAllowed");
        if allowed {
            return flag;
        }
    }
    "--merge"
}

/// Nodo de GraphQL → PR, o None si faltan campos imprescindibles.
pub fn parse_pr(node: &Value, now: i64) -> Option<Pr> {
    let id = text(node.get("id"))?.to_string();
    let num = node.get("number")?.as_u64()?;
    let title = text(node.get("title"))?.to_string();
    let url = text(node.get("url"))?.to_string();
    let repo = text(node.pointer("/repository/nameWithOwner"))?.to_string();
    let ci = node
        .pointer("/commits/nodes/0/commit/statusCheckRollup/state")
        .and_then(Value::as_str)
        .map(str::to_string);
    Some(Pr {
        id,
        num,
        title,
        url,
        repo,
        author: text(node.pointer("/author/login"))
            .unwrap_or("")
            .to_string(),
        draft: node
            .get("isDraft")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        updated: iso_ts(text(node.get("updatedAt")), now),
        merged: text(node.get("mergedAt")).map(|s| iso_ts(Some(s), now)),
        review: text(node.get("reviewDecision")).map(str::to_string),
        ci,
        head: text(node.get("headRefName")).unwrap_or("").to_string(),
    })
}

/// Texto secundario y color de una PR.
pub fn describe(p: &Pr, mine: bool, now: i64) -> (String, Option<&'static str>) {
    let mut bits = vec![format!("{}#{}", p.repo, p.num)];
    if let Some(merged) = p.merged {
        return (
            format!("{} · fusionada {}", bits.join(" · "), ago_long(merged, now)),
            None,
        );
    }
    if !mine && !p.author.is_empty() {
        bits.push(p.author.clone());
    }
    if p.draft {
        bits.push("Borrador".into());
    }
    if let Some(ci) = &p.ci {
        let label = match ci.as_str() {
            "SUCCESS" => Some("✓ CI"),
            "FAILURE" | "ERROR" => Some("✗ CI"),
            "PENDING" | "EXPECTED" => Some("● CI en curso"),
            _ => None,
        };
        if let Some(label) = label {
            bits.push(label.into());
        }
    }
    if mine {
        if let Some(rv) = &p.review {
            let label = match rv.as_str() {
                "APPROVED" => Some("Aprobada"),
                "CHANGES_REQUESTED" => Some("Cambios pedidos"),
                "REVIEW_REQUIRED" => Some("Falta revisión"),
                _ => None,
            };
            if let Some(label) = label {
                bits.push(label.into());
            }
        }
    }
    bits.push(ago_long(p.updated, now));
    let accent = if matches!(p.ci.as_deref(), Some("FAILURE" | "ERROR")) {
        Some("red")
    } else if p.review.as_deref() == Some("CHANGES_REQUESTED") {
        Some("orange")
    } else if mine
        && p.review.as_deref() == Some("APPROVED")
        && matches!(p.ci.as_deref(), None | Some("SUCCESS"))
    {
        Some("green")
    } else {
        None
    };
    (bits.join(" · "), accent)
}

/// argv de `gh` para una acción de PR. El token nunca aparece aquí.
pub fn pr_action_argv(
    p: &Pr,
    action: &str,
    body: &str,
    repo_info: Option<&Value>,
) -> Option<Vec<String>> {
    let n = p.num.to_string();
    let repo = &p.repo;
    let argv = match action {
        "approve" => {
            let mut a = vec![
                "gh".into(),
                "pr".into(),
                "review".into(),
                n,
                "-R".into(),
                repo.clone(),
                "--approve".into(),
            ];
            if !body.is_empty() {
                a.extend(["-b".into(), body.to_string()]);
            }
            a
        }
        "changes" => vec![
            "gh".into(),
            "pr".into(),
            "review".into(),
            n,
            "-R".into(),
            repo.clone(),
            "--request-changes".into(),
            "-b".into(),
            if body.is_empty() {
                "Pido cambios".into()
            } else {
                body.to_string()
            },
        ],
        "merge" => vec![
            "gh".into(),
            "pr".into(),
            "merge".into(),
            n,
            "-R".into(),
            repo.clone(),
            merge_flag(repo_info).into(),
        ],
        "close" => {
            let mut a = vec![
                "gh".into(),
                "pr".into(),
                "close".into(),
                n,
                "-R".into(),
                repo.clone(),
            ];
            if !body.is_empty() {
                a.extend(["-c".into(), body.to_string()]);
            }
            a
        }
        _ => return None,
    };
    Some(argv)
}

/// Mensaje al terminar cada acción.
pub fn action_done(action: &str) -> Option<&'static str> {
    match action {
        "approve" => Some("Aprobada"),
        "changes" => Some("Cambios pedidos"),
        "merge" => Some("Fusionada"),
        "close" => Some("Cerrada"),
        _ => None,
    }
}

/// Usuario de GitHub válido para interpolarlo dentro de una consulta GraphQL.
pub fn valid_login(login: &str) -> bool {
    let b = login.as_bytes();
    !b.is_empty()
        && b.len() <= 39
        && b[0].is_ascii_alphanumeric()
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
}

/// `owner/repo` válido para interpolarlo en GraphQL o en una URL.
pub fn valid_slug(slug: &str) -> bool {
    let Some((owner, repo)) = slug.split_once('/') else {
        return false;
    };
    !owner.is_empty()
        && owner.len() <= 39
        && owner.starts_with(|c: char| c.is_ascii_alphanumeric())
        && owner
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        && !repo.is_empty()
        && repo.len() <= 100
        && repo != "."
        && repo != ".."
        && repo
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

/// Consulta de PR propias, revisadas, ajenas y fusionadas; None si algo no se puede validar.
pub fn pr_query(login: &str, repos: &[String], since: &str) -> Option<String> {
    if !valid_login(login)
        || since.len() != 10
        || !since.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
        || !repos.iter().all(|r| valid_slug(r))
    {
        return None;
    }
    let theirs = if repos.is_empty() {
        String::new()
    } else {
        let repos = repos
            .iter()
            .map(|r| format!("repo:{r}"))
            .collect::<Vec<_>>()
            .join(" ");
        format!("theirs: search(query: \"is:pr is:open archived:false -author:{login} {repos}\", type: ISSUE, first: 25) {{ nodes {{ {FIELDS} }} }} ")
    };
    Some(format!(
        "query {{ {theirs}mine: search(query: \"is:pr is:open archived:false author:{login}\", type: ISSUE, first: 25) {{ nodes {{ {FIELDS} }} }} \
         review: search(query: \"is:pr is:open archived:false review-requested:{login}\", type: ISSUE, first: 25) {{ nodes {{ {FIELDS} }} }} \
         merged: search(query: \"is:pr is:merged author:{login} merged:>={since}\", type: ISSUE, first: 10) {{ nodes {{ {FIELDS} }} }} }}"
    ))
}

/// Consulta de permisos y métodos de fusión de los repos vigilados.
pub fn access_query(repos: &[String]) -> Option<String> {
    if !repos.iter().all(|r| valid_slug(r)) {
        return None;
    }
    let parts = repos
        .iter()
        .enumerate()
        .map(|(i, slug)| {
            let (owner, name) = slug.split_once('/').unwrap_or(("", ""));
            format!("r{i}: repository(owner: \"{owner}\", name: \"{name}\") {{ viewerPermission mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed }}")
        })
        .collect::<Vec<_>>()
        .join(" ");
    Some(format!("query {{ {parts} }}"))
}

/// Entorno del hijo con el token de esta cuenta, nunca en argv.
pub fn gh_env(token: Option<&str>) -> Vec<(String, String)> {
    token.map(token_env).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repos_para_clonar() {
        let v = serde_json::json!([
            {"full_name": "Ana/web", "description": "Mi web", "private": true, "archived": false, "pushed_at": "2026-11-22T10:00:00Z"},
            {"full_name": "ana/api", "description": null, "pushed_at": null},
            {"full_name": "--upload-pack=x/y"}, {"full_name": "ana/.."}, {}
        ]);
        let r = parse_repos(&v, 42);
        assert_eq!(r.len(), 2); // lo que no es un «owner/repo» válido no llega a la orden
        assert_eq!((r[0].desc.as_str(), r[0].private, r[0].pushed), ("Mi web", true, 1_795_341_600));
        assert_eq!((r[1].desc.as_str(), r[1].private), ("", false));
        assert_eq!(without_copy(&r, &["ana/WEB"]), vec![&r[1]]);
        assert!(parse_repos(&serde_json::json!({"message": "x"}), 0).is_empty());
    }

    #[test]
    fn consultas_validadas() {
        assert!(valid_login("BitBro404"));
        assert!(!valid_login("ana\" is:pr"));
        assert!(valid_slug("o/r.repo_x"));
        assert!(!valid_slug("o/r\"}"));
        assert!(pr_query("ana\" is:pr", &[], "2026-11-15").is_none());
        assert!(access_query(&["o/r\"}".into()]).is_none());
        // los resultados de `search` son una unión: los campos van dentro de `... on PullRequest`
        let q = pr_query("ana", &[], "2026-11-15").unwrap();
        assert_eq!(q.matches("nodes { ... on PullRequest {").count(), 3);
    }
}

#[cfg(test)]
mod detail_tests {
    use super::*;

    #[test]
    fn detalle_de_pr() {
        let v: Value = serde_json::json!({
            "title": "Arreglo", "body": "texto", "author": {"login": "ana"}, "state": "OPEN", "isDraft": false,
            "reviewDecision": "CHANGES_REQUESTED", "baseRefName": "main", "headRefName": "feat",
            "additions": 10, "deletions": 2, "changedFiles": 3, "url": "https://github.com/o/r/pull/7",
            "statusCheckRollup": [{"name": "build", "conclusion": "SUCCESS", "status": "COMPLETED"}, {"context": "ci/x", "state": "PENDING"}],
            "reviews": [{"author": {"login": "bob"}, "state": "COMMENTED"}, {"author": {"login": "bob"}, "state": "APPROVED"}]
        });
        let d = parse_pr_view("o/r", 7, &v).unwrap();
        assert_eq!((d.author.as_str(), d.head.as_str(), d.files), ("ana", "feat", 3));
        assert_eq!(d.checks, vec![("build".into(), "SUCCESS".into()), ("ci/x".into(), "PENDING".into())]);
        assert_eq!(d.reviews, vec![("bob".into(), "APPROVED".into())]);
        assert!(parse_pr_view("o/r", 7, &serde_json::json!({})).is_none());
    }
}
