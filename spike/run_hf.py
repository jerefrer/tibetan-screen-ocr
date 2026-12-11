"""Approach A: HF transformers reference (sequential regime + DRY), per-image latency."""

import json
import resource
import sys
import time
from pathlib import Path

import torch
from PIL import Image

HERE = Path(__file__).parent
MODEL = HERE / "model"
sys.path.insert(0, str(MODEL))
from dry_logits_processor import make_hf_dry_processor  # noqa: E402
from transformers import AutoModelForImageTextToText, AutoProcessor, LogitsProcessor, LogitsProcessorList  # noqa: E402
import os  # noqa: E402


class OnCpu(LogitsProcessor):
    """Run the DRY processor on CPU copies: its many tiny ops each force an MPS sync otherwise."""

    def __init__(self, inner):
        self.inner = inner

    def __call__(self, input_ids, scores):
        return self.inner(input_ids.cpu(), scores.float().cpu()).to(scores.device, scores.dtype)

PROMPT_TEXT = "Extract all Tibetan text. Preserve line breaks."


def main() -> None:
    device = sys.argv[1] if len(sys.argv) > 1 else "mps"
    dtype = {"mps": torch.bfloat16, "cpu": torch.float32}[device]
    t0 = time.perf_counter()
    processor = AutoProcessor.from_pretrained(MODEL)
    model = AutoModelForImageTextToText.from_pretrained(MODEL, dtype=dtype).to(device).eval()
    load_s = time.perf_counter() - t0
    messages = [{"role": "user", "content": [{"type": "image"}, {"type": "text", "text": PROMPT_TEXT}]}]
    prompt = processor.apply_chat_template(messages, add_generation_prompt=True, tokenize=False)

    results = {"device": device, "load_s": round(load_s, 2), "pages": {}}
    testset = os.environ.get("TESTSET", "testset")
    out_path = HERE / f"{os.environ.get('OUTPREFIX', 'out')}_hf_{device}.json"
    images = sorted((HERE / testset).glob("*.png"))
    for i, path in enumerate(images):
        image = Image.open(path).convert("RGB")
        t1 = time.perf_counter()
        inputs = processor(text=[prompt], images=[image], return_tensors="pt").to(device)
        inputs["mm_token_type_ids"] = torch.zeros_like(inputs["input_ids"])  # sequential regime
        prompt_len = inputs["input_ids"].shape[1]
        dry = make_hf_dry_processor(prompt_len=prompt_len, multiplier=0.8, base=1.75, allowed_length=12)
        with torch.inference_mode():
            out = model.generate(**inputs, do_sample=False, max_new_tokens=2048, logits_processor=LogitsProcessorList([OnCpu(dry)]))
        new = out[:, prompt_len:]
        text = processor.batch_decode(new, skip_special_tokens=True)[0]
        if device == "mps":
            torch.mps.synchronize()
        dt = time.perf_counter() - t1
        results["pages"][path.stem] = {"s": round(dt, 2), "prompt_tokens": prompt_len, "new_tokens": int(new.shape[1]), "text": text}
        out_path.write_text(json.dumps(results, ensure_ascii=False, indent=1))
        print(f"[{i + 1}/{len(images)}] {path.stem}: {dt:.2f}s, {prompt_len} in / {new.shape[1]} out", flush=True)
    results["peak_rss_gb"] = round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1e9, 2)
    out_path.write_text(json.dumps(results, ensure_ascii=False, indent=1))
    print("load", results["load_s"], "s; peak RSS", results["peak_rss_gb"], "GB")


if __name__ == "__main__":
    main()
