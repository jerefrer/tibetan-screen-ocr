# Phase 02 — Tray app on macOS
Status: PENDING

## Goal
A signed macOS tray app: shortcut → native region selector → text on the clipboard with a notification,
engine stopped after idle, settings and first-run model download.

## Tasks
- [ ] Turn `src-tauri` into a Tauri 2 app (tray, single-instance, global shortcut, clipboard, notification plugins)
- [ ] `llama-server` as an `externalBin` sidecar
- [ ] macOS capture via `screencapture -i -x`, capture file deleted after OCR
- [ ] Engine supervisor: idle stop (1/5/10/30 min/never), restart once after a crash, serialized requests, rotating log
- [ ] Server lifetime tied to the app: parent-death watch so a hard kill or Force Quit does not orphan `llama-server` (SIGTERM/SIGINT/SIGHUP already handled in Phase 1)
- [ ] Captures still above the encoder's pixel limit after cropping (dense whole pages): split into strips, one request each
- [ ] Clipboard only written on success; notifications for success, no text, and errors
- [ ] `--capture` forwarded to the running instance
- [ ] Settings and first-run windows (minimal TS UI, strings in locale files)
- [ ] Model manager: manifest with SHA-256, resumable download, atomic switch
- [ ] One config file for app id, name, model manifest URL, update URL, signing (G8)

## Acceptance Criteria
- Resident app with the engine stopped stays under 60 MB
- A capture of on-screen Tibetan lands on the clipboard in about 1 s once the engine is loaded
- A cancelled selection, a capture without Tibetan, or an engine failure leaves the clipboard untouched
- The engine process is gone after the idle timeout

## Decisions Made This Phase
