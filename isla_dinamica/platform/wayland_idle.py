"""Inactividad de teclado y ratón en Wayland con ext-idle-notify v2, sin dependencias (ctypes).

`get_input_idle_notification` (versión 2 del protocolo) avisa solo por falta de input: ignora los
inhibidores de inactividad (un navegador con vídeo, Claude Desktop…), que sí silencian a swayidle y a
`get_idle_notification`. Para Presencia es lo correcto: la cámara decide si sigues ahí.

Cliente mínimo sobre libwayland-client con su propia conexión y su propio hilo. Las interfaces del
protocolo se describen aquí (equivalen a lo que genera wayland-scanner con ext-idle-notify-v1.xml);
wl_registry y wl_seat vienen exportadas por la biblioteca.
"""
import ctypes
import threading
import time

from ..util.proc import dbg

NOTIFIER = b"ext_idle_notifier_v1"
SEAT = b"wl_seat"
NEED_VERSION = 2          # get_input_idle_notification llegó en la versión 2


class WlMessage(ctypes.Structure):
    _fields_ = [("name", ctypes.c_char_p), ("signature", ctypes.c_char_p),
                ("types", ctypes.POINTER(ctypes.c_void_p))]


class WlInterface(ctypes.Structure):
    _fields_ = [("name", ctypes.c_char_p), ("version", ctypes.c_int),
                ("method_count", ctypes.c_int), ("methods", ctypes.POINTER(WlMessage)),
                ("event_count", ctypes.c_int), ("events", ctypes.POINTER(WlMessage))]


def _messages(items):
    arr = (WlMessage * len(items))()
    for i, (name, sig, types) in enumerate(items):
        arr[i] = WlMessage(name, sig, types)
    return arr


GLOBAL = ctypes.CFUNCTYPE(None, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint32, ctypes.c_char_p,
                          ctypes.c_uint32)
GLOBAL_REMOVE = ctypes.CFUNCTYPE(None, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint32)
EVENT = ctypes.CFUNCTYPE(None, ctypes.c_void_p, ctypes.c_void_p)

MARSHAL_DESTROY = 1       # WL_MARSHAL_FLAG_DESTROY


def choose_globals(globs):
    """De los globales anunciados [(nombre, interfaz, versión)], el notifier (v≥2) y el primer asiento:
    ((nombre, versión), (nombre, versión)) o None si falta alguno. Función pura."""
    notifier = next(((n, v) for n, i, v in globs if i == NOTIFIER and v >= NEED_VERSION), None)
    seat = next(((n, v) for n, i, v in globs if i == SEAT), None)
    return (notifier, seat) if notifier and seat else None


class WaylandIdle:
    """Avisa `on_idle(ts)` tras `after` segundos sin teclado/ratón y `on_active(ts)` al volver."""

    def __init__(self, lib=None, clock=time.monotonic):
        self.lib = lib or ctypes.CDLL("libwayland-client.so.0")
        self.clock = clock
        self._setup_lib()
        self.display = self.registry = self.notifier = self.seat = self.notification = None
        self._globs, self._keep = [], []          # _keep: que ctypes no libere los callbacks
        self.after, self.on_idle, self.on_active = 60, None, None
        self.error = None
        self._lock = threading.Lock()


    def _setup_lib(self):
        lib = self.lib
        lib.wl_display_connect.restype = ctypes.c_void_p
        lib.wl_display_connect.argtypes = [ctypes.c_char_p]
        for f in ("wl_display_roundtrip", "wl_display_dispatch", "wl_display_flush"):
            getattr(lib, f).restype = ctypes.c_int
            getattr(lib, f).argtypes = [ctypes.c_void_p]
        lib.wl_display_disconnect.argtypes = [ctypes.c_void_p]
        lib.wl_proxy_get_version.restype = ctypes.c_uint32
        lib.wl_proxy_get_version.argtypes = [ctypes.c_void_p]
        lib.wl_proxy_add_listener.restype = ctypes.c_int
        lib.wl_proxy_add_listener.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
        lib.wl_proxy_marshal_flags.restype = ctypes.c_void_p
        self.registry_iface = WlInterface.in_dll(lib, "wl_registry_interface")
        self.seat_iface = WlInterface.in_dll(lib, "wl_seat_interface")
        # interfaces del protocolo, como las generaría wayland-scanner
        self.notif_iface = WlInterface()
        self._notif_methods = _messages([(b"destroy", b"", None)])
        self._notif_events = _messages([(b"idled", b"", None), (b"resumed", b"", None)])
        self.notif_iface.name, self.notif_iface.version = b"ext_idle_notification_v1", NEED_VERSION
        self.notif_iface.method_count, self.notif_iface.methods = 1, self._notif_methods
        self.notif_iface.event_count, self.notif_iface.events = 2, self._notif_events
        # tipos de los argumentos «nuo»: objeto nuevo, milisegundos y asiento
        self._get_types = (ctypes.c_void_p * 3)(ctypes.addressof(self.notif_iface), None,
                                                ctypes.addressof(self.seat_iface))
        self._notifier_methods = _messages([(b"destroy", b"", None),
                                            (b"get_idle_notification", b"nuo", self._get_types),
                                            (b"get_input_idle_notification", b"2nuo", self._get_types)])
        self.notifier_iface = WlInterface(NOTIFIER, NEED_VERSION, 3, self._notifier_methods, 0, None)

    def _marshal(self, proxy, opcode, iface, version, flags, *args):
        return self.lib.wl_proxy_marshal_flags(
            ctypes.c_void_p(proxy), ctypes.c_uint32(opcode),
            ctypes.c_void_p(ctypes.addressof(iface) if iface is not None else None),
            ctypes.c_uint32(version), ctypes.c_uint32(flags), *args)

    def _bind(self, name, iface, version):
        return self._marshal(self.registry, 0, iface, version, 0, ctypes.c_uint32(name),
                             ctypes.c_char_p(iface.name), ctypes.c_uint32(version), ctypes.c_void_p(None))


    def connect(self):
        """Conecta y se queda con el notifier y el asiento. False si el compositor no lo ofrece."""
        self.display = self.lib.wl_display_connect(None)
        if not self.display:
            self.error = "Sin conexión con el compositor Wayland"
            return False
        self.registry = self._marshal(self.display, 1, self.registry_iface,
                                      self.lib.wl_proxy_get_version(self.display), 0, ctypes.c_void_p(None))
        listener = (ctypes.c_void_p * 2)(
            ctypes.cast(self._keep_cb(GLOBAL(self._on_global)), ctypes.c_void_p),
            ctypes.cast(self._keep_cb(GLOBAL_REMOVE(lambda *_: None)), ctypes.c_void_p))
        self._keep.append(listener)
        self.lib.wl_proxy_add_listener(self.registry, listener, None)
        self.lib.wl_display_roundtrip(self.display)
        found = choose_globals(self._globs)
        if not found:
            self.error = "El compositor no ofrece ext-idle-notify v2"
            self.close()
            return False
        (nn, nv), (sn, _sv) = found
        self.notifier = self._bind(nn, self.notifier_iface, NEED_VERSION if nv >= NEED_VERSION else nv)
        self.seat = self._bind(sn, self.seat_iface, 1)
        return bool(self.notifier and self.seat)

    def _keep_cb(self, cb):
        self._keep.append(cb)
        return cb

    def _on_global(self, _data, _registry, name, interface, version):
        self._globs.append((name, interface, version))

    def close(self):
        if self.display:
            self.lib.wl_display_disconnect(self.display)
        self.display = self.registry = self.notifier = self.seat = self.notification = None


    def _arm(self):
        """(Re)crea la notificación de input con el umbral actual. Se llama con el lock tomado."""
        if self.notification:
            self._marshal(self.notification, 0, None, NEED_VERSION, MARSHAL_DESTROY)
        n = self._marshal(self.notifier, 2, self.notif_iface, NEED_VERSION, 0, ctypes.c_void_p(None),
                          ctypes.c_uint32(int(self.after * 1000)), ctypes.c_void_p(self.seat))
        listener = (ctypes.c_void_p * 2)(
            ctypes.cast(self._keep_cb(EVENT(lambda *_: self.on_idle(self.clock()))), ctypes.c_void_p),
            ctypes.cast(self._keep_cb(EVENT(lambda *_: self.on_active(self.clock()))), ctypes.c_void_p))
        self._keep.append(listener)
        self.lib.wl_proxy_add_listener(n, listener, None)
        self.notification = n
        self.lib.wl_display_flush(self.display)

    def set_after(self, after):
        """Nuevo umbral: se cambia la notificación (desde cualquier hilo)."""
        with self._lock:
            self.after = after
            if self.display and self.notifier:
                self._arm()

    def run(self, after, on_idle, on_active):
        """Bucle bloqueante (llamar en un hilo). Devuelve si la conexión se pierde."""
        self.after, self.on_idle, self.on_active = after, on_idle, on_active
        with self._lock:
            self._arm()
        while self.lib.wl_display_dispatch(self.display) != -1:
            pass
        self.error = "Se perdió la conexión con el compositor"
        dbg("wayland idle", self.error)


_PROBE = None


def input_idle_supported():
    """¿El compositor ofrece ext-idle-notify v2? Se pregunta una vez (conexión de prueba)."""
    global _PROBE
    if _PROBE is None:
        try:
            w = WaylandIdle()
            _PROBE = w.connect()
            w.close()
        except (OSError, AttributeError, ValueError):
            _PROBE = False
    return _PROBE
