# Phase 04 — Beta release
Status: PENDING

## Goal
First testers install the app from a public release and get the model from a public repository.

## Tasks
- [x] Hugging Face repo `frerejeremy/tibetan-ocr-GGUF` (after Jérémy's talk with BDRC's CTO): GGUF files, manifest, LICENSE, NOTICE, statement of changes, model card with `base_model: BDRC/tibetan-ocr`
- [ ] About window credits (Yigdzin OCR model by BDRC, Apache-2.0; llama.cpp, MIT)
- [ ] Tester instructions (Gatekeeper not needed on macOS; SmartScreen on Windows; Wayland shortcut)
- [ ] First tagged release

## Acceptance Criteria
- A fresh machine installs the app, downloads and verifies the model, and OCRs a capture without a terminal
- The release passes the bench gate

## Decisions Made This Phase
- 2026-12-18 — User decision, with the agreement of BDRC's CTO: the model repository is public, with model card, LICENSE and NOTICE (see DECISIONS.md). Done ahead of the phase so that Elie Roux can test; the rest of the phase still waits for approval.
