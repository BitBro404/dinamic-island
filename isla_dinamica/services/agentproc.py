"""Qué agentes de código y editores están en marcha, según los procesos del usuario (/proc, solo lectura)."""
import os

# clave → (nombre, icono, ejecutables)
AGENTS = {"claude": ("Claude", "claude-desktop", ("claude",)),
          "codex": ("Codex", "codex", ("codex",)),
          "opencode": ("OpenCode", "opencode", ("opencode", "ai.opencode")),
          "gemini": ("Gemini", "gemini", ("gemini",)),
          "cursor": ("Cursor", "cursor", ("cursor", "cursor-agent")),
          "vscode": ("VS Code", "vscode", ("code", "code-insiders", "codium"))}
_BY_EXE = {exe: key for key, (_n, _i, exes) in AGENTS.items() for exe in exes}
_RUNNERS = ("node", "bun", "deno", "sh", "bash", "python3")


def agent_of(argv):
    """Clave del agente al que pertenece una línea de órdenes, o None."""
    if not argv or any("--type=" in a for a in argv) or "/usage" in argv:
        return None       # procesos auxiliares de Electron y la consulta de cuota de la propia isla
    exe = os.path.basename(argv[0].split(" --")[0])
    if exe in _RUNNERS:   # instalado con npm: «node …/bin/codex.js»
        script = next((a for a in argv[1:] if not a.startswith("-")), "")
        exe = os.path.splitext(os.path.basename(script))[0]
    return _BY_EXE.get(exe)


def running(proc="/proc"):
    """Claves de los agentes en marcha del usuario, en el orden de AGENTS."""
    found, uid = set(), os.getuid()
    for pid in os.listdir(proc):
        if not pid.isdigit():
            continue
        try:
            if os.stat(f"{proc}/{pid}").st_uid != uid:
                continue
            with open(f"{proc}/{pid}/cmdline", "rb") as f:
                argv = f.read().decode(errors="replace").rstrip("\0").split("\0")
        except OSError:       # el proceso terminó entretanto
            continue
        found.add(agent_of(argv))
    return [k for k in AGENTS if k in found]
