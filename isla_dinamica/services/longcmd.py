"""Comando largo: avisa al terminar una orden de terminal de más de 30 s, con su resultado y duración.

Solo bash sabe el resultado, así que al activar la función se añade UNA línea a ~/.bashrc que carga HOOK
(se quita al apagarla). El gancho deja un archivo en $XDG_RUNTIME_DIR (memoria, solo del usuario) que la isla
lee y borra; se muestran el programa y su subcomando, nunca los argumentos, que pueden llevar secretos.
"""
import os
import re
import shutil

from gi.repository import Gio, GLib

from ..util.proc import dbg

MIN_SECS = 30
CTRL_C = 130
BASHRC = os.path.expanduser("~/.bashrc")
HOOK_PATH = os.path.join(GLib.get_user_config_dir(), "isla-dinamica", "comando-largo.bash")
MARK = "# isla-dinamica: aviso de comando largo"
LINE = f'[ -r "{HOOK_PATH}" ] && . "{HOOK_PATH}"  {MARK}'
HOOK = r'''# Isla dinámica: avisa al terminar un comando de más de 30 s. Se gestiona desde Más → Comando largo.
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
'''
# programas interactivos: que duren no significa nada
IGNORE = {"vim", "nvim", "vi", "nano", "emacs", "less", "more", "man", "ssh", "top", "htop", "btop", "watch", "tail",
          "journalctl", "claude", "codex", "opencode", "gemini", "aider", "bash", "zsh", "su", "tmux", "screen", "mpv",
          "gdb", "psql", "mysql", "sqlite3", "fzf", "lazygit", "ranger"}
_WRAP = {"sudo", "time", "env", "nohup", "nice", "command", "exec", "rtk"}


def command_name(history_line):
    """«  512  TOKEN=x sudo npm test --key=1» → «npm test»; None si es interactivo o no hay orden."""
    words = re.sub(r"^\s*\d+\*?\s+", "", history_line).split()
    while words and (re.match(r"\w+=", words[0]) or words[0] in _WRAP):
        words.pop(0)
    if not words:
        return None
    prog = os.path.basename(words[0])
    if prog in IGNORE:
        return None
    sub = words[1] if len(words) > 1 and re.fullmatch(r"[a-z][a-z:-]{0,19}", words[1]) else ""
    return f"{prog} {sub}".strip()


def parse(text):
    """(nombre, código, segundos) de un archivo del gancho, o None si no merece aviso."""
    try:
        rc, secs, line = text.split("\n", 2)
        rc, secs = int(rc), int(secs)
    except ValueError:
        return None
    name = command_name(line.split("\n")[0])
    return (name, rc, secs) if name and secs >= MIN_SECS and rc != CTRL_C else None


def install(on, bashrc=BASHRC, hook=HOOK_PATH):
    """Añade o quita la línea de ~/.bashrc (idempotente; el resto del archivo no cambia)."""
    try:
        with open(bashrc, encoding="utf-8", errors="surrogateescape") as f:
            old = f.read()
    except FileNotFoundError:
        old = ""
    new = "".join(ln for ln in old.splitlines(keepends=True) if MARK not in ln)
    if on:
        os.makedirs(os.path.dirname(hook), exist_ok=True)
        with open(hook, "w", encoding="utf-8") as f:
            f.write(HOOK)
        new += ("" if not new or new.endswith("\n") else "\n") + LINE + "\n"
    if new == old:
        return
    real = os.path.realpath(bashrc)            # puede ser un enlace a un repo de dotfiles
    tmp = real + ".isla-tmp"
    with open(tmp, "w", encoding="utf-8", errors="surrogateescape") as f:
        f.write(new)
    if os.path.exists(real):
        shutil.copymode(real, tmp)
    os.replace(tmp, real)


class LongCommand:
    """Escucha la carpeta donde el gancho deja sus avisos. Sin la función activa, la carpeta no existe."""

    def __init__(self, on_event, root=None):
        self.on_event = on_event
        self.root = root or os.path.join(GLib.get_user_runtime_dir(), "isla-dinamica")
        self.monitor = None

    def set_active(self, on):
        if on and self.monitor is None:
            os.makedirs(self.root, mode=0o700, exist_ok=True)
            self.monitor = Gio.File.new_for_path(self.root).monitor_directory(Gio.FileMonitorFlags.NONE, None)
            self.monitor.connect("changed", self._changed)
        elif not on and self.monitor is not None:
            self.monitor.cancel()
            self.monitor = None
            try:
                os.rmdir(self.root)
            except OSError:
                pass

    def _changed(self, _m, file, _other, kind):
        if kind == Gio.FileMonitorEvent.CHANGES_DONE_HINT and file.get_basename().startswith("cmd-"):
            self.take(file.get_path())

    def take(self, path):
        try:
            with open(path, encoding="utf-8", errors="replace") as f:
                got = parse(f.read(65536))
            os.unlink(path)
        except OSError as e:
            dbg("comando largo:", e)
            return
        if got:
            self.on_event(*got)
