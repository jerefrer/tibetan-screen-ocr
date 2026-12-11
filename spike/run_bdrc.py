import sys, os, json, time, glob, types
from unittest.mock import MagicMock
HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.join(HERE, "repo")
sys.path.insert(0, REPO)
# stub the Qt GUI modules (only imported for type/dataclass reasons by the pipeline modules)
for m in ["PySide6", "PySide6.QtWidgets", "PySide6.QtGui", "PySide6.QtCore"]:
    sys.modules[m] = MagicMock()
import cv2
from BDRC.Utils import import_local_model, get_platform
from BDRC.Data import Encoding, LineDetectionConfig
import BDRC.Inference as _inf
from BDRC.Inference import OCRPipeline
_inf.get_execution_providers = lambda: ['CPUExecutionProvider']  # app would pick CoreML on macOS; CoreML fails in sandbox and CPU is reproducible

def main():
    in_dir, out_json = sys.argv[1], sys.argv[2]
    name = sys.argv[3] if len(sys.argv) > 3 else "Woodblock"
    # app defaults (ocr_settings.json): line mode, k_factor 2.5, bbox_tolerance 3.0, no dewarp; Runner leaves merge_lines at run_ocr default (True)
    t0 = time.time()
    model = import_local_model(os.path.join(HERE, "OCRModels", name))
    line_cfg = LineDetectionConfig(model_file=os.path.join(REPO, "Models/Lines/PhotiLines.onnx"), patch_size=512)
    pipe = OCRPipeline(get_platform(), model.config, line_cfg)
    load_s = time.time() - t0
    pages = {}
    for p in sorted(glob.glob(os.path.join(in_dir, "*.png"))):
        stem = os.path.splitext(os.path.basename(p))[0]
        img = cv2.imread(p)
        t = time.time()
        status, res = pipe.run_ocr(img, k_factor=2.5, bbox_tolerance=3.0, target_encoding=Encoding.Unicode)
        dt = time.time() - t
        if status.name == "SUCCESS":
            text = "\n".join(l.text for l in res[2])
        else:
            text = ""
            print("FAILED", stem, res, file=sys.stderr)
        pages[stem] = {"s": round(dt, 3), "new_tokens": None, "text": text}
        if status.name != "SUCCESS":
            pages[stem]["error"] = str(res)
    json.dump({"engine": f"bdrc-app-{name}", "load_s": round(load_s, 3), "pages": pages}, open(out_json, "w"), ensure_ascii=False, indent=1)
    print(name, "avg s/img", sum(v["s"] for v in pages.values()) / max(1, len(pages)), "n", len(pages))
main()
