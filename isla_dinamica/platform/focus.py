"""Traer al frente la ventana donde corre un proceso (Wayland con wlr-foreign-toplevel: labwc, sway, Hyprland…).

El protocolo solo da título e identificador de app, no el proceso: se busca la ventana cuya app coincide con
un antepasado del proceso y, si hay varias, la que lleva el nombre de la sesión en el título.
"""
import ctypes
import os
import re

from ..util.proc import dbg
from .wayland_idle import GLOBAL, GLOBAL_REMOVE, WaylandIdle, WlInterface, _messages

MANAGER = b"zwlr_foreign_toplevel_manager_v1"
VERSION = 1
P = ctypes.c_void_p
TEXT = ctypes.CFUNCTYPE(None, P, P, ctypes.c_char_p)
PTR = ctypes.CFUNCTYPE(None, P, P, P)
PLAIN = ctypes.CFUNCTYPE(None, P, P)


def ancestors(pid, proc="/proc"):
    """Nombres de los procesos desde `pid` hacia arriba, del más cercano al más lejano."""
    out = []
    while pid and pid > 1:
        try:
            with open(f"{proc}/{pid}/stat", encoding="utf-8", errors="replace") as f:
                raw = f.read()
        except OSError:
            break
        out.append(raw[raw.index("(") + 1:raw.rindex(")")])
        pid = int(raw[raw.rindex(")") + 2:].split()[1])
    return out


def _plain(text):
    return re.sub(r"[^a-z0-9]", "", text.lower())


def choose_window(windows, names, title):
    """Índice de la ventana [(app, título)] que corresponde a los procesos `names`, o None. Función pura."""
    for name in names:
        n = _plain(name)
        if len(n) < 4:              # «sh», «bash»… no son ventanas; «code» sí
            continue
        hits = []
        for i, (app, _t) in enumerate(windows):
            last = _plain(app.rsplit(".", 1)[-1])
            if last and (n in _plain(app) or (len(last) >= 4 and last in n)):
                hits.append(i)
        if hits:
            return next((i for i in hits if title and title.lower() in windows[i][1].lower()), hits[0])
    return None


class _Toplevels(WaylandIdle):
    """Conexión corta: lista las ventanas y activa una. Reutiliza el cliente mínimo de wayland_idle."""

    def open(self):
        lib = self.lib
        self.display = lib.wl_display_connect(None)
        if not self.display:
            return False
        handle = self.handle_iface = WlInterface()
        seat = (P * 1)(ctypes.addressof(self.seat_iface))
        none = (P * 4)()
        self._hm = _messages([(b"set_maximized", b"", None), (b"unset_maximized", b"", None),
                              (b"set_minimized", b"", None), (b"unset_minimized", b"", None),
                              (b"activate", b"o", seat)])
        self._he = _messages([(b"title", b"s", none), (b"app_id", b"s", none), (b"output_enter", b"o", none),
                              (b"output_leave", b"o", none), (b"state", b"a", none), (b"done", b"", None),
                              (b"closed", b"", None)])
        handle.name, handle.version = b"zwlr_foreign_toplevel_handle_v1", VERSION
        handle.method_count, handle.methods, handle.event_count, handle.events = 5, self._hm, 7, self._he
        new = (P * 1)(ctypes.addressof(handle))
        self._mm = _messages([(b"stop", b"", None)])
        self._me = _messages([(b"toplevel", b"n", new), (b"finished", b"", None)])
        self.manager_iface = WlInterface(MANAGER, VERSION, 1, self._mm, 2, self._me)
        self._keep += [seat, none, new]
        self.registry = self._marshal(self.display, 1, self.registry_iface, lib.wl_proxy_get_version(self.display), 0,
                                      P(None))
        self._listen(self.registry, GLOBAL(self._on_global), GLOBAL_REMOVE(lambda *_: None))
        lib.wl_display_roundtrip(self.display)
        manager = next((n for n, i, _v in self._globs if i == MANAGER), None)
        seat_name = next((n for n, i, _v in self._globs if i == b"wl_seat"), None)
        if manager is None or seat_name is None:
            return False
        self.windows = []                          # [[proxy, app, título]]
        self.seat = self._bind(seat_name, self.seat_iface, 1)
        self._listen(self._bind(manager, self.manager_iface, VERSION), PTR(self._on_window), PLAIN(lambda *_: None))
        for _ in range(2):                         # 1.ª: llegan las ventanas; 2.ª: sus títulos
            lib.wl_display_roundtrip(self.display)
        return True

    def _listen(self, proxy, *callbacks):
        table = (P * len(callbacks))(*(ctypes.cast(self._keep_cb(cb), P) for cb in callbacks))
        self._keep.append(table)
        self.lib.wl_proxy_add_listener(proxy, table, None)

    def _on_window(self, _data, _manager, proxy):
        win = [proxy, "", ""]
        self.windows.append(win)

        def put(i):
            return TEXT(lambda _d, _p, s: win.__setitem__(i, (s or b"").decode(errors="replace")))
        self._listen(proxy, put(2), put(1), PTR(lambda *_: None), PTR(lambda *_: None), PTR(lambda *_: None),
                     PLAIN(lambda *_: None), PLAIN(lambda *_: None))

    def activate(self, i):
        self._marshal(self.windows[i][0], 4, None, VERSION, 0, P(self.seat))
        self.lib.wl_display_roundtrip(self.display)


def focus_process(pid, title=""):
    """Trae al frente la ventana del proceso `pid`. False si el compositor no lo permite o no se encontró."""
    try:
        t = _Toplevels()
        try:
            if not t.open():
                return False
            i = choose_window([(w[1], w[2]) for w in t.windows], ancestors(pid), title)
            if i is None:
                return False
            t.activate(i)
            return True
        finally:
            t.close()
    except (OSError, AttributeError, ValueError) as e:
        dbg("focus:", e)
        return False
