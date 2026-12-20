"""Alivio de memoria: con la RAM al 90 % pasa a swap lo que las apps en segundo plano no están usando.

Usa `memory.reclaim` de los cgroups del usuario (cgroup v2, sin root): el núcleo elige las páginas más frías.
Nunca cierra procesos ni vacía la caché de disco, que Linux ya cuenta como disponible y suelta sola.
Medido en este proyecto: 1 GB sale en menos de 1 s y volver a usarlo entero cuesta cerca de 1,3 s.
"""
import os
import re
import threading
import time

from gi.repository import GLib

LOW = 10.0            # % disponible: por debajo, la RAM está al 90 %
GOAL = 20.0           # % disponible que se intenta recuperar
HOLD = 15             # segundos seguidos por debajo antes de actuar
QUIET = 600           # como mucho una vez cada 10 min
SWAP_MAX = 80.0       # con la swap más llena que esto no se toca nada
BUSY = 0.05           # una app que usó más de este tanto de un núcleo está en uso: no se toca
MIN_APP = 200 << 20   # apps más pequeñas no compensan
SHARE = 0.6           # parte de una app que se pide como máximo
EVERY = 3


def meminfo(path="/proc/meminfo"):
    with open(path, encoding="ascii") as f:
        return {k: int(v.split()[0]) * 1024 for k, v in (ln.split(":") for ln in f)}


def apps_dir():
    uid = os.getuid()
    return f"/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service/app.slice"


def app_name(group):
    """«app-com.google.Chrome-93411.scope» → «Chrome»."""
    name = re.sub(r"\\x([0-9a-f]{2})", lambda m: chr(int(m[1], 16)), group)
    name = re.sub(r"^app-|(-\d+)?\.scope$|(@[^.]*)?\.service$", "", name)
    return name.rsplit(".", 1)[-1]


def read_apps(root):
    """{grupo: (memoria propia en bytes, µs de CPU)} de las apps gráficas del usuario."""
    try:
        names = os.listdir(root)
    except OSError:
        return {}
    out = {}
    for name in names:
        if not (name.startswith("app-") and name.endswith((".scope", ".service"))):
            continue
        try:
            stats = {}
            for file in ("memory.stat", "cpu.stat"):
                with open(os.path.join(root, name, file), encoding="ascii") as f:
                    stats.update(ln.split()[:2] for ln in f)
            out[name] = int(stats["anon"]), int(stats["usage_usec"])
        except (OSError, KeyError, ValueError):     # la app se cerró entretanto
            continue
    return out


def plan(before, after, secs, need):
    """[(grupo, bytes)] que se piden: apps en segundo plano, primero las más quietas, hasta sumar `need`."""
    idle = []
    for name, (anon, cpu) in after.items():
        used = (cpu - before[name][1]) / 1e6 / secs if name in before else 1.0     # recién abierta: en uso
        if anon >= MIN_APP and used <= BUSY:
            idle.append((used, name, anon))
    out = []
    for _used, name, anon in sorted(idle):
        if need <= 0:
            break
        ask = int(min(need, anon * SHARE))
        out.append((name, ask))
        need -= ask
    return out


def reclaim(root, group, size):
    """Pide al núcleo que mueva `size` bytes de la app a swap. Puede conseguir menos (EAGAIN)."""
    try:
        with open(os.path.join(root, group, "memory.reclaim"), "w", encoding="ascii") as f:
            f.write(f"{size} swappiness=200")       # 200: memoria de la app, no caché de disco
    except OSError:
        pass


def biggest(n=3):
    """[(nombre, bytes)] de los programas con más memoria propia (sin contar la compartida)."""
    page, out = os.sysconf("SC_PAGE_SIZE"), {}
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/statm", encoding="ascii") as f:
                _size, resident, shared = f.read().split()[:3]
            with open(f"/proc/{pid}/comm", encoding="utf-8", errors="replace") as f:
                name = f.read().strip()
        except (OSError, ValueError):
            continue
        out[name] = out.get(name, 0) + (int(resident) - int(shared)) * page
    return sorted(out.items(), key=lambda x: -x[1])[:n]


class MemRelief:
    """Vigila la memoria en un hilo. `on_done(liberado, apps, swap_llena, % usado, mayores)` avisa del resultado."""

    def __init__(self, on_done, enabled=lambda: True, root=None, read_mem=meminfo, read=read_apps, take=reclaim,
                 top=biggest, post=None):
        self.on_done, self.enabled, self.root = on_done, enabled, root or apps_dir()
        self.read_mem, self.read, self.take, self.top = read_mem, read, take, top
        self.post = post or (lambda f: GLib.idle_add(lambda: f() and False))
        self._since = self._before = self._last = None

    def start(self):
        threading.Thread(target=self._loop, daemon=True).start()
        return self

    def _loop(self):
        while True:
            time.sleep(EVERY)
            if self.enabled():
                self.step(time.monotonic())
            else:
                self._since = None

    def step(self, now):
        mem = self.read_mem()
        total, free = mem["MemTotal"], mem["MemAvailable"]
        if 100.0 * free / total >= LOW:
            self._since = None
            return
        if self._last is not None and now - self._last < QUIET:
            self._since = None
            return
        if self._since is None:
            self._since, self._before = now, self.read(self.root)
            return
        if now - self._since < HOLD:
            return
        secs, self._last, self._since = now - self._since, now, None
        room = mem["SwapTotal"] * SWAP_MAX / 100 - (mem["SwapTotal"] - mem["SwapFree"])
        asked = plan(self._before, self.read(self.root), secs, min(total * GOAL / 100 - free, room)) if room > 0 else []
        for group, size in asked:
            self.take(self.root, group, size)
        freed = max(0, self.read_mem()["MemAvailable"] - free) if asked else 0
        used, top = 100.0 * (total - free) / total, self.top()
        self.post(lambda: self.on_done(freed, [app_name(g) for g, _ in asked], room <= 0, used, top))
