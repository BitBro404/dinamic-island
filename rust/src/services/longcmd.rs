//! Comando largo (`services/longcmd.py`): un gancho de bash deja en `$XDG_RUNTIME_DIR/isla-dinamica`
//! un archivo por orden de más de 30 s; la isla lo lee, lo borra y avisa con programa y subcomando,
//! nunca con los argumentos (pueden llevar secretos).

use std::fs;
use std::path::{Path, PathBuf};

pub const MIN_SECS: u64 = 30;
const CTRL_C: i32 = 130;
const MARK: &str = "# isla-dinamica: aviso de comando largo";

pub const HOOK: &str = r#"# Isla dinámica: avisa al terminar un comando de más de 30 s. Se gestiona desde Más → Comando largo.
if [[ $- == *i* && -z ${_isla_fin_on-} ]]; then
  _isla_fin_on=1 _isla_t0=
  PS0+='${_isla_fin_on:$((_isla_t0=EPOCHSECONDS,0)):0}'
  _isla_fin() {
    local rc=$? t0=$_isla_t0 dir=${XDG_RUNTIME_DIR:-/nada}/isla-dinamica
    _isla_t0=
    if [[ -n $t0 && -d $dir ]] && (( EPOCHSECONDS - t0 >= 30 )); then
      printf '%s\n%s\n%s' "$rc" "$((EPOCHSECONDS - t0))" "$(HISTTIMEFORMAT= history 1)" > "$dir/cmd-$$-$EPOCHSECONDS"
    fi
    return "$rc"
  }
  PROMPT_COMMAND=(_isla_fin "${PROMPT_COMMAND[@]}")
fi
"#;

// programas interactivos: que duren no significa nada
const IGNORE: &[&str] = &[
    "vim", "nvim", "vi", "nano", "emacs", "less", "more", "man", "ssh", "top", "htop", "btop", "watch", "tail",
    "journalctl", "claude", "codex", "opencode", "gemini", "aider", "bash", "zsh", "su", "tmux", "screen", "mpv",
    "gdb", "psql", "mysql", "sqlite3", "fzf", "lazygit", "ranger",
];
const WRAP: &[&str] = &["sudo", "time", "env", "nohup", "nice", "command", "exec", "rtk"];

fn is_assign(w: &str) -> bool {
    w.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
}

/// «  512  TOKEN=x sudo npm test --key=1» → «npm test»; None si es interactivo o no hay orden.
pub fn command_name(history_line: &str) -> Option<String> {
    let mut words: Vec<&str> = history_line.split_whitespace().collect();
    if words.first().is_some_and(|w| w.trim_end_matches('*').bytes().all(|c| c.is_ascii_digit()) && !w.is_empty()) {
        words.remove(0);
    }
    while words.first().is_some_and(|w| is_assign(w) || WRAP.contains(w)) {
        words.remove(0);
    }
    let prog = words.first()?.rsplit('/').next()?;
    if prog.is_empty() || IGNORE.contains(&prog) {
        return None;
    }
    let sub = words.get(1).filter(|s| {
        let b = s.as_bytes();
        (1..=20).contains(&b.len()) && b[0].is_ascii_lowercase() && b.iter().all(|c| c.is_ascii_lowercase() || *c == b':' || *c == b'-')
    });
    Some(match sub {
        Some(s) => format!("{prog} {s}"),
        None => prog.to_string(),
    })
}

/// (nombre, código, segundos) de un archivo del gancho, o None si no merece aviso.
pub fn parse(text: &str) -> Option<(String, i32, u64)> {
    let mut it = text.splitn(3, '\n');
    let rc: i32 = it.next()?.trim().parse().ok()?;
    let secs: u64 = it.next()?.trim().parse().ok()?;
    let name = command_name(it.next()?.lines().next()?)?;
    (secs >= MIN_SECS && rc != CTRL_C).then_some((name, rc, secs))
}

pub fn hook_path() -> PathBuf {
    gtk::glib::user_config_dir().join("isla-dinamica").join("comando-largo.bash")
}

pub fn runtime_dir() -> PathBuf {
    gtk::glib::user_runtime_dir().join("isla-dinamica")
}

/// Añade o quita la línea de `bashrc` (idempotente; el resto del archivo no cambia).
pub fn install(on: bool, bashrc: &Path, hook: &Path) -> std::io::Result<()> {
    let old = match fs::read(bashrc) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    let text = String::from_utf8_lossy(&old);
    let mut new: String = text.split_inclusive('\n').filter(|ln| !ln.contains(MARK)).collect();
    if on {
        if let Some(dir) = hook.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(hook, HOOK)?;
        if !new.is_empty() && !new.ends_with('\n') {
            new.push('\n');
        }
        let h = hook.display();
        new.push_str(&format!("[ -r \"{h}\" ] && . \"{h}\"  {MARK}\n"));
    }
    if new.as_bytes() == old.as_slice() {
        return Ok(());
    }
    // puede ser un enlace a un repo de dotfiles: se escribe el archivo real
    let real = fs::canonicalize(bashrc).unwrap_or_else(|_| bashrc.to_path_buf());
    let tmp = real.with_extension("isla-tmp");
    fs::write(&tmp, new)?;
    if let Ok(meta) = fs::metadata(&real) {
        fs::set_permissions(&tmp, meta.permissions())?;
    }
    fs::rename(&tmp, &real)
}

/// Lee y borra un archivo del gancho.
pub fn take(path: &Path) -> Option<(String, i32, u64)> {
    let bytes = fs::read(path).ok()?;
    let _ = fs::remove_file(path);
    parse(&String::from_utf8_lossy(&bytes[..bytes.len().min(65536)]))
}
