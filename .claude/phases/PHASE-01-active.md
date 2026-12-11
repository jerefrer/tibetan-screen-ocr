# Phase 01 — Engine core on macOS
Status: ACTIVE

## Goal
A command-line `tibetan-screen-ocr ocr <image>...` that preprocesses images in Rust, runs the patched
`llama-server` on demand and prints Tibetan text, with a bench proving it matches the spike.

## Tasks
- [x] Commit the spike, the design and the decisions log as the project's baseline
- [x] Reproducible build of the patched `llama-server` (pinned commit + patch) for the host triple
- [x] Preprocessing ported to Rust, checked against the spike's `prep_info.json`
- [x] Output handling: cleanup, join lines, Wylie
- [x] Engine supervisor and OCR client (127.0.0.1, per-launch API key, sequential positions, DRY settings)
- [x] `ocr` CLI with text and JSON output
- [x] Bench script and baseline; gate passes on Metal

## Acceptance Criteria
- `scripts/build-llama-server.sh` produces a self-contained `src-tauri/binaries/llama-server-aarch64-apple-darwin`
- `cargo test` passes; the ignored live tests pass with the built server and the spike's GGUF files
- `bench/run.sh` reports mean core CER ≤ 4.5% and no category more than 1 point worse than the spike's Q4 run

Plan: `docs/superpowers/plans/2026-12-11-engine-core-cli.md`

## Decisions Made This Phase
