//! Motor de proyectos: qué es cada repo y su detalle (ramas, cambios, historial), como GitHub Desktop.
//!
//! Solo lectura de la salida de git; las órdenes las lanza el runtime.

use std::path::Path;

/// Carpetas donde se suelen guardar proyectos: se buscan repos en ellas aunque no las hayas añadido.
#[cfg(windows)] // no distingue mayúsculas; las dos últimas son de Visual Studio y GitHub Desktop
pub const AUTO_ROOTS: [&str; 10] = [
    "~/Projects", "~/Proyectos", "~/src", "~/code", "~/dev", "~/git", "~/repos", "~/workspace", "~/source/repos", "~/Documents/GitHub",
];
#[cfg(not(windows))]
pub const AUTO_ROOTS: [&str; 10] =
    ["~/Projects", "~/projects", "~/Proyectos", "~/proyectos", "~/src", "~/code", "~/dev", "~/git", "~/repos", "~/workspace"];

/// Tipo de proyecto por sus archivos: «Vite», «Rust», «Python»…
pub fn kind(dir: &Path) -> Option<&'static str> {
    let has = |f: &str| dir.join(f).exists();
    if has("package.json") {
        let pkg = std::fs::read_to_string(dir.join("package.json")).unwrap_or_default();
        for (dep, name) in [("\"next\"", "Next.js"), ("\"vite\"", "Vite"), ("\"@angular/core\"", "Angular"), ("\"vue\"", "Vue"), ("\"react\"", "React"), ("\"express\"", "Express")] {
            if pkg.contains(dep) {
                return Some(name);
            }
        }
        return Some("Node");
    }
    let by_file = [
        ("Cargo.toml", "Rust"),
        ("pyproject.toml", "Python"),
        ("requirements.txt", "Python"),
        ("setup.py", "Python"),
        ("manage.py", "Django"),
        ("go.mod", "Go"),
        ("pom.xml", "Java"),
        ("build.gradle", "Java"),
        ("build.gradle.kts", "Kotlin"),
        ("composer.json", "PHP"),
        ("Gemfile", "Ruby"),
        ("pubspec.yaml", "Flutter"),
        ("CMakeLists.txt", "C/C++"),
        ("docker-compose.yml", "Docker"),
        ("compose.yaml", "Docker"),
        ("Dockerfile", "Docker"),
    ];
    by_file.iter().find(|(f, _)| has(f)).map(|(_, k)| *k)
}

/// Archivo cambiado según `git status --porcelain=v1 -z`: X (stage) e Y (sin stage).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub x: char,
    pub y: char,
}

impl FileChange {
    pub fn staged(&self) -> bool {
        !matches!(self.x, ' ' | '?' | '!') && !self.conflict()
    }
    pub fn unstaged(&self) -> bool {
        self.y != ' ' || self.x == '?'
    }
    pub fn conflict(&self) -> bool {
        matches!((self.x, self.y), ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D'))
    }
    /// Se puede descartar con `git restore`: cambios sin stage de un archivo que git ya conocía.
    pub fn discardable(&self) -> bool {
        matches!(self.y, 'M' | 'D') && !self.conflict()
    }
    pub fn label(&self) -> String {
        if self.conflict() {
            return "en conflicto".into();
        }
        let what = |c: char| match c {
            'A' => "nuevo",
            'D' => "borrado",
            'R' => "renombrado",
            'C' => "copiado",
            _ => "modificado",
        };
        match (self.staged(), self.unstaged()) {
            _ if self.x == '?' => "nuevo, sin seguir".into(),
            (true, true) => format!("{} · en stage, con más cambios", what(self.x)),
            (true, false) => format!("{} · en stage", what(self.x)),
            _ => what(self.y).into(),
        }
    }
}

pub fn parse_porcelain_z(out: &str) -> Vec<FileChange> {
    let mut v = Vec::new();
    let mut it = out.split('\0');
    while let Some(e) = it.next() {
        let mut ch = e.chars();
        let (Some(x), Some(y), Some(' ')) = (ch.next(), ch.next(), ch.next()) else { continue };
        let path = ch.as_str().to_string();
        if matches!(x, 'R' | 'C') {
            it.next(); // el nombre de antes
        }
        if !path.is_empty() {
            v.push(FileChange { path, x, y });
        }
    }
    v
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchRow {
    pub name: String,
    pub current: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// La rama remota se borró.
    pub gone: bool,
}

/// `git for-each-ref --format=%(refname:short)%1f%(HEAD)%1f%(upstream:short)%1f%(upstream:track) refs/heads`
pub fn parse_branch_rows(out: &str) -> Vec<BranchRow> {
    out.lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split('\x1f').collect();
            let name = p.first().filter(|n| !n.is_empty())?.to_string();
            let track = p.get(3).copied().unwrap_or("");
            let num = |k: &str| {
                track.split(k).nth(1).and_then(|s| s.trim_start().split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).unwrap_or(0)
            };
            Some(BranchRow {
                name,
                current: p.get(1) == Some(&"*"),
                upstream: p.get(2).filter(|u| !u.is_empty()).map(|u| u.to_string()),
                ahead: num("ahead"),
                behind: num("behind"),
                gone: track.contains("gone"),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogRow {
    pub sha: String,
    pub subject: String,
    pub author: String,
    pub ts: Option<i64>,
    /// Aún no está en el remoto.
    pub unpushed: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RepoDetail {
    pub path: String,
    pub name: String,
    pub kind: Option<String>,
    pub slug: Option<String>,
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// Rama principal del remoto («main»), para abrir la PR contra ella.
    pub base: String,
    pub files: Vec<FileChange>,
    pub branches: Vec<BranchRow>,
    pub log: Vec<LogRow>,
    /// Stashes («stash@{0}», mensaje), del más reciente al más viejo.
    pub stashes: Vec<(String, String)>,
    /// Ramas que solo están en el remoto («origin/feat»), sin copia local.
    pub remote_only: Vec<String>,
    /// Hay un merge a medias (con conflictos).
    pub merging: bool,
}

/// `git stash list --format=%gd%x1f%s` → (referencia, mensaje).
pub fn parse_stashes(out: &str) -> Vec<(String, String)> {
    out.lines().filter_map(|l| l.split_once('\x1f')).filter(|(r, _)| r.starts_with("stash@{")).map(|(r, m)| (r.into(), m.into())).collect()
}

/// Ramas remotas sin rama local con el mismo nombre (se salta «origin/HEAD» y «origin»).
pub fn remote_only(remotes: &str, local: &[BranchRow]) -> Vec<String> {
    remotes
        .lines()
        .map(str::trim)
        .filter(|r| r.contains('/') && !r.ends_with("/HEAD"))
        .filter(|r| {
            let short = r.split_once('/').map_or(*r, |(_, b)| b);
            !local.iter().any(|b| b.name == short)
        })
        .map(String::from)
        .collect()
}

/// Qué impide abrir una PR desde la rama actual, o None si se puede.
pub fn pr_blocker(d: &RepoDetail, target: &str) -> Option<String> {
    if d.slug.is_none() {
        return Some("Este repo no está en GitHub".into());
    }
    if d.branch == target {
        return Some(format!("Estás en {target}: crea una rama para la PR o elige otro destino"));
    }
    if d.upstream.is_none() {
        return Some("Publica la rama primero".into());
    }
    (d.ahead > 0).then(|| format!("Sube tus {} commit{} primero", d.ahead, if d.ahead == 1 { "" } else { "s" }))
}

/// Mensaje de commit aceptable: con texto y sin pasarse.
pub fn valid_message(m: &str) -> bool {
    !m.trim().is_empty() && m.len() <= 5000
}

/// Totales de commits por subir y por bajar de todos los repos.
pub fn pending(repos: &[super::gitwatch::RepoStatus]) -> (u32, u32) {
    repos.iter().filter(|r| r.error.is_none()).fold((0, 0), |(a, b), r| (a + r.ahead, b + r.behind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archivos_cambiados() {
        let out = " M src/a.rs\0M  b.rs\0MM c.rs\0?? nuevo.txt\0R  nuevo.rs\0viejo.rs\0UU d.rs\0 D e.rs\0";
        let v = parse_porcelain_z(out);
        assert_eq!(v.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["src/a.rs", "b.rs", "c.rs", "nuevo.txt", "nuevo.rs", "d.rs", "e.rs"]);
        assert_eq!(v[0].label(), "modificado");
        assert_eq!(v[1].label(), "modificado · en stage");
        assert_eq!(v[2].label(), "modificado · en stage, con más cambios");
        assert_eq!(v[3].label(), "nuevo, sin seguir");
        assert!(v[3].unstaged() && !v[3].staged() && !v[3].discardable());
        assert_eq!(v[4].label(), "renombrado · en stage");
        assert!(v[5].conflict() && !v[5].staged());
        assert!(v[6].discardable());
    }

    #[test]
    fn stash_y_remotas() {
        let s = parse_stashes("stash@{0}\x1fWIP on rust: abc hola\nbasura\nstash@{1}\x1fOn main: prueba\n");
        assert_eq!(s, vec![("stash@{0}".into(), "WIP on rust: abc hola".into()), ("stash@{1}".into(), "On main: prueba".into())]);
        let local = vec![BranchRow { name: "main".into(), ..Default::default() }];
        assert_eq!(remote_only("origin/HEAD\norigin/main\norigin/feat\norigin\n", &local), vec!["origin/feat".to_string()]);
    }

    #[test]
    fn ramas_y_pr() {
        let out = "main\x1f \x1forigin/main\x1f[behind 2]\nrust\x1f*\x1forigin/rust\x1f[ahead 3, behind 1]\nvieja\x1f \x1forigin/vieja\x1f[gone]\nlocal\x1f \x1f\x1f\n";
        let b = parse_branch_rows(out);
        assert_eq!((b[0].behind, b[0].ahead, b[0].current), (2, 0, false));
        assert_eq!((b[1].ahead, b[1].behind, b[1].current), (3, 1, true));
        assert!(b[2].gone && b[3].upstream.is_none());
        let mut d = RepoDetail { slug: Some("o/r".into()), branch: "rust".into(), base: "main".into(), upstream: Some("origin/rust".into()), ..Default::default() };
        assert_eq!(pr_blocker(&d, "main"), None);
        d.ahead = 1;
        assert_eq!(pr_blocker(&d, "main").unwrap(), "Sube tus 1 commit primero");
        d.branch = "main".into();
        assert!(pr_blocker(&d, "main").unwrap().contains("crea una rama"));
        d.ahead = 0;
        assert_eq!(pr_blocker(&d, "dev"), None);
        assert!(!valid_message("  ") && valid_message("arreglo"));
    }

    #[test]
    fn tipo_de_proyecto() {
        let dir = std::env::temp_dir().join(format!("isla-kind-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(kind(&dir), None);
        std::fs::write(dir.join("Cargo.toml"), "").unwrap();
        assert_eq!(kind(&dir), Some("Rust"));
        std::fs::write(dir.join("package.json"), r#"{"devDependencies":{"vite":"5"}}"#).unwrap();
        assert_eq!(kind(&dir), Some("Vite"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
