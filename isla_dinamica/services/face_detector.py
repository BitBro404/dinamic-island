"""Detector de caras con OpenCV. Sin GTK ni GLib: también corre en el proceso de la cámara."""
import importlib.util
import os

from .identity import MODEL_DIR, MODELS


def _cascades_dir():
    """En Linux los trae el paquete opencv-data; en Windows vienen dentro del propio cv2."""
    if os.name != "nt":
        return "/usr/share/opencv4/haarcascades"
    spec = importlib.util.find_spec("cv2")
    return os.path.join(os.path.dirname(spec.origin), "data") if spec and spec.origin else ""


class FaceDetector:
    """¿Hay una cara frente a la cámara? Todo en memoria: ninguna imagen se guarda.
    detect() → True / False, o None si no se puede saber (sin OpenCV, cámara ocupada o con error)."""
    CASCADES = _cascades_dir()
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
            cap = cv2.VideoCapture(self.device, cv2.CAP_DSHOW if os.name == "nt" else cv2.CAP_V4L2)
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
