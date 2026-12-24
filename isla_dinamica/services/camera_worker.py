"""Proceso hijo de un solo uso: abre la cámara, busca caras y las compara con la galería.

La isla lo lanza solo cuando mira (cada 10 s con inactividad, la muestra diaria y el registro), para
no tener OpenCV + numpy (≈122 MB) residentes. Petición y respuesta en JSON por stdin/stdout: la
imagen nunca toca el disco y de ella solo sale una miniatura cuando hace falta preguntar.
"""
import base64
import json
import sys

THUMB_W = 160      # ancho de la miniatura de «¿Eras tú?»


def make_thumb(frame):
    import cv2
    h, w = frame.shape[:2]
    th = max(1, round(h * THUMB_W / w))
    rgb = cv2.cvtColor(cv2.resize(frame, (THUMB_W, th)), cv2.COLOR_BGR2RGB)
    return {"w": THUMB_W, "h": th, "rgb": base64.b64encode(rgb.tobytes()).decode("ascii")}


def _floats(v):
    if v is None:
        return None
    return [float(x) for x in (v.ravel() if hasattr(v, "ravel") else v)]


def _identity(req):
    from .identity import Gallery, IdentityVerifier
    rec = None
    if req.get("sface"):
        # el modelo ya lo comprobó la isla (tamaño y SHA-256)
        import cv2
        rec = cv2.FaceRecognizerSF.create(req["sface"], "", backend_id=0, target_id=0)
    return IdentityVerifier(Gallery(req["gallery"]), recognizer=rec)


def handle(req, detector=None, identity=None, thumb=make_thumb):
    """Una captura. `seen` None = sin datos (cámara ocupada, error): la isla nunca bloquea por eso."""
    if detector is None:
        from .face_detector import FaceDetector
        detector = FaceDetector(device=req.get("device", 0))
        detector.YUNET = req.get("yunet") or detector.YUNET
    frame, faces = detector.capture()
    out = {"seen": None, "faces": [], "label": None, "feature": None, "sample": None, "thumb": None,
           "error": detector.error}
    if frame is None:
        return out
    out["seen"], out["faces"] = bool(faces), [_floats(f) for f in faces]
    if not faces:
        return out
    ident = identity or _identity(req)
    if ident.available():
        label, feature = ident.inspect(frame, faces)
        out["label"], out["feature"] = label, _floats(feature)
    # muestra para registrar o actualizar la galería (solo con un rostro claro)
    out["sample"] = _floats(ident.enroll_feature(frame, faces))
    if out["feature"] is not None or out["sample"] is not None:
        out["thumb"] = thumb(frame)
    return out


def main():
    try:
        out = handle(json.loads(sys.stdin.read() or "{}"))
    except Exception as e:
        out = {"seen": None, "faces": [], "error": f"Error de cámara: {e}"}
    sys.stdout.write(json.dumps(out))


if __name__ == "__main__":
    main()
