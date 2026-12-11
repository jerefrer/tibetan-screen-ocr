# Phase 03 — Windows and Linux
Status: PENDING

## Goal
The same app on Windows x86_64, Linux x86_64 (X11 and Wayland) and Intel Macs, built in CI for every target.

## Tasks
- [ ] Windows capture via `ms-screenclip:` and clipboard sequence-number wait with a timeout
- [ ] Linux capture via the xdg-desktop-portal Screenshot portal, X11 fallbacks (gnome-screenshot, spectacle, maim)
- [ ] Wayland shortcut via the GlobalShortcuts portal, or first-run instructions to bind `--capture`
- [ ] CI: extend the Phase 2 release workflow with patched `llama-server` per remaining triple (CPU), Tauri bundles (Intel .dmg, NSIS, AppImage, .deb)
- [ ] CI: bench gate on CPU
- [ ] Portable server builds for the remaining triples: `GGML_NATIVE=OFF` with an explicit CPU baseline per triple; real cross-compilation for `x86_64-apple-darwin`
- [ ] Linux: pass the server's API key outside the command line (visible in `/proc`)
- [ ] Intel Mac bundle signed and notarised with the Phase 2 secrets

## Acceptance Criteria
- Bundles build in CI for all four triples
- Bench gate passes on CPU in CI
- Capture → clipboard works on Windows 11, GNOME Wayland, KDE Wayland and an X11 session

## Decisions Made This Phase
