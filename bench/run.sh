#!/usr/bin/env bash
# Run the real pipeline (Rust preprocessing + patched llama-server) on the spike's digital test set
# and apply the quality gate. Exit code: the gate's (0 pass, 1 fail).
#
# Env: BENCH_MODEL, BENCH_MMPROJ (default: the spike's Q4_K_M + f16 files), TSO_GPU_LAYERS=0 for CPU,
# TSO_LLAMA_SERVER (default: the binary built by scripts/build-llama-server.sh).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
mkdir -p build/bench
cargo build --release -q -p tibetan-screen-ocr
triple="$(rustc -vV | sed -n 's/^host: //p')"
exe=""
case "$triple" in *windows*) exe=".exe" ;; esac
export TSO_LLAMA_SERVER="${TSO_LLAMA_SERVER:-$root/src-tauri/binaries/llama-server-$triple$exe}"

status=0
target/release/tibetan-screen-ocr ocr --format json \
  --model "${BENCH_MODEL:-spike/gguf/yigdzin-Q4_K_M.gguf}" \
  --mmproj "${BENCH_MMPROJ:-spike/gguf/yigdzin-mmproj-f16.gguf}" \
  spike/testset2/*.png spike/testset2b/*.png > build/bench/results.json 2> build/bench/stderr.log || status=$?
# Exit 1 means some files failed: score them (they count as full errors) rather than stop here.
if [ "$status" -gt 1 ] || [ ! -s build/bench/results.json ]; then
  cat build/bench/stderr.log >&2
  echo "the OCR command failed (exit $status); see build/bench/stderr.log" >&2
  exit "$status"
fi
# Windows runners have `python`, not always `python3`.
python="$(command -v python3 || command -v python)"
"$python" bench/score.py build/bench/results.json
