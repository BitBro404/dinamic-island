//! Cambio de contexto: rama, cambios sin commit y PR del proyecto en el que estás trabajando.
//!
//! «En el que estás trabajando» = el repo vigilado con actividad más reciente: tu sesión de Claude
//! en esa carpeta o un cambio de git (`index`, `HEAD`). No depende de la ventana enfocada, que en
//! Wayland no se puede leer sin ayuda del compositor.

use super::github::Pr;
use super::gitwatch::RepoStatus;

/// Carpeta de `~/.claude/projects` de un repo: la ruta con todo lo que no es letra o número en «-».
pub fn claude_dir(path: &str) -> String {
    path.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Context {
    pub name: String,
    pub path: String,
    pub branch: String,
    pub changes: u32,
    pub ahead: u32,
    pub behind: u32,
    /// (número, url, CI) de tu PR abierta desde esta rama.
    pub pr: Option<(u64, String, Option<String>)>,
}

/// Contexto del repo `path`, con la PR propia cuya rama coincide.
pub fn context(repos: &[RepoStatus], path: &str, mine: &[Pr]) -> Option<Context> {
    let r = repos.iter().find(|r| r.path == path)?;
    let branch = r.branch.clone().unwrap_or_default();
    let pr = r.slug.as_ref().and_then(|slug| {
        mine.iter()
            .find(|p| &p.repo == slug && p.head == branch && p.merged.is_none())
            .map(|p| (p.num, p.url.clone(), p.ci.clone()))
    });
    Some(Context {
        name: r.name.clone(),
        path: r.path.clone(),
        branch,
        changes: r.staged + r.modified + r.untracked + r.conflicts,
        ahead: r.ahead,
        behind: r.behind,
        pr,
    })
}

/// «rust · 3 cambios · ↑1 · PR #12 ✓»
pub fn summary(c: &Context) -> String {
    let mut bits = vec![c.branch.clone()];
    bits.push(match c.changes {
        0 => "sin cambios".into(),
        1 => "1 cambio".into(),
        n => format!("{n} cambios"),
    });
    if c.ahead > 0 {
        bits.push(format!("↑{}", c.ahead));
    }
    if c.behind > 0 {
        bits.push(format!("↓{}", c.behind));
    }
    if let Some((num, _, ci)) = &c.pr {
        let mark = match ci.as_deref() {
            Some("SUCCESS") => " ✓",
            Some("FAILURE" | "ERROR") => " ✗",
            Some(_) => " …",
            None => "",
        };
        bits.push(format!("PR #{num}{mark}"));
    }
    bits.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carpeta_de_claude() {
        assert_eq!(claude_dir("/home/luis/Projects/dinamic-island"), "-home-luis-Projects-dinamic-island");
        assert_eq!(claude_dir("/home/luis/.config/x_y"), "-home-luis--config-x-y");
    }

    #[test]
    fn contexto_con_su_pr() {
        let repo = RepoStatus {
            path: "/p/isla".into(),
            name: "isla".into(),
            branch: Some("rust".into()),
            slug: Some("o/isla".into()),
            modified: 2,
            untracked: 1,
            ahead: 1,
            ..Default::default()
        };
        let pr = |head: &str, ci: Option<&str>| Pr {
            id: "1".into(),
            num: 12,
            title: "t".into(),
            url: "u".into(),
            repo: "o/isla".into(),
            author: "a".into(),
            draft: false,
            updated: 0,
            merged: None,
            review: None,
            ci: ci.map(String::from),
            head: head.into(),
        };
        let c = context(&[repo.clone()], "/p/isla", &[pr("main", None), pr("rust", Some("SUCCESS"))]).unwrap();
        assert_eq!(summary(&c), "rust · 3 cambios · ↑1 · PR #12 ✓");
        let c = context(&[repo], "/p/isla", &[]).unwrap();
        assert_eq!(summary(&c), "rust · 3 cambios · ↑1");
        assert!(context(&[], "/p/isla", &[]).is_none());
    }
}
