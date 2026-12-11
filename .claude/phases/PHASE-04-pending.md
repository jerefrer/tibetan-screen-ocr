# Phase 04 — Beta release
Status: PENDING

## Goal
First testers install the app from a public release and get the model from a public repository.

## Tasks
- [ ] Hugging Face repo `frerejeremy/tibetan-ocr-GGUF` (after Jérémy's talk with BDRC's CTO): GGUF files, manifest, LICENSE, NOTICE, statement of changes, model card with `base_model: BDRC/tibetan-ocr`
- [ ] Tauri updater wired to GitHub releases
- [ ] About window credits (Yigdzin OCR model by BDRC, Apache-2.0; llama.cpp, MIT)
- [ ] Tester instructions (Gatekeeper not needed on macOS; SmartScreen on Windows; Wayland shortcut)
- [ ] First tagged release

## Acceptance Criteria
- A fresh machine installs the app, downloads and verifies the model, and OCRs a capture without a terminal
- The release passes the bench gate

## Decisions Made This Phase
