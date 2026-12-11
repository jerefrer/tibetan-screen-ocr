# Phase 03 — Windows and Linux
Status: PENDING

## Goal
The same app on Windows x86_64 and Linux x86_64 (X11 and Wayland), built in CI for every target.

## Tasks
- [ ] Windows capture via `ms-screenclip:` and clipboard sequence-number wait with a timeout
- [ ] Linux capture via the xdg-desktop-portal Screenshot portal, X11 fallbacks (gnome-screenshot, spectacle, maim)
- [ ] Wayland shortcut via the GlobalShortcuts portal, or first-run instructions to bind `--capture`
- [ ] CI: patched `llama-server` per triple (Metal on aarch64-apple-darwin, CPU elsewhere), Tauri bundles (.dmg ×2, NSIS, AppImage, .deb)
- [ ] CI: bench gate on CPU
- [ ] Portable server builds: `GGML_NATIVE=OFF` with an explicit CPU baseline per triple; real cross-compilation for `x86_64-apple-darwin`
- [ ] Linux: pass the server's API key outside the command line (visible in `/proc`)
- [ ] macOS signing and notarisation in CI (secrets added by Jérémy)

## Acceptance Criteria
- Bundles build in CI for all four triples
- Bench gate passes on CPU in CI
- Capture → clipboard works on Windows 11, GNOME Wayland, KDE Wayland and an X11 session

## Decisions Made This Phase
