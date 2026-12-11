# Decisions

## 2026-12-11 — Scope: digital text, local, cross-platform
**Chosen:** User decision: a small tool that turns a selected screen region into Tibetan text in the clipboard, with OCR run locally. Mainly for digital text (PDFs, web pages). Meant to be shared with others eventually, on macOS, Windows and Linux. The model must not stay in memory when unused.
**Alternatives:** Using the web app (ocr.bdrc.io) for everything.
**Why:** Books and scans go to the web app, which centralises results so work is not done twice; quick snippets of on-screen text need something instant and offline.
**Trade-offs:** A second product to maintain next to the web app; the model download (~1.1 GB) lands on each user's machine.
**Revisit if:** The web app gains a fast snippet flow that is good enough, or users need offline books.

---

## 2026-12-11 — Engine: Yigdzin through llama.cpp, Q4, with a sequential-position patch
**Chosen:** User decision, after a measured spike (`spike/`): run `BDRC/tibetan-ocr` (Yigdzin 1) converted to GGUF (text model Q4_K_M, vision encoder f16) in llama.cpp, patched to use sequential image-token positions.
**Alternatives:** (A) Python + PyTorch with transformers, the reference path; (C) ONNX Runtime; Tesseract `bod` / BDRC `bod_uchen`; the BDRC OCR desktop app's CTC models.
**Why:** On 120 synthetic captures in 26 fonts, llama.cpp Q4 scores 3.9% CER, the same as the transformers reference (4.0%), at 0.64 s per capture on a Mac GPU (~3.4 s CPU only) against 9.9 s. Tesseract scores ~38% (87% on dbu med), the old BDRC app 53–85%. llama.cpp ships small native binaries with Metal/Vulkan/CPU backends and reloads in under a second, which makes unloading after idle cheap. ONNX would mean rewriting the generation loop and the DRY guard.
**Trade-offs:** We carry a llama.cpp patch (about 15 lines in `tools/mtmd/mtmd.cpp`) until it is upstreamed; without it CER rises to 6.3% (≈11% on dbu med and mantras). Windows/Linux GPU (Vulkan) and CPU speed on ordinary laptops are not measured yet. The public checkpoint (elie_v8) differs from the one the web app serves (elie_v6).
**Revisit if:** Upstream llama.cpp gains a per-model position-regime switch, a smaller vision encoder is needed, or Windows/Linux measurements disappoint.

---

## 2026-12-11 — Beta published by Jérémy, built for a BDRC hand-over
**Chosen:** User decision: a beta published from Jérémy's own GitHub and Hugging Face accounts (public), for a few testers, with everything BDRC would change (app id, name, model URL, update URL, signing) in one config file. Jérémy talks to BDRC's CTO before the first public upload; BDRC may prefer to host the GGUF files itself.
**Alternatives:** BDRC publishing officially from day one (BDRC repos, BDRC certificates).
**Why:** Does not block on BDRC's agreement or accounts, lets the tool be validated on real use first; the model's Apache-2.0 licence allows redistributing a converted, quantised copy with its licence, NOTICE and a statement of changes, and GitHub/Hugging Face repositories transfer to an organisation with redirects.
**Trade-offs:** Unofficial status; Windows builds unsigned during the beta; must avoid BDRC/Yigdzin naming that implies endorsement.
**Revisit if:** BDRC wants to own it, or testers are blocked by the unofficial status.

---

## 2026-12-11 — macOS builds signed and notarised from the beta
**Chosen:** User decision: sign with Jérémy's Apple Developer ID and notarise in CI.
**Alternatives:** Unsigned macOS beta.
**Why:** macOS ties the Screen Recording permission to the code signature; unsigned updates would make testers re-grant it after every update, and macOS 15 no longer lets unsigned apps open from the context menu.
**Trade-offs:** CI needs the certificate and an App Store Connect API key as repository secrets.
**Revisit if:** BDRC takes over signing.

---

## 2026-12-11 — Captures are preprocessed before OCR
**Chosen:** Invert captures whose mean brightness is dark; upscale (Lanczos, at most x4) so the median text line is about 40 px and the image at least 180 px tall.
**Alternatives:** Feeding raw captures; a fixed x2 upscale.
**Why:** Raw captures average 25% CER: small images return "empty page" or loop, dark mode reads as empty, single lines are duplicated. Preprocessed, 3.9%. Line-height-based scaling leaves Retina captures untouched.
**Trade-offs:** The line-height estimate is a simple ink profile; dbu med flourishes merge lines (harmless, scale stays 1). Two single lines in 26 are still duplicated.
**Revisit if:** A capture class fails that this rule does not cover.
