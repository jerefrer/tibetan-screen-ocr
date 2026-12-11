# Spike: local Tibetan OCR for screen captures (2026-12-11)

Throwaway benchmark that chose the engine for the screenshot-to-clipboard tool. Results:
`results/tibetan-screen-ocr-benchmark.html` (published at https://claude.ai/artifact/QaenLTouKzZsJK7zDSphvC).

## What is here

| Path | Content |
|---|---|
| `make_testset.py` | First set: 10 rendered crops + 8 crops of real scans (`testset/`) |
| `make_testset2.py` | Digital set: 26 fonts x (prose 1 line, prose 3 lines, mantras) + screen variants (`testset2/`, truth in `testset2/truth.json`) |
| `make_testset2b.py` | Control set: random syllables at 1x/2x, plus inverted dark-mode copies (`testset2b/`) |
| `testset2_excluded/` | Renders excluded for broken font shaping (Arial Unicode, 4 mantra renders) |
| `prep.py` | Candidate capture preprocessing (invert dark, upscale to ~40 px lines / 180 px height); built `testset3/` |
| `run_hf.py` | Yigdzin through transformers (reference: sequential regime + DRY) |
| `run_llama.py` | Yigdzin through patched `llama-server` (same prompt and DRY settings) |
| `run_tess.py` | Tesseract `bod` (standard, best) and BDRC `bod_uchen` |
| `run_bdrc.py` | Headless runner for the BDRC OCR desktop app (needs its clone, see below) |
| `score2.py` | CER scoring: `score2.py out2` (raw captures) or `score2.py out3` (preprocessed) |
| `build_report_data.py`, `report_template.html` | Build the report page from the scores |
| `results/` | Every engine's outputs (`out*_*.json`), scores, the report |
| `gguf/` | Converted model: text Q4_K_M and Q8_0, vision encoder f16 (not in git) |

## Rebuilding the environment

The scripts expect these beside them (none are kept, all are reproducible):

- `model/`: `hf download BDRC/tibetan-ocr --local-dir model`
- `llama.cpp/`: clone at the commit in `../third_party/llama.cpp/llama.cpp-base-commit.txt`, `git apply` the patch
  beside it (sequential image positions + converter fallback), then
  `cmake -B build -DCMAKE_BUILD_TYPE=Release && cmake --build build -j --target llama-server llama-quantize`.
  The app's own server build is `scripts/build-llama-server.sh` at the repository root.
- `.venv/`: Python 3.12 with `transformers>=5.15 torch torchvision accelerate pillow huggingface_hub sentencepiece protobuf numpy uharfbuzz fonttools brotli` and `llama.cpp/gguf-py`
- `tessdata_best/bod.traineddata` (tessdata_best) and `tessdata_bdrc/bod_uchen.traineddata` (`BDRC/Bod_uchen_tesseract`)
- `bdrc_app/`: clone of `buda-base/tibetan-ocr-app` with `git lfs pull`, its v0.1 models zip extracted to `OCRModels/`, and its own venv

Conversion: `python llama.cpp/convert_hf_to_gguf.py model --outtype f16 --outfile gguf/yigdzin-f16.gguf`, the same
with `--mmproj` for the vision encoder, then `llama-quantize` to Q8_0 / Q4_K_M.

## Gotchas met during the spike

- Pillow needs `DYLD_LIBRARY_PATH=/opt/homebrew/lib` in the venv to find raqm; without it Tibetan stacks are not shaped.
- Under the macOS sandbox, Metal (MPS and llama.cpp) and Hugging Face TLS fail: run those outside it.
- The transformers DRY processor syncs MPS on every tiny op; `run_hf.py` runs it on CPU copies.
- `llama-server` rejects `dry_penalty_last_n: -1` and an empty `dry_sequence_breakers`; use the context size and `["\u0001"]`.
- The server's media marker is random: read it from `/props`.
- Run `llama-server` with `MTMD_SEQUENTIAL_IMAGE_POS=1` (the patch's switch).
