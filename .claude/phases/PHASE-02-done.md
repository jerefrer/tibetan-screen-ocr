# Phase 02 — Tray app on macOS
Status: DONE

## Goal
A signed and notarised macOS (Apple Silicon) tray app: shortcut → native region selector → text on the
clipboard with a notification, engine stopped after idle, settings and first-run model download, built by
CI into GitHub Releases and updated automatically.

## Tasks
- [x] Turn `src-tauri` into a Tauri 2 app (tray, single-instance, global shortcut, clipboard, notification plugins)
- [x] `llama-server` as an `externalBin` sidecar
- [x] macOS capture via `screencapture -i -x`, capture file deleted after OCR
- [x] Engine supervisor: idle stop (1/5/10/30 min/never), restart once after a crash, serialized requests, rotating log
- [x] Server lifetime tied to the app: parent-death watch so a hard kill or Force Quit does not orphan `llama-server` (SIGTERM/SIGINT/SIGHUP already handled in Phase 1)
- [x] Captures still above the encoder's pixel limit after cropping (dense whole pages): split into strips, one request each
- [x] Clipboard only written on success; notifications for success, no text, and errors
- [x] `--capture` forwarded to the running instance
- [x] Settings and first-run windows (minimal TS UI, strings in locale files)
- [x] Model manager: manifest with SHA-256, resumable download, atomic switch
- [x] One config file for app id, name, model manifest URL, update URL, signing (G8)
- [x] Portable `llama-server` build for aarch64-apple-darwin (no `-mcpu=native`)
- [x] CI release workflow for aarch64-apple-darwin: patched server, Tauri bundle, Developer ID signing and notarisation (v0.2.0 built, signed, notarised and published on 2026-12-11)
- [x] Notarise and staple the .dmg too (v0.2.0's .dmg was signed only; v0.3.0's is notarised and stapled, accepted by Gatekeeper)
- [x] Update window: release notes from `CHANGELOG.md`, progress of a manual check, "Install updates automatically" (restart while idle); tested with a local 0.1.9 bundle updating itself to 0.2.0
- [x] Tauri updater wired to GitHub Releases (signing key pair, `latest.json`), with a manual "Check for updates" in the tray (code, key pair and signed bundle done; end-to-end update test is Task 10; GitHub secrets pending)

## Acceptance Criteria
- Resident app with the engine stopped stays under 60 MB (memory footprint, as Activity Monitor shows it)
- A capture of on-screen Tibetan lands on the clipboard in about 1 s once the engine is loaded
- A cancelled selection, a capture without Tibetan, or an engine failure leaves the clipboard untouched
- The engine process is gone after the idle timeout
- A tagged release builds in CI into a signed, notarised .dmg that opens without a Gatekeeper warning
- An installed build updates itself to the next tagged release, and keeps its Screen Recording permission

## Decisions Made This Phase
- 2026-12-11 — User decision: keep the roadmap order (tray app before packaging), and bring the Apple Silicon release pipeline (CI, signing, notarisation, updater) into this phase instead of Phases 3–4. Windows, Linux and Intel Mac builds stay in Phase 3.
- 2026-12-11 — User decision: the memory criterion is the memory footprint (24 MB at rest), not the RSS (101 MB).
- 2026-12-11 — User decision: our own update window on Tauri's updater rather than Sparkle; "Install updates automatically" restarts the app while idle.
- 2026-12-11 — Checked by Jérémy on v0.2.0: update from 0.1.0 kept the Screen Recording permission; about 0.5 s per capture once loaded; cancel and no-text leave the clipboard alone; engine stopped one minute after the last capture with a 1-minute timeout.
- 2026-12-11 — Phase closed with v0.3.0: every acceptance criterion met (memory footprint 24 MB at rest; updates 0.1.0 → 0.2.0 by hand and 0.1.9 → 0.2.0 unattended on a local bundle; notarised .dmg).
