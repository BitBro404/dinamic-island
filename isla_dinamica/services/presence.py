"""Sensor de presencia: si no hay nadie frente a la cámara ni teclado/ratón, bloquear y apagar la pantalla."""
import importlib.util
import json
import os
import random
import subprocess
import sys
import threading
import time

from gi.repository import GLib, Gio

from ..platform.idle import IdleWatch  # noqa: F401  (se reexporta: tests y Presence la usan desde aquí)
from ..util.proc import dbg
from .identity import (MODEL_DIR, MODELS, PROMPT_TIMEOUT, RECENT_INPUT, Gallery, ModelError,
                       _valid, decide, ensure_models, next_sample_time)

CHECK_EVERY = 10          # segundos entre revisiones de la cámara mientras estás inactivo
LEAD = 30                 # si ya te vio, se vuelve a mirar estos segundos antes del aviso
_HELD = ("paused", "off_hours")


def _minutes(hhmm):
    h, m = hhmm.split(":")
    return int(h) * 60 + int(m)


def in_schedule(dt, start="08:00", end="18:00", days=(0, 1, 2, 3, 4)):
    """¿Está dt (hora local) dentro de la franja? days: 0 = lunes … 6 = domingo. start == end → todo el día.
    Si la franja cruza la medianoche, la madrugada pertenece al día en que empezó."""
    s, e, now = _minutes(start), _minutes(end), dt.hour * 60 + dt.minute
    wd = dt.weekday()
    if s == e:
        return wd in days
    if s < e:
        return wd in days and s <= now < e
    if now >= s:
        return wd in days
    return now < e and (wd - 1) % 7 in days


_LABELS = {"off": "Apagado", "no_cv": "Sin OpenCV", "off_hours": "Fuera de horario", "paused": "En pausa",
           "active": "Vigilando", "watching": "Vigilando", "present": "Te ve", "warning": "Bloqueando",
           "locked": "Bloqueado", "lock_failed": "No se pudo bloquear", "other": "Otra persona",
           "confirm": "¿Eras tú?"}
LOCK_FAILED = "No se pudo bloquear la sesión: la pantalla sigue encendida"
LOOK_ME_SECS = 2.5        # cuánto dura la cara 😉 en la burbuja


def presence_label(state):
    """Texto corto del estado (casilla rápida y página)."""
    return _LABELS.get(state, "")


class PresenceLogic:
    """Decide cuándo avisar y bloquear. Sin hilos ni cámara: los tiempos llegan como argumento."""

    def __init__(self, minutes=5, warn=30, check_after=60):
        self.minutes, self.warn, self.check_after = minutes, warn, check_after
        self.idle_since = None        # sin input desde (None = hay input)
        self.ok_at = float("-inf")    # última vez que «todo bien» (pausa, fuera de horario)
        self.last_face = float("-inf")
        self.last_check = float("-inf")
        self.seen = False
        self.confirmed = False        # la última revisión te vio de verdad (no por duda ni cámara ocupada)
        self.paused = 0
        self.locked = False
        self.state = "active"

    # ── eventos ──
    def input_idle(self, now):
        self.idle_since = now - self.check_after

    def input_active(self, now):
        self.idle_since, self.locked, self.seen = None, False, False

    def face(self, now, seen, busy=False):
        self.last_check = now
        self.seen = bool(seen or busy)
        self.confirmed = bool(seen) and not busy
        if self.seen:
            self.last_face = now

    def pause_until(self, ts):
        self.paused = ts

    # ── estado ──
    def _absent_from(self):
        return max(self.idle_since, self.ok_at, self.last_face)

    def step(self, now, scheduled=True):
        if self.paused > now or not scheduled:
            self.ok_at = now
            self.state = "paused" if self.paused > now else "off_hours"
            return self.state
        if self.state in _HELD:
            self.ok_at = now
        if self.locked:
            self.state = "locked"
        elif self.idle_since is None:
            self.state = "active"
        else:
            gone = now - self._absent_from()
            if gone >= self.minutes * 60:
                self.locked = True
                self.state = "lock"
            elif gone >= self.minutes * 60 - self.warn:
                self.state = "warning"
            else:
                self.state = "present" if self.seen else "watching"
        return self.state

    def needs_check(self, now):
        # ya te vio: no hace falta mirar otra vez hasta poco antes del aviso
        every = max(CHECK_EVERY, self.minutes * 60 - self.warn - LEAD) if self.confirmed else CHECK_EVERY
        return self.state in ("watching", "present", "warning") and now - self.last_check >= every

    def seconds_left(self, now):
        if self.idle_since is None or self.locked or self.state in _HELD:
            return None
        return max(0, self.minutes * 60 - (now - self._absent_from()))


class FaceDetector:
    """¿Hay una cara frente a la cámara? Todo en memoria: ninguna imagen se guarda.
    detect() → True / False, o None si no se puede saber (sin OpenCV, cámara ocupada o con error)."""
    CASCADES = "/usr/share/opencv4/haarcascades"
    YUNET = os.path.join(MODEL_DIR, MODELS["yunet"][0])
    LEGACY_YUNET = os.path.expanduser("~/.local/share/isla-dinamica/face_detection_yunet.onnx")
    INSTALL = "Instala OpenCV: sudo apt install python3-opencv opencv-data"
    FRAMES, WARMUP = 4, 5

    def __init__(self, device=0, cascade_dir=CASCADES):
        self.device, self.cascade_dir = device, cascade_dir
        self.cv, self.haar, self.yunet, self.error = None, [], None, None

    def _load_yunet(self):
        """YuNet puede descargarse después de arrancar: se carga en la primera revisión útil."""
        if self.yunet is not None or self.cv is None or not hasattr(self.cv, "FaceDetectorYN"):
            return
        for path in (self.YUNET, self.LEGACY_YUNET):
            if os.path.exists(path):
                try:
                    self.yunet = self.cv.FaceDetectorYN.create(path, "", (320, 240), 0.7)
                    return
                except self.cv.error:
                    pass

    def _cascades(self):
        names = ("haarcascade_frontalface_default.xml", "haarcascade_profileface.xml")
        return [p for p in (os.path.join(self.cascade_dir, n) for n in names) if os.path.exists(p)]

    def available(self):
        """¿Se puede mirar? Sin importar OpenCV: cv2 + numpy ocupan ≈120 MB y solo hacen falta al mirar."""
        if self.cv:
            self._load_yunet()
            return True
        if importlib.util.find_spec("cv2") is None or not self._cascades():
            self.error = self.INSTALL
            return False
        self.error = None
        return True

    def load(self):
        """Importa OpenCV y carga los clasificadores; solo en el proceso que va a usar la cámara."""
        if self.cv:
            self._load_yunet()
            return True
        if not self.available():
            return False
        try:
            import cv2
        except ImportError:
            self.error = self.INSTALL
            return False
        haar = [c for c in (cv2.CascadeClassifier(p) for p in self._cascades()) if not c.empty()]
        if not haar:
            self.error = self.INSTALL
            return False
        self.cv, self.haar, self.error = cv2, haar, None
        self._load_yunet()
        return True

    def faces(self, frame):
        """Caras detectadas en una imagen: filas [x, y, w, h, …] (YuNet añade puntos y score)."""
        if not self.load():
            return []
        cv2 = self.cv
        if self.yunet is not None:
            h, w = frame.shape[:2]
            self.yunet.setInputSize((w, h))
            _n, found = self.yunet.detect(frame)
            if found is not None:
                return [list(map(float, row)) for row in found]
        gray = cv2.equalizeHist(cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY))
        out = []
        for i, c in enumerate(self.haar):
            imgs = (gray, cv2.flip(gray, 1)) if i else (gray,)     # perfil: los dos lados
            for img in imgs:
                for x, y, w, h in c.detectMultiScale(img, scaleFactor=1.1, minNeighbors=5, minSize=(40, 40)):
                    out.append([float(v) for v in (x, y, w, h)])
        return out

    def detect_frame(self, frame):
        return bool(self.faces(frame))

    def capture(self, frame=None):
        """(imagen, caras) con una sola apertura de cámara; sin imagen y sin datos → (None, [])."""
        if frame is None:
            if not self.load():
                return None, []
            cv2 = self.cv
            cap = cv2.VideoCapture(self.device, cv2.CAP_V4L2)
            try:
                if not cap.isOpened():
                    return None, []
                cap.set(cv2.CAP_PROP_FRAME_WIDTH, 640)
                cap.set(cv2.CAP_PROP_FRAME_HEIGHT, 480)
                last = (None, [])
                for i in range(self.WARMUP + self.FRAMES):   # los primeros salen oscuros (autoexposición)
                    ok, shot = cap.read()
                    if not ok:
                        continue
                    found = self.faces(shot) if i >= self.WARMUP else []
                    if found:
                        return shot, found
                    last = (shot, [])
                return last
            except cv2.error:
                return None, []
            finally:
                cap.release()
        try:
            return frame, self.faces(frame)
        except Exception:
            return frame, []

    def detect(self):
        frame, faces = self.capture()
        return None if frame is None else bool(faces)


class Shot:
    """Captura hecha en el worker. Hace de «frame» opaco para Presence: la isla nunca tiene la
    imagen completa, solo lo calculado y, si hay que preguntar, una miniatura en RAM."""
    __slots__ = ("label", "feature", "sample", "thumb")

    def __init__(self, data):
        self.label, self.feature = data.get("label"), data.get("feature")
        self.sample, self.thumb = data.get("sample"), data.get("thumb")


def _run_worker(req, timeout):
    """Lanza `camera_worker` con un Python aislado (-I), entorno mínimo y PATH fijo."""
    pkg_parent = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    code = (f"import sys; sys.path.insert(0, {pkg_parent!r}); "
            "from isla_dinamica.services.camera_worker import main; main()")
    env = {"PATH": "/usr/local/bin:/usr/bin:/bin", "HOME": os.path.expanduser("~")}
    out = subprocess.run([sys.executable, "-I", "-c", code], input=json.dumps(req), capture_output=True,
                         text=True, timeout=timeout, env=env, check=False)
    return json.loads(out.stdout) if out.stdout.strip() else None


def _is_faces(v):
    return isinstance(v, list) and all(
        isinstance(f, list) and all(isinstance(x, (int, float)) for x in f) for f in v)


class WorkerDetector(FaceDetector):
    """FaceDetector que mira en un proceso aparte: OpenCV y numpy (≈122 MB) no viven en la isla."""
    TIMEOUT = 15
    BAD = "Respuesta inválida de la cámara"

    def __init__(self, gallery_path=None, device=0, cascade_dir=FaceDetector.CASCADES, run=None,
                 sface=lambda: None):
        super().__init__(device, cascade_dir)
        self.gallery_path = gallery_path or Gallery().path
        self.run, self.sface = run or _run_worker, sface

    def load(self):
        return self.available()

    def capture(self, frame=None):
        if not self.available():
            return None, []
        req = {"op": "capture", "device": self.device, "gallery": self.gallery_path, "sface": self.sface()}
        try:
            r = self.run(req, self.TIMEOUT)
        except subprocess.TimeoutExpired:
            self.error = "La cámara no respondió a tiempo"
            return None, []
        except (OSError, ValueError) as e:
            self.error = str(e)
            return None, []
        if not isinstance(r, dict):
            self.error = self.BAD
            return None, []
        seen, faces = r.get("seen"), r.get("faces")
        if seen is None:
            self.error = r.get("error") if isinstance(r.get("error"), str) else self.BAD
            return None, []
        if not isinstance(seen, bool) or not _is_faces(faces):
            self.error = self.BAD
            return None, []
        self.error = None
        return Shot(r), faces


class WorkerIdentity:
    """Identidad con la misma interfaz que IdentityVerifier, pero el cálculo lo hizo el worker."""

    def __init__(self, gallery, model_path=None, check=None, model_ok=None):
        self.gallery, self.error = gallery, None
        self.model_path = model_path or os.path.join(MODEL_DIR, MODELS["sface"][0])
        self._check = check or (lambda p: _valid(p, MODELS["sface"][1], MODELS["sface"][2]))
        self._model_ok, self._seen, self._ok = model_ok, None, False

    def model_ok(self):
        """SHA-256 del modelo (38 MB) solo cuando cambia el archivo, no en cada revisión."""
        if self._model_ok is not None:
            return self._model_ok()
        try:
            st = os.stat(self.model_path)
        except OSError:
            return False
        key = (st.st_size, st.st_mtime_ns)
        if key != self._seen:
            self._seen, self._ok = key, bool(self._check(self.model_path))
        return self._ok

    def sface(self):
        return self.model_path if self.model_ok() else None

    def has_recognizer(self):
        return self.model_ok()

    def available(self):
        return self.gallery.enrolled and self.model_ok()

    def inspect(self, shot, faces):
        if isinstance(shot, Shot) and shot.label:
            return shot.label, shot.feature
        return "unknown", None

    def enroll_feature(self, shot, faces):
        return shot.sample if isinstance(shot, Shot) else None


def _session_bus():
    return Gio.bus_get_sync(Gio.BusType.SESSION, None)


def _platform_action(kind):
    """Acción por defecto: la cadena de `platform/` elige el método según el escritorio."""
    from ..platform.lock import Locker
    from ..platform.screen import Screen

    def action():
        bus = _session_bus()
        if kind == "lock":
            return Locker(bus).lock()
        screen = Screen(bus)
        return screen.off() if kind == "screen_off" else screen.on()
    return action


DEFAULT_ACTIONS = {k: _platform_action(k) for k in ("lock", "screen_off", "screen_on")}


class Presence:
    """Sensor de presencia: une inactividad (swayidle), cámara (FaceDetector), horario y pausa.
    Estados: off, no_cv, off_hours, paused, active, watching, present, warning, locked."""

    def __init__(self, config, on_change, on_lock, enabled, in_call=lambda: False, detector=None,
                 actions=None, start=True, clock=time.monotonic, wall=None, epoch=time.time,
                 camera_busy=None, post=None, desktop=None, bus=None, identity=None, gallery=None,
                 models=None, models_dir=None, fetch=None, rand=None):
        from datetime import datetime
        from .privacy import camera_users
        self.cfg, self.on_change, self.on_lock = config, on_change, on_lock
        self.enabled, self.in_call = enabled, in_call
        self.actions = actions or DEFAULT_ACTIONS
        self.clock, self.wall, self.epoch = clock, wall or datetime.now, epoch
        self.camera_busy = camera_busy or (lambda: bool(camera_users()))
        self.post = post or (lambda f: GLib.idle_add(lambda: f() and False))
        self.logic = PresenceLogic()
        self.mutex = threading.RLock()
        self.state, self.error, self.last_seen, self.test_result = "off", None, None, None
        self.screen_off, self._shown, self.idle = False, None, None
        self.lock_failed = False      # el último intento de bloqueo falló (se limpia al volver a usar el equipo)
        self.gallery = gallery if gallery is not None else Gallery()
        self.identity = identity if identity is not None else WorkerIdentity(self.gallery)
        # la cámara y OpenCV viven en otro proceso; aquí solo llega el resultado
        self.detector = detector or WorkerDetector(self.gallery.path,
                                                   sface=lambda: getattr(self.identity, "sface", lambda: None)())
        self.models, self.models_dir, self.fetch = models, models_dir, fetch
        self.rand = rand or random.random
        self.camera_mutex = threading.Lock()   # nunca dos aperturas de cámara a la vez
        self.enrolling, self.pending_prompt, self.last_input_at = False, None, None
        # (cara, momento) de la última revisión: lo que enseña la burbuja (ver look_now)
        self.look = None
        self._sync()
        if start:
            self.idle = IdleWatch(self.check_after(), self._idle, self._active, desktop=desktop, bus=bus)
            threading.Thread(target=self._loop, daemon=True).start()

    @property
    def conf(self):
        return self.cfg.data["presence"]

    def check_after(self):
        """Segundos sin input antes de empezar a mirar: deja tiempo a varias revisiones antes del aviso."""
        c = self.conf
        return int(min(60, max(10, c["minutes"] * 60 - c["warn"] - 20)))

    def _sync(self):
        c, lg = self.conf, self.logic
        lg.minutes, lg.warn, lg.check_after = c["minutes"], c["warn"], self.check_after()
        if self.idle and self.idle.after != lg.check_after:
            self.idle.set_after(lg.check_after)

    # ── eventos de inactividad (llegan desde el hilo de swayidle) ──
    def _idle(self, now):
        with self.mutex:
            self._sync()
            self.logic.input_idle(now)

    def _active(self, now):
        with self.mutex:
            self.logic.input_active(now)
            self.last_input_at = now
            self.look = None
            was_off, self.screen_off = self.screen_off, False
            self.lock_failed = False
        if was_off:
            self.actions["screen_on"]()
        self._notify()

    def _capture(self):
        with self.camera_mutex:
            if hasattr(self.detector, "capture"):
                return self.detector.capture()
            # compatibilidad con detectores que solo exponen detect()
            seen = self.detector.detect()
            return (None if seen is None else "legacy"), ([[0, 0, 1, 1]] if seen else [])

    # ── bucle ──
    def _loop(self):
        while True:
            try:
                self._tick()
            except Exception as e:       # que un fallo raro no mate el sensor
                dbg("presence", e)
            time.sleep(1)

    def _tick(self):
        now = self.clock()
        with self.mutex:
            self._sync()
            lg = self.logic
            c = self.conf
            if not self.enabled() or not self.detector.available():
                # apagado o sin OpenCV: al volver a funcionar, empezar a contar desde cero
                lg.ok_at = now
                if self.enabled():
                    self.state, self.error = "no_cv", self.detector.error
                else:
                    self.state = "off"
            else:
                self.error = None
                lg.pause_until(now + 1 if self.epoch() < c["paused_until"] else 0)
                scheduled = in_schedule(self.wall(), c["start"], c["end"], c["days"])
                st = lg.step(now, scheduled)
                if lg.needs_check(now):
                    busy = self.in_call() or self.camera_busy()
                    if busy or self.enrolling or self.pending_prompt is not None:
                        # sin datos, llamada o pregunta pendiente = presente: nunca bloquear a ciegas
                        lg.face(now, None, True)
                    else:
                        self.look = ("checking", now)
                        self.post(self.on_change)
                        frame, faces = self._capture()
                        seen = None if frame is None else bool(faces)
                        label, feature = None, None
                        enrolled = bool(seen and self.recognizes() and self.identity.available())
                        # sin cara sí que es ausencia: solo se pregunta cuando hay una cara dudosa
                        if enrolled:
                            label, feature = self.identity.inspect(frame, faces)
                        use_seen, use_busy = decide(label, seen, seen is None, enrolled)
                        lg.face(now, use_seen, use_busy)
                        # con duda no se enseña ninguna cara
                        self.look = None if use_busy else ("me" if use_seen else "away", self.clock())
                        if seen:
                            self.last_seen = self.epoch()
                        if label == "unknown" and feature is not None and frame is not None:
                            self.pending_prompt = {"frame": frame, "feature": feature,
                                                   "expires": now + PROMPT_TIMEOUT, "source": "doubt"}
                    st = lg.step(now, scheduled)
                elif (scheduled and lg.state not in _HELD and not self.enrolling and self.recognizes() and
                      self.pending_prompt is None and self._daily_due(now) and
                      not (self.in_call() or self.camera_busy())):
                    # muestra diaria: se comparte la captura con la revisión de identidad; nunca se guarda la foto
                    frame, faces = self._capture()
                    if frame is not None and faces:
                        feature = self.identity.enroll_feature(frame, faces)
                        if feature is not None:
                            self.pending_prompt = {"frame": frame, "feature": feature,
                                                   "expires": now + PROMPT_TIMEOUT, "source": "daily"}
                            self._schedule_sample()
                if self.pending_prompt is not None:
                    if now >= self.pending_prompt["expires"]:
                        self.pending_prompt = None
                    elif st not in ("locked", "warning", "lock_failed"):
                        st = "confirm"
                if st == "lock":
                    st = "locked"
                    if self.actions["lock"]():
                        self.screen_off = True
                        self.actions["screen_off"]()
                    else:
                        # sin bloqueo, apagar la pantalla dejaría la sesión abierta a oscuras: no se apaga
                        self.lock_failed = True
                    self.post(self.on_lock)
                if st in ("locked", "lock_failed", "active", "off_hours", "paused"):
                    self.look = None
                if self.lock_failed and st == "locked":
                    st, self.error = "lock_failed", LOCK_FAILED
                self.state = st
        self._notify()

    def _notify(self):
        left = self.seconds_left()
        key = (self.state, None if left is None else int(left), self.error, self.look_now(),
               None if self.pending_prompt is None else id(self.pending_prompt))
        if key != self._shown:
            self._shown = key
            self.post(self.on_change)

    def look_now(self):
        """Cara que debe mostrar la burbuja ahora: checking (🙂), me (😉, unos segundos) o away (👻)."""
        look = self.look
        if look is None or (look[0] == "me" and self.clock() - look[1] > LOOK_ME_SECS):
            return None
        return look[0]

    def seconds_left(self):
        if self.state not in ("watching", "present", "warning"):
            return None
        return self.logic.seconds_left(self.clock())

    # ── identidad y calibración ──
    def recognizes(self):
        """¿Comprueba que eres tú? Con «Reconocer mi rostro» apagado basta con que haya alguien."""
        return bool(self.conf.get("identity", True) and self.gallery.enrolled and self.identity is not None)

    def _daily_due(self, now):
        """¿Toca la muestra del día? Solo con input reciente y modelos listos."""
        return bool(self.gallery.enrolled and self.identity is not None and
                    self.identity.has_recognizer() and self.last_input_at is not None and
                    0 <= now - self.last_input_at <= RECENT_INPUT and self.gallery.next_sample_at and
                    self.epoch() >= self.gallery.next_sample_at)

    def _schedule_sample(self):
        c = self.conf
        when = next_sample_time(self.wall(), c["start"], c["end"], c["days"], rand=self.rand)
        self.gallery.next_sample_at = when.timestamp()

    def answer(self, yes):
        """Responde a «¿eras tú?»; un «sí» añade la muestra a la galería."""
        with self.mutex:
            prompt = self.pending_prompt
            if prompt is None:
                return
            self.pending_prompt = None
            now = self.clock()
            if yes and prompt.get("feature") is not None:
                try:
                    self.gallery.add(prompt["feature"], when=self.epoch())
                except OSError as e:
                    self.error = str(e)
            # evita repetir la misma pregunta en el ciclo siguiente
            self.logic.face(now, True, False)
            if self.state != "locked":
                self.state = "present"
        self._notify()

    def clear_identity(self):
        """Borra la galería y vuelve al modo de presencia anterior (cualquier cara cuenta)."""
        with self.mutex:
            self.gallery.clear()
            self.pending_prompt = None
            self.error = None
            if self.state == "confirm":
                self.state = "active"
        self._notify()

    def enroll(self, samples=3):
        """Descarga los modelos si faltan y registra una muestra (llamar desde un hilo)."""
        if self.enrolling:
            return
        with self.mutex:
            self.enrolling, self.test_result = True, "Mirando…"
        self._notify()
        result = "No veo a nadie"
        try:
            ensure_models(fetch=self.fetch, directory=self.models_dir, models=self.models)
            if self.identity is None or not self.identity.has_recognizer():
                # recién descargado y aun así no pasa la comprobación
                raise ModelError("el modelo de reconocimiento no es válido")
            feature = None
            for _ in range(samples):
                frame, faces = self._capture()
                feature = self.identity.enroll_feature(frame, faces)
                if feature is not None:
                    break
            if feature is not None:
                result = "Registrado" if self.gallery.add(feature, when=self.epoch()) else "No se pudo guardar"
                if self.gallery.enrolled:
                    self._schedule_sample()
        except Exception as e:
            result = f"Error: {e}"
        finally:
            with self.mutex:
                self.enrolling, self.test_result = False, result
            self._notify()

    # ── acciones de la interfaz ──
    def _set_pause(self, until):
        self.conf["paused_until"] = until
        try:
            self.cfg.save()
        except OSError:
            pass
        self._notify()

    def set_conf(self, key, value):
        """Cambia un ajuste si es válido (mismas reglas que al cargar config.json) y lo guarda."""
        from ..config import _PRESENCE_OK
        if key not in _PRESENCE_OK or not _PRESENCE_OK[key](value):
            return False
        if self.conf.get(key) != value:
            self.conf[key] = value
            if key == "identity" and not value:
                with self.mutex:
                    self.pending_prompt = None
            try:
                self.cfg.save()
            except OSError:
                pass
            self._shown = None
            self._notify()
        return True

    def pause(self, secs):
        self._set_pause(self.epoch() + secs)

    def pause_tomorrow(self):
        from datetime import datetime, timedelta
        t = datetime.fromtimestamp(self.epoch()) + timedelta(days=1)
        self._set_pause(t.replace(hour=0, minute=0, second=0, microsecond=0).timestamp())

    def resume(self):
        self._set_pause(0)

    @property
    def paused_until(self):
        return self.conf["paused_until"]

    def check_now(self):
        """Prueba la cámara una vez (botón «Probar ahora»), en otro hilo."""
        def work():
            if self.camera_busy():
                res = "La cámara la está usando otra app"
            else:
                seen = self.detector.detect()
                res = {True: "Te veo", False: "No veo a nadie"}.get(seen, self.detector.error or
                                                                    "No se pudo usar la cámara")
                if seen:
                    self.last_seen = self.epoch()
            self.test_result = res
            self.post(self.on_change)
        self.test_result = "Mirando…"
        threading.Thread(target=work, daemon=True).start()
