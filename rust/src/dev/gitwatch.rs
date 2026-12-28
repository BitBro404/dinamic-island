//! Repositorios git vigilados: parsers, estado, ramas, PR y endurecimiento de git.

use std::fs;
use std::path::PathBuf;

use super::fmt::iso_ts;
use super::safety::quote_component;

const US: char = '\u{1f}';
const RS: char = '\u{1e}';
pub const DEPTH: u8 = 4;
pub const COMMITS_MAX: usize = 15;

const SKIP: [&str; 15] = [
    "node_modules",
    ".venv",
    "venv",
    "env",
    "__pycache__",
    "dist",
    "build",
    "vendor",
    "target",
    ".next",
    ".cache",
    ".idea",
    ".vscode",
    "uploads",
    ".git",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub author: String,
    pub ts: Option<i64>,
    pub subject: String,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stash {
    pub ref_name: String,
    pub sha: String,
    pub branch: Option<String>,
    pub msg: String,
    pub ts: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub remote: bool,
    pub ts: i64,
    pub subject: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoStatus {
    pub path: String,
    pub name: String,
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub staged: u32,
    pub modified: u32,
    pub untracked: u32,
    pub conflicts: u32,
    pub stash: u32,
    pub last_ts: Option<i64>,
    pub last_msg: String,
    pub error: Option<String>,
    pub remote: Option<String>,
    pub slug: Option<String>,
    pub merging: bool,
    pub conflict_files: Vec<String>,
    /// Tipo de proyecto («Vite», «Rust»…).
    pub kind: Option<String>,
}

/// Ruta con `~` resuelto y absoluta.
pub fn expand(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        return PathBuf::from(home()).join(rest);
    }
    PathBuf::from(p)
}

/// Ruta del home acortada como `~`.
pub fn short(p: &str) -> String {
    let home = home();
    if p == home {
        "~".into()
    } else if let Some(rest) = p.strip_prefix(&format!("{home}/")) {
        format!("~/{rest}")
    } else {
        p.to_string()
    }
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

/// Repos en `folder` (o el propio folder), sin entrar en dependencias ni en otros repos.
pub fn find_repos(folder: &str, depth: u8) -> Vec<String> {
    let root = expand(folder);
    if root.join(".git").exists() {
        return vec![root.to_string_lossy().into_owned()];
    }
    if depth == 0 {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && !SKIP.contains(&name.as_ref())
        })
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    let mut out = Vec::new();
    for dir in dirs {
        out.extend(find_repos(&dir.to_string_lossy(), depth - 1));
    }
    out
}

/// `owner/repo` de un remoto de GitHub, o None si no es de GitHub o no es seguro.
pub fn github_slug(url: &str) -> Option<String> {
    let marker = "github.com";
    let i = url.find(marker)?;
    let after = &url[i + marker.len()..];
    if !after.starts_with(':') && !after.starts_with('/') {
        return None;
    }
    let rest = after.trim_start_matches([':', '/']);
    let (owner, repo_part) = rest.split_once('/')?;
    if owner.is_empty()
        || owner.len() > 39
        || !owner.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !owner
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return None;
    }
    let repo = repo_part
        .trim_end_matches('/')
        .strip_suffix(".git")
        .unwrap_or(repo_part.trim_end_matches('/'));
    if repo.is_empty()
        || repo.len() > 100
        || repo == "."
        || repo == ".."
        || !repo
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
    {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

/// Pares `GIT_CONFIG_KEY_*` / `GIT_CONFIG_VALUE_*` para el entorno del hijo.
/// El token se entrega por variable de entorno del helper; nunca en argv ni en la config.
pub fn auth_pairs(token: Option<&str>, user: bool) -> Vec<(String, String)> {
    let mut pairs = vec![("core.fsmonitor".to_string(), "false".to_string())];
    if !user {
        pairs.extend([
            ("core.hooksPath".into(), "/dev/null".into()),
            ("protocol.ext.allow".into(), "never".into()),
            ("protocol.file.allow".into(), "never".into()),
        ]);
    }
    if token.is_some() {
        const HELPER: &str = "!f() { test \"$1\" = get || exit 0; echo username=x-access-token; echo \"password=$ISLA_GH_TOKEN\"; }; f";
        pairs.push(("credential.https://github.com.helper".into(), String::new()));
        pairs.push(("credential.https://github.com.helper".into(), HELPER.into()));
    }
    pairs
}

/// Entorno para ejecutar git: desactiva hooks/protocolos en scanned automáticos y entrega el token por entorno.
pub fn auth_env(token: Option<&str>, user: bool) -> Vec<(String, String)> {
    let pairs = auth_pairs(token, user);
    let mut env = vec![
        ("GIT_TERMINAL_PROMPT".into(), "0".into()),
        ("GIT_ASKPASS".into(), "true".into()),
        ("LC_ALL".into(), "C".into()),
        (
            "GIT_SSH_COMMAND".into(),
            "ssh -o BatchMode=yes -o ConnectTimeout=8".into(),
        ),
        ("GIT_CONFIG_COUNT".into(), pairs.len().to_string()),
    ];
    for (i, (k, v)) in pairs.iter().enumerate() {
        env.push((format!("GIT_CONFIG_KEY_{i}"), k.clone()));
        env.push((format!("GIT_CONFIG_VALUE_{i}"), v.clone()));
    }
    if let Some(token) = token {
        env.push(("ISLA_GH_TOKEN".into(), token.to_string()));
    }
    env
}

/// argv fijo de git: sin opciones nuevas y con la carpeta como parámetro separado.
pub fn git_argv(repo: &str, args: &[&str]) -> Vec<String> {
    let mut argv = vec!["git".to_string(), "-C".into(), repo.to_string()];
    argv.extend(args.iter().map(|s| (*s).to_string()));
    argv
}

/// Solo remotos de red: las rutas locales, `file://` y `ext::` pueden ejecutar uploadpack.
pub fn network_remote(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') {
        return false;
    }
    if let Some((scheme, rest)) = url.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        return matches!(scheme.as_str(), "http" | "https" | "ssh" | "git")
            && !rest.is_empty()
            && !rest.starts_with('/')
            && !rest.chars().next().is_some_and(char::is_whitespace);
    }
    let Some((prefix, path)) = url.split_once(':') else {
        return false;
    };
    if path.is_empty() || path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    if let Some((user, host)) = prefix.split_once('@') {
        return !user.is_empty()
            && host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
            && host.contains('.');
    }
    prefix.contains('.')
        && prefix
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
}

/// `git log --format=%h%x1f%an%x1f%ct%x1f%s%x1f%b%x1e`.
pub fn parse_log(out: &str) -> Vec<Commit> {
    out.split(RS)
        .filter_map(|rec| {
            let parts: Vec<&str> = rec.trim_matches(['\n', '\r']).split(US).collect();
            if parts.len() < 4 || parts[0].is_empty() {
                return None;
            }
            Some(Commit {
                sha: parts[0].to_string(),
                author: parts[1].to_string(),
                ts: parts[2].parse().ok(),
                subject: parts[3].to_string(),
                body: parts.get(4).unwrap_or(&"").trim().to_string(),
            })
        })
        .collect()
}

/// Commit hecho hoy en esta copia del repo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DayCommit {
    pub sha: String,
    pub subject: String,
}

/// `git log -g --format=%gs%x1f%h%x1f%s HEAD`: solo lo que se confirmó aquí, del más viejo al más nuevo.
/// Un «amend» sustituye al commit anterior, y rehacer uno con el mismo título deja solo el último.
pub fn parse_day_commits(out: &str) -> Vec<DayCommit> {
    let mut commits: Vec<DayCommit> = Vec::new();
    let mut amended = false;
    for line in out.lines() {
        let mut f = line.split(US);
        let (Some(how), Some(sha), Some(subject)) = (f.next(), f.next(), f.next()) else { continue };
        let replaced = std::mem::replace(&mut amended, how.starts_with("commit (amend)"));
        if how.starts_with("commit") && !replaced && !commits.iter().any(|c| c.subject == subject) {
            commits.push(DayCommit { sha: sha.into(), subject: subject.into() });
        }
    }
    commits.reverse();
    commits
}

/// `git stash list --format=%gd%x1f%H%x1f%gs%x1f%ct`.
pub fn parse_stashes(out: &str) -> Vec<Stash> {
    out.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split(US).collect();
            if parts.len() < 4 {
                return None;
            }
            let subject = parts[2];
            let (branch, msg) = if let Some(rest) = subject
                .strip_prefix("WIP on ")
                .or_else(|| subject.strip_prefix("On "))
            {
                rest.split_once(": ")
                    .map_or((None, subject.to_string()), |(b, m)| {
                        (Some(b.to_string()), m.to_string())
                    })
            } else {
                (None, subject.to_string())
            };
            Some(Stash {
                ref_name: parts[0].to_string(),
                sha: parts[1].to_string(),
                branch,
                msg,
                ts: parts[3].parse().ok(),
            })
        })
        .collect()
}

/// `git status --porcelain=v2 --branch`.
pub fn parse_status(out: &str) -> RepoStatus {
    let mut s = RepoStatus::default();
    for line in out.lines() {
        if let Some(branch) = line.strip_prefix("# branch.head ") {
            s.branch = Some(branch.to_string());
        } else if let Some(upstream) = line.strip_prefix("# branch.upstream ") {
            s.upstream = Some(upstream.to_string());
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            let mut it = ab.split_whitespace();
            s.ahead = it
                .next()
                .and_then(|n| n.trim_start_matches('+').parse().ok())
                .unwrap_or(0);
            s.behind = it
                .next()
                .and_then(|n| n.trim_start_matches('-').parse().ok())
                .unwrap_or(0);
        } else if line.starts_with("1 ") || line.starts_with("2 ") {
            let xy = line.as_bytes().get(2..4).unwrap_or(&[]);
            if xy.first().is_some_and(u8::is_ascii_alphabetic) {
                s.staged += 1;
            }
            if xy.get(1).is_some_and(u8::is_ascii_alphabetic) {
                s.modified += 1;
            }
        } else if line.starts_with("u ") {
            s.conflicts += 1;
        } else if line.starts_with("??") || line.starts_with("? ") {
            s.untracked += 1;
        }
    }
    s
}

/// Resumen de una fila de repo.
pub fn summary(s: &RepoStatus) -> String {
    let mut parts = Vec::new();
    if s.ahead != 0 || s.behind != 0 {
        let mut ab = Vec::new();
        if s.ahead != 0 {
            ab.push(format!("↑{}", s.ahead));
        }
        if s.behind != 0 {
            ab.push(format!("↓{}", s.behind));
        }
        parts.push(ab.join(" "));
    }
    if s.conflicts != 0 {
        parts.push(format!("{} en conflicto", s.conflicts));
    }
    let changes = s.staged + s.modified + s.untracked;
    if changes != 0 {
        parts.push(format!(
            "{} cambio{}",
            changes,
            if changes == 1 { "" } else { "s" }
        ));
    }
    if s.stash != 0 {
        parts.push(format!("{} stash", s.stash));
    }
    if s.upstream.is_none() && s.branch.as_deref().is_some_and(|b| b != "(detached)") {
        parts.push("sin remoto".into());
    }
    if parts.is_empty() {
        "al día".into()
    } else {
        parts.join(" · ")
    }
}

/// Ramas locales y de origin (sin duplicados ni la actual), de la más reciente a la más vieja.
pub fn parse_branches(out: &str, current: &str) -> Vec<Branch> {
    let mut local = Vec::new();
    let mut remote = Vec::new();
    for line in out.lines() {
        let parts: Vec<&str> = line.split(US).collect();
        if parts.len() < 3 {
            continue;
        }
        let ts = parts[1].parse().unwrap_or(0);
        if let Some(name) = parts[0].strip_prefix("refs/heads/") {
            local.push(Branch {
                name: name.into(),
                remote: false,
                ts,
                subject: parts[2].into(),
            });
        } else if parts[0] != "refs/remotes/origin/HEAD" {
            if let Some(name) = parts[0].strip_prefix("refs/remotes/origin/") {
                remote.push(Branch {
                    name: name.into(),
                    remote: true,
                    ts,
                    subject: parts[2].into(),
                });
            }
        }
    }
    let names: Vec<String> = local.iter().map(|b| b.name.clone()).collect();
    remote.retain(|b| !names.contains(&b.name));
    local.sort_by_key(|b| std::cmp::Reverse(b.ts));
    remote.sort_by_key(|b| std::cmp::Reverse(b.ts));
    local
        .into_iter()
        .chain(remote)
        .filter(|b| b.name != current)
        .collect()
}

/// Página de GitHub para abrir la PR de `head` hacia `base`.
pub fn compare_url(slug: &str, base: &str, head: &str) -> String {
    format!(
        "https://github.com/{slug}/compare/{}...{}?expand=1",
        quote_component(base),
        quote_component(head)
    )
}

/// Comprobación previa a abrir una PR: ambas ramas subidas y al día.
pub fn pr_check<F, G>(base: &str, head: &str, in_remote: F, unpushed: G) -> Option<String>
where
    F: Fn(&str) -> bool,
    G: Fn(&str) -> usize,
{
    if base == head {
        return Some("Elige dos ramas distintas".into());
    }
    if !in_remote(base) {
        return Some(format!("La rama {base} no está en GitHub"));
    }
    if !in_remote(head) {
        return Some(format!("Sube la rama {head} primero"));
    }
    let n = unpushed(head);
    (n != 0).then(|| {
        format!(
            "La rama {head} tiene {n} commit{} sin subir: súbelos primero",
            if n == 1 { "" } else { "s" }
        )
    })
}

/// Rama que se está fusionando según el mensaje de merge.
pub fn parse_merge_msg(text: &str) -> Option<String> {
    let rest = text.strip_prefix("Merge ")?;
    let rest = rest.strip_prefix("remote-tracking ").unwrap_or(rest);
    let rest = rest.strip_prefix("branch '")?;
    rest.split('\'')
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// «2 archivos en conflicto: a.txt, b.py» (como mucho cuatro nombres).
pub fn files_msg(files: &[String], suffix: &str) -> String {
    let n = files.len();
    let names = files.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
    let ellipsis = if n > 4 { "…" } else { "" };
    let label = format!("{n} archivo{}{suffix}", if n == 1 { "" } else { "s" });
    if n == 0 {
        label
    } else {
        format!("{label}: {names}{ellipsis}")
    }
}

/// Nombre de rama seguro para pasar a git como argumento.
pub fn valid_branch(name: &str) -> bool {
    if name.is_empty() || name.len() > 250 || name.starts_with('-') {
        return false;
    }
    !name.chars().any(|c| {
        c.is_control()
            || matches!(c, ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\')
            || name.contains("..")
            || name.contains("@{")
            || name.starts_with('/')
            || name.ends_with('/')
            || name.starts_with('.')
            || name.contains("/.")
            || name.ends_with(".lock")
    })
}

/// Timestamp ISO de un campo de commit (para completedades del oráculo).
pub fn commit_ts(s: Option<&str>, now: i64) -> i64 {
    iso_ts(s, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_y_rama() {
        assert_eq!(github_slug("git@github.com:o/r.git"), Some("o/r".into()));
        assert_eq!(github_slug("https://github.com/-o/r"), None);
        assert!(valid_branch("feat/login"));
        assert!(!valid_branch("--orphan=x"));
    }
}
