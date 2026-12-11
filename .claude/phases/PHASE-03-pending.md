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
- [ ] Settings window skins over the shared markup: Windows 11 Fluent (navigation on the left, one card per setting) and GNOME/Adwaita on Linux (view switcher in the header bar, boxed lists), per the canvas https://claude.ai/artifact/1mhV2nZEQV9xjS2U9HoAeJ (artboards C and E)
- [ ] Feedback sounds off macOS: a player instead of `afplay`, the OS sound list (Windows Media sounds, freedesktop sound theme) instead of `/System/Library/Sounds`, and a duration check for custom sounds instead of `afinfo`

## Acceptance Criteria
- Bundles build in CI for all four triples
- Bench gate passes on CPU in CI
- Capture → clipboard works on Windows 11, GNOME Wayland, KDE Wayland and an X11 session

## Decisions Made This Phase
