"""FaceDetector: sin OpenCV o sin cámara nunca dice «no hay nadie» (devuelve None)."""
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

from isla_dinamica.services.presence import FaceDetector  # noqa: E402

try:
    import cv2  # noqa: F401
    import numpy as np
    HAVE_CV = os.path.exists(os.path.join(FaceDetector.CASCADES, "haarcascade_frontalface_default.xml"))
except ImportError:
    HAVE_CV = False


class DetectorWithoutModelsTest(unittest.TestCase):
    def test_missing_cascades_unavailable(self):
        d = FaceDetector(cascade_dir="/no/existe")
        self.assertFalse(d.available())
        self.assertIn("python3-opencv", d.error)
        self.assertIsNone(d.detect())


class WorkerImportsTest(unittest.TestCase):
    def test_worker_does_not_need_gtk(self):
        # como lo lanza la isla en Rust: sin el inicio del paquete, que carga GTK
        pkg = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), "isla_dinamica")
        code = (f"import sys, types; p = types.ModuleType('isla_dinamica'); p.__path__ = [{pkg!r}]; "
                "sys.modules[p.__name__] = p; from isla_dinamica.services import camera_worker, face_detector; "
                "assert 'gi' not in sys.modules")
        subprocess.run([sys.executable, "-I", "-c", code], check=True)


@unittest.skipUnless(HAVE_CV, "OpenCV (python3-opencv + opencv-data) no instalado")
class DetectorWithOpenCVTest(unittest.TestCase):
    def test_available(self):
        self.assertTrue(FaceDetector().available())

    def test_blank_frame_has_no_face(self):
        d = FaceDetector()
        d.available()
        self.assertFalse(d.detect_frame(np.full((240, 320, 3), 128, np.uint8)))

    def test_yunet_can_load_after_models_are_downloaded(self):
        from unittest import mock
        d = FaceDetector()
        self.assertTrue(d.load())
        d.yunet = None
        with tempfile.TemporaryDirectory() as tmp:
            model = os.path.join(tmp, "yunet.onnx")
            with open(model, "wb") as f:
                f.write(b"modelo")
            with mock.patch.object(FaceDetector, "YUNET", model), \
                 mock.patch.object(FaceDetector, "LEGACY_YUNET", "/no/existe"), \
                 mock.patch.object(d.cv, "FaceDetectorYN") as yn:
                yn.create.return_value = "cargado"
                d.load()
                self.assertEqual(d.yunet, "cargado")

    def test_capture_returns_frame_and_faces(self):
        d = FaceDetector()
        d.available()
        frame = np.full((240, 320, 3), 128, np.uint8)
        got_frame, faces = d.capture(frame=frame)
        self.assertIs(got_frame, frame)
        self.assertEqual(faces, [])

    def test_missing_device_is_none(self):
        d = FaceDetector(device="/dev/video99")
        self.assertIsNone(d.detect())


if __name__ == "__main__":
    unittest.main()
