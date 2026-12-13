# Phase 03 — Windows and Linux
Status: ACTIVE

## Goal
The same app on Windows x86_64, Linux x86_64 (X11 and Wayland) and Intel Macs, built in CI for every target.

## Tasks
- [ ] Windows capture through our own selection overlay over a frozen image of the screens (the Snipping Tool route was dropped: see DECISIONS.md, 2026-12-12)
- [ ] Linux capture via the xdg-desktop-portal Screenshot portal, X11 fallbacks (gnome-screenshot, spectacle, maim)
- [ ] Wayland shortcut via the GlobalShortcuts portal, or first-run instructions to bind `--capture`
- [ ] CI: extend the Phase 2 release workflow with patched `llama-server` per remaining triple (CPU), Tauri bundles (Intel .dmg, NSIS, AppImage, .deb)
- [ ] CI: bench gate on CPU
- [ ] Portable server builds for the remaining triples: `GGML_NATIVE=OFF` with an explicit CPU baseline per triple; real cross-compilation for `x86_64-apple-darwin`
- [ ] Linux: pass the server's API key outside the command line (visible in `/proc`)
- [x] Intel Macs: one universal app (`universal-apple-darwin`, both slices of the app and of `llama-server`), CPU-only engine with an AVX2 baseline (Macs from 2013), signed and notarised with the Phase 2 secrets; `latest.json` serves `darwin-x86_64` too
- [x] Measure capture speed on an Intel Mac (GitHub runner: 9.7 s), then decide how a slow capture shows progress: a pill beside the selection after 1 s (macOS done)
- [ ] The reading pill on Windows (built, CI green; awaiting Jérémy's test) and Linux
- [ ] Try the universal app on Jérémy's 2019 Intel MacBook (needs his USB-C to HDMI adapter: the built-in screen is broken)
- [ ] Decide the minimum macOS: 12 today (no recorded reason); 11 would add the 2013–2014 iMacs and MacBooks if the UI runs in their WebKit
- [x] Every `llama-server` slice targets the app's minimum macOS (0.3.0's declared macOS 26: it would not start on macOS 12–15)
- [x] Settings window skin on Windows: Windows 11 Fluent (navigation on the left, one card per setting), per the canvas https://claude.ai/artifact/1mhV2nZEQV9xjS2U9HoAeJ (artboard C)
- [ ] Settings window skin on Linux: GNOME/Adwaita (view switcher in the header bar, boxed lists), per the same canvas (artboard E)
- [x] Feedback sounds on Windows: `PlaySound`, the Windows Media sounds, WAV-only import with a duration read from the WAV header
- [ ] Feedback sounds on Linux: a player, the freedesktop sound theme, the formats that player reads

## Acceptance Criteria
- Bundles build in CI for all four triples
- Bench gate passes on CPU in CI
- Capture → clipboard works on Windows 11, GNOME Wayland, KDE Wayland and an X11 session

## Decisions Made This Phase
- 2026-12-11 — User decision: Intel Macs stay in this phase (many likely users keep an old iMac or MacBook); tested on Jérémy's 2019 Intel MacBook. Order: Intel Mac first (tester at hand, mostly build work), then Windows, then Linux.
- 2026-12-12 — CPU bench on GitHub's `macos-15-intel` runner (4 vCPU), x86_64 server built natively: 120/120 images, mean core CER 3.66% (gate 4.5%), GATE PASS, 9.69 s per image after a 2.95 s load (M1 Max CPU only: 3.39 s). Every category equal to or better than the spike.
- 2026-12-12 — CPU bench on GitHub's `windows-latest` runner (4 vCPU), MSVC build with an AVX2 baseline: 120/120 images, mean core CER 3.89% (gate 4.5%), GATE PASS, 6.23 s per image after a 1.02 s load. Every category equal to or better than the spike. The Intel Mac run scored 3.66%: the two builds use different compilers (MSVC, Apple clang).
- 2026-12-12 — First Windows install (Jérémy's ThinkPad, Windows 10 22H2) quit right after starting: the tray menu's `Cmd+Q` accelerator is rejected on Windows. Fixed by keeping it on macOS only; the Windows test build now launches the app and fails if it is not still running 20 s later.
- 2026-12-12 — User decision: a slow capture shows a pill beside the selection ("Reading the text…" and a spinner) once reading passes 1 s; native AppKit panel on macOS (see DECISIONS.md).
- 2026-12-12 — 0.3.1 published as the first universal release: `.dmg` notarised and stapled, both slices of the app and of `llama-server` at minos 12.0, `latest.json` serving `darwin-aarch64` and `darwin-x86_64`. Jérémy updated from 0.3.0 and saw the reading pill.
- 2026-12-12 — First tests by Jérémy. Windows 11 (UTM VM, x64 emulated on ARM): capture works through the Snipping Tool, 30–60 s for the first read and about 10 s after, but the tool shows its own toast and saves every capture to `Pictures\Screenshots`. Windows 10 ThinkPad: the Snipping Tool is broken there (Win+Shift+S itself only shows a busy cursor; the app logged a cancel after 8.6 s). User decision: our own selection overlay; models move to the local data folder. Also fixed from that feedback: a white tray icon on a dark taskbar, shortcuts shown as Ctrl+Alt+Shift+T with Windows wording, the output format as radio buttons.
- 2026-12-12 — The overlay works on both test machines (Windows 11 VM: everything; ThinkPad: selection fine), but the ThinkPad's engine died with `0xc000001d`: its CPU predates the Haswell baseline. User decision: one CPU backend per processor generation, as upstream does (see DECISIONS.md). The first build of it (a static C++ runtime in each DLL) crashed on every model load; fixed with the shared runtime shipped app-local. CI now runs the server natively and under Intel SDE (Sandy Bridge, Nehalem). Windows CPU bench after the change: 5.87 s/image (was 6.23), core CER 3.87%, gate pass. ThinkPad (i7-2760QM, Sandy Bridge, AVX without AVX2/FMA/F16C): works, but 113 s for the first capture of one short line and 95 s for the next; suspect the f16 mmproj without F16C, llama-server.log requested.
- 2026-12-13 — The log confirmed it: vision encoding took ~95–103 s (prompt eval 3 tok/s), text generation 29 tok/s; the Quadro 1000M (Fermi) is usable by neither CUDA nor Vulkan. Two Q8 mmproj variants, converted locally: on the Mac (Metal) both keep core CER 3.92% (2 of 120 outputs change) but are slower than f16 (0.85 and 0.97 s/image vs 0.71). On the ThinkPad: q8_0 (ffn_down left F16) 34 s cold / 39 s warm; q8_0 with ffn_down widened to F32 22 s cold / 16 s warm, about 6x faster than f16. Open: whether that variant slows modern x86 CPUs, which decides between one Windows/Linux mmproj and a choice by F16C.
- 2026-12-13 — CPU bench with the trial file: GitHub Windows runner 8.83 s/image vs 7.75 for f16 (CER 3.65% vs 3.87%); Intel Mac runner f16 only, 34 s/image (the trial step failed on a checksum call, fixed). User decision: choose the vision encoder by processor (see DECISIONS.md). The manifest on Hugging Face now lists the Q8_0/F32 file as the alternative for CPUs without F16C (version unchanged, older apps ignore it). Intel Mac trial kit sent to Jérémy: shipped CPU engine vs an x86_64 Metal build on 10 images, plus a hands-on app test.
- 2026-12-13 — Intel Mac trial (MacBookPro14,3, i7-7700HQ, Radeon Pro 555 2 GB + HD 630, macOS 13.7): the shipped CPU engine reads the 10 images at 6.5 s/image (3.8 s for one short line; the vision encoding is most of it), so the GitHub Intel runner's 34 s/image was the runner. The x86_64 Metal build loads the text model on the GPU but aborts loading the vision encoder (`GGML_ASSERT(buf_src)` in `ggml_metal_buffer_set_tensor`). Intel Macs stay on the CPU. Hands-on test of 0.3.2 on that Mac: works (engine 1.3–2.9 s to start, 6.3–9.2 s per capture), but the pill cast a square shadow on macOS 13. Fixed with a rounded mask image on the blur view; the first test build aborted on the pill because objc2-app-kit 0.3.2 swaps NSImageResizingMode's Stretch and Tile, so the mode stays at its default. Jérémy confirmed the round shadow and a working capture on the Intel Mac.
- 2026-12-13 — Windows polish while the pill awaited a test: the tray icon follows a live taskbar theme change (a thread waits on the Personalize registry key), the first-run window drops the macOS-only Screen Recording step, and every window gets the Windows 11 skin (`os-windows` class, Fluent controls; Settings per artboard C). Checked in a browser with a mocked Tauri bridge and a Windows user agent; the macOS look is unchanged.
- 2026-12-13 — User decisions for Linux: tests on an Ubuntu x86_64 VM in UTM on the Mac (emulated, slow OCR, enough for capture, shortcut and windows); under Wayland a slow capture shows a "Reading…" notification instead of the pill (see DECISIONS.md).
