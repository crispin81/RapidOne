"""Converts Google's MediaPipe Multi-class Selfie Segmentation model (Apache-2.0) to ONNX for the
Edit Parts mask (src-tauri/src/parts.rs): models/selfie-multiclass-256.onnx, which is committed
(the installers carry it); this script is how it was made, to make it again.

    python -m venv venv && venv/bin/pip install tensorflow-cpu tf2onnx
    venv/bin/python scripts/convert-selfie-parts.py

Checked 7 Dec 2026 against MediaPipe's own ImageSegmenter on a portrait: with the input at -1..1
and a softmax over the six outputs (parts.rs does both), the same within 1e-5.
"""
import hashlib, subprocess, sys, urllib.request
from pathlib import Path

URL = "https://storage.googleapis.com/mediapipe-models/image_segmenter/selfie_multiclass_256x256/float32/1/selfie_multiclass_256x256.tflite"
SHA256 = "c6748b1253a99067ef71f7e26ca71096cd449baefa8f101900ea23016507e0e0"
models = Path(__file__).resolve().parent.parent / "models"
models.mkdir(exist_ok=True)
tfl = models / "selfie_multiclass_256x256.tflite"
if not tfl.is_file():
    urllib.request.urlretrieve(URL, tfl)
if hashlib.sha256(tfl.read_bytes()).hexdigest() != SHA256:
    sys.exit("the downloaded model isn't the one checked (sha256 differs)")
out = models / "selfie-multiclass-256.onnx"
subprocess.run([sys.executable, "-m", "tf2onnx.convert", "--tflite", str(tfl), "--output", str(out), "--opset", "17"], check=True)
print(out)
