//! Comando largo (`services/longcmd.py`): un gancho de bash deja en `$XDG_RUNTIME_DIR/isla-dinamica`
//! un archivo por orden de más de 30 s; la isla lo lee, lo borra y avisa con programa y subcomando,
//! nunca con los argumentos (pueden llevar secretos).

use std::fs;
use std::path::{Path, PathBuf};

pub const MIN_SECS: u64 = 30;
const CTRL_C: i32 = 130;
const MARK: &str = "# isla-dinamica: aviso de comando largo";

/// PowerShell ya guarda cuándo empezó y acabó cada orden: basta mirarlo antes de pintar el prompt.
#[cfg(windows)] // solo ASCII: Windows PowerShell 5.1 no lee UTF-8 sin marca
pub const HOOK: &str = r#"# Isla dinamica: avisa al terminar un comando de mas de 30 s. Se gestiona desde Mas > Comando largo.
if ($Host.Name -eq 'ConsoleHost' -and -not $global:_isla_fin) {
  $last = Get-History -Count 1
  $global:_isla_fin = @{ Id = $(if ($last) { $last.Id } else { 0 }); Dir = "$PSScriptRoot\comandos"; Prompt = $function:prompt }
  function global:prompt {
    $ok = $?; $code = $global:LASTEXITCODE; $isla = $global:_isla_fin
    try {
      $h = Get-History -Count 1
      if ($h -and $h.Id -ne $isla.Id) {
        $isla.Id = $h.Id
        $secs = [int][Math]::Floor(($h.EndExecutionTime - $h.StartExecutionTime).TotalSeconds)
        if ($secs -ge 30 -and [IO.Directory]::Exists($isla.Dir)) {
          $rc = if ("$($h.ExecutionStatus)" -eq 'Stopped' -or $code -eq -1073741510) { 130 } elseif ($ok) { 0 } elseif ($code) { $code } else { 1 }
          [IO.File]::WriteAllText("$($isla.Dir)\cmd-$PID-$($h.Id)", "$rc`n$secs`n$($h.CommandLine)")
        }
      }
    } catch { }
    $global:LASTEXITCODE = $code
    if (-not $ok) { Write-Error '' -ErrorAction Ignore }
    & $isla.Prompt
  }
}
"#;

#[cfg(not(windows))]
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
    "gdb", "psql", "mysql", "sqlite3", "fzf", "lazygit", "ranger", "pwsh", "powershell", "cmd", "wsl",
];
const WRAP: &[&str] = &["sudo", "time", "env", "nohup", "nice", "command", "exec", "rtk", "&"];

fn is_assign(w: &str) -> bool {
    w.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
}

/// «  512  TOKEN=x sudo npm test --key=1» → «npm test»; None si es interactivo o no hay orden.
pub fn command_name(history_line: &str) -> Option<String> {
    // PowerShell: «$env:CLAVE='x'; npm test». El valor no debe salir en el aviso
    let history_line = if history_line.trim_start().starts_with('$') { history_line.rsplit_once(';')?.1 } else { history_line };
    let mut words: Vec<&str> = history_line.split_whitespace().collect();
    if words.first().is_some_and(|w| w.trim_end_matches('*').bytes().all(|c| c.is_ascii_digit()) && !w.is_empty()) {
        words.remove(0);
    }
    while words.first().is_some_and(|w| is_assign(w) || WRAP.contains(w)) {
        words.remove(0);
    }
    let prog = words.first()?.rsplit(['/', '\\']).next()?.trim_matches(['"', '\'']);
    let prog = prog.strip_suffix(".exe").unwrap_or(prog);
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
    gtk::glib::user_config_dir().join("isla-dinamica").join(if cfg!(windows) { "comando-largo.ps1" } else { "comando-largo.bash" })
}

#[cfg(not(windows))]
pub fn shell_files(_on: bool) -> Vec<PathBuf> {
    vec![gtk::glib::home_dir().join(".bashrc")]
}

/// Perfiles de PowerShell 7 y de Windows PowerShell. Para quitar, los dos; para poner, solo los que se cargan.
#[cfg(windows)]
pub fn shell_files(on: bool) -> Vec<PathBuf> {
    let Some(docs) = gtk::glib::user_special_dir(gtk::glib::UserDirectory::Documents) else { return Vec::new() };
    let store = std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join(r"Microsoft\WindowsApps\pwsh.exe"));
    // el de la Store es un acceso especial: existe, pero no se puede abrir como archivo
    let seven = Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe").is_file() || store.is_some_and(|p| p.symlink_metadata().is_ok());
    let mut out = Vec::new();
    if !on || seven {
        out.push(docs.join(r"PowerShell\profile.ps1"));
    }
    if !on || classic_runs_scripts() {
        out.push(docs.join(r"WindowsPowerShell\profile.ps1"));
    }
    out
}

/// De fábrica, Windows PowerShell no ejecuta scripts: con un perfil daría un error en cada ventana.
#[cfg(windows)]
fn classic_runs_scripts() -> bool {
    const KEY: &str = r"SOFTWARE\Microsoft\PowerShell\1\ShellIds\Microsoft.PowerShell";
    [false, true]
        .into_iter()
        .find_map(|machine| crate::platform::win::system::reg_text(machine, KEY, "ExecutionPolicy"))
        .is_some_and(|p| ["remotesigned", "unrestricted", "bypass"].contains(&p.to_lowercase().as_str()))
}

/// Línea que carga el gancho. Sin la carpeta del usuario escrita: 5.1 no leería bien un nombre con tildes.
fn load_line(hook: &Path) -> String {
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA").unwrap_or_default();
        let h = match hook.strip_prefix(&local) {
            Ok(rest) if !local.is_empty() => format!(r"$env:LOCALAPPDATA\{}", rest.display()),
            _ => hook.display().to_string(),
        };
        format!("if (Test-Path \"{h}\") {{ . \"{h}\" }}  {MARK}\n")
    }
    #[cfg(not(windows))]
    {
        let h = hook.display();
        format!("[ -r \"{h}\" ] && . \"{h}\"  {MARK}\n")
    }
}

pub fn runtime_dir() -> PathBuf {
    #[cfg(windows)] // allí GLib da la caché de Internet; el gancho usa la carpeta de al lado
    return hook_path().with_file_name("comandos");
    #[cfg(not(windows))]
    gtk::glib::user_runtime_dir().join("isla-dinamica")
}

/// Añade o quita la línea de `bashrc` (idempotente; el resto del archivo no cambia).
pub fn install(on: bool, bashrc: &Path, hook: &Path) -> std::io::Result<()> {
    let old = match fs::read(bashrc) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    // en otra codificación, reescribirlo lo estropearía
    let text = std::str::from_utf8(&old).map_err(|_| std::io::Error::other("el archivo no está en UTF-8"))?;
    let mut new: String = text.split_inclusive('\n').filter(|ln| !ln.contains(MARK)).collect();
    if on {
        if let Some(dir) = hook.parent() {
            fs::create_dir_all(dir)?;
        }
        if let Some(dir) = bashrc.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(hook, HOOK)?;
        if !new.is_empty() && !new.ends_with('\n') {
            new.push('\n');
        }
        new.push_str(&load_line(hook));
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
