"""Approach B: patched llama-server (GGUF), same prompt/sampling as production. Usage:
run_llama.py <quant> <seq|grid> [ngl]   e.g. run_llama.py Q8_0 seq 99
"""

import base64
import json
import os
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).parent
SERVER = HERE / "llama.cpp/build/bin/llama-server"
PORT = 8091
PROMPT = "<|begin_of_sentence|>User: {marker}Extract all Tibetan text. Preserve line breaks.\nAssistant:\n"


def post(path: str, body: dict) -> dict:
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}{path}", json.dumps(body).encode(), {"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=600) as r:
        return json.load(r)


def wait_ready(proc: subprocess.Popen) -> None:
    while True:
        if proc.poll() is not None:
            raise SystemExit("llama-server exited")
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health", timeout=2) as r:
                if r.status == 200:
                    return
        except OSError:
            pass
        time.sleep(0.1)


def rss_gb(pid: int) -> float:
    out = subprocess.run(["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    return round(int(out or 0) / 1e6, 2)


def main() -> None:
    quant, regime = sys.argv[1], sys.argv[2]
    ngl = sys.argv[3] if len(sys.argv) > 3 else "99"
    mmproj = os.environ.get("MMPROJ", "f16")
    env = dict(os.environ, MTMD_SEQUENTIAL_IMAGE_POS="1" if regime == "seq" else "0")
    cmd = [str(SERVER), "-m", str(HERE / f"gguf/yigdzin-{quant}.gguf"), "--mmproj", str(HERE / f"gguf/yigdzin-mmproj-{mmproj}.gguf"),
           "--port", str(PORT), "-ngl", ngl, "-c", "8192", "--no-warmup", "-np", "1"]
    if ngl == "0":
        cmd += ["--no-mmproj-offload"]
    t0 = time.perf_counter()
    proc = subprocess.Popen(cmd, env=env, stdout=subprocess.DEVNULL, stderr=open(HERE / "server.log", "w"))
    try:
        wait_ready(proc)
        load_s = time.perf_counter() - t0
        with urllib.request.urlopen(f"http://127.0.0.1:{PORT}/props", timeout=5) as r:
            prompt = PROMPT.format(marker=json.load(r)["media_marker"])
        results = {"quant": quant, "regime": regime, "ngl": ngl, "mmproj": mmproj, "load_s": round(load_s, 2), "pages": {}}
        images = sorted((HERE / os.environ.get("TESTSET", "testset")).glob("*.png"))
        out_path = HERE / f"{os.environ.get('OUTPREFIX', 'out')}_llama_{quant}_{regime}_ngl{ngl}_mm{mmproj}.json"
        peak = 0.0
        for i, path in enumerate(images):
            b64 = base64.b64encode(path.read_bytes()).decode()
            t1 = time.perf_counter()
            r = post("/completion", {
                "prompt": {"prompt_string": prompt, "multimodal_data": [b64]},
                "temperature": 0, "n_predict": 2048, "cache_prompt": False,
                "dry_multiplier": 0.8, "dry_base": 1.75, "dry_allowed_length": 12,
                "dry_penalty_last_n": 8192, "dry_sequence_breakers": ["\u0001"],
            })
            dt = time.perf_counter() - t1
            peak = max(peak, rss_gb(proc.pid))
            tm = r.get("timings", {})
            results["pages"][path.stem] = {"s": round(dt, 2), "prompt_tokens": tm.get("prompt_n"), "new_tokens": tm.get("predicted_n"), "text": r["content"]}
            out_path.write_text(json.dumps(results, ensure_ascii=False, indent=1))
            print(f"[{i + 1}/{len(images)}] {path.stem}: {dt:.2f}s, {tm.get('prompt_n')} in / {tm.get('predicted_n')} out", flush=True)
        results["peak_rss_gb"] = peak
        out_path.write_text(json.dumps(results, ensure_ascii=False, indent=1))
        print("load", results["load_s"], "s; peak RSS", peak, "GB")
    finally:
        proc.terminate()
        proc.wait()


if __name__ == "__main__":
    main()
