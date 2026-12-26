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

## 2026-12-11 — Code layout: one core library, `src-tauri` a plain binary for now
**Chosen:** A Cargo workspace with `crates/ocr-core` (preprocessing, engine, output, CLI) and `src-tauri/` (package `tibetan-screen-ocr`), a plain binary calling `ocr_core::cli::run` until Phase 2 turns it into the Tauri app.
**Alternatives:** Scaffold Tauri now; one single crate.
**Why:** Phase 1 needs no window or tray; keeping the logic in a library lets the CLI, the tests and the future app share it, and `src-tauri/binaries/` is already where Tauri looks for the sidecar.
**Trade-offs:** Phase 2 adds Tauri to a crate that already has a `main`.
**Revisit if:** The core needs to be published as a library on its own.

---

## 2026-12-11 — Wylie through the `ewts` Rust crate
**Chosen:** `ewts` 1.1 (MIT OR Apache-2.0), called from the Rust core.
**Alternatives:** `jsewts` in the web UI layer (the spec's other option); a hand-written port.
**Why:** It converts both ways, follows the THL EWTS rules with a test per rule, and keeps the CLI free of a JavaScript runtime.
**Trade-offs:** Its output style (e.g. a tsheg at the end of a line becomes a trailing space) is the crate's, not ours.
**Revisit if:** Users report Wylie conventions that differ from what BDRC tools produce.

---

## 2026-12-11 — Engine context size kept at 8192
**Chosen:** `-c 8192`, also the DRY penalty window.
**Alternatives:** 4096 (the spec guessed it is enough).
**Why:** 8192 is what the spike measured; a 2560×1600 capture works with it (live test). Changing it would need a bench run for a small memory gain.
**Trade-offs:** A slightly larger KV cache while the engine is loaded.
**Revisit if:** Memory while loaded matters on small machines.

---

## 2026-12-11 — CLI: "no text found" is not a failure; `TSO_LLAMA_SERVER` is exclusive
**Chosen:** An image without Tibetan text prints no block and a note on stderr, with exit code 0; only unreadable images and engine errors exit 1. When `TSO_LLAMA_SERVER` is set, it is the only server location tried.
**Alternatives:** Exit 1 for blank images; fall back to the bundled server when the variable points nowhere.
**Why:** For scripts, a blank region is a result, not an error. An explicit server path that silently falls back would hide a mistake.
**Trade-offs:** A script must read stderr to know an image was blank.
**Revisit if:** Script users ask for a distinct exit code for "no text".

---

## 2026-12-11 — Bench gate passes on Metal and on CPU (Phase 1)
**Chosen:** Keep the gate as specified (mean core CER ≤ 4.5%, no category more than 1 point worse than the spike's Q4 run), with the spike's run as `bench/baseline.json`.
**Alternatives:** A tighter gate now that the Rust pipeline matches the spike.
**Why:** Measured on M1 Max with the Rust preprocessing and the built server: Metal 3.92% mean (spike 3.93%), 0.67 s per image; CPU only (`TSO_GPU_LAYERS=0`) 3.67%, 3.39 s per image. Every category is equal to or better than the spike on both. CPU and Metal differ slightly in text (umed 5.5% vs 6.4%), so the CPU gate in CI is meaningful but not bit-identical to Metal.
**Trade-offs:** A 1-point margin per category lets small regressions through.
**Revisit if:** A regression slips through the margin, or Vulkan builds are added.

---

## 2026-12-11 — Preprocessing crops and caps captures beyond the vision encoder's limit
**Chosen:** When the upscaled capture would exceed the vision encoder's `image_max_pixels` (1,003,520), crop it to its ink (16 px margin), re-measure, and cap the upscale so the result stays under the limit. Translucent pixels are composited onto a background that contrasts with the ink.
**Alternatives:** Keep `prep.py` exactly (llama.cpp then shrinks large images, undoing the upscale); split tall content into strips (one request each).
**Why:** Found in the Phase 1 review: a 2560×1600 capture holding a small block of text was upscaled to 45 MP, then shrunk by llama.cpp to ~6 px lines. Below the limit nothing changes, so the bench and the 120-image parity test with `prep.py` still hold.
**Trade-offs:** A whole dense page that is still above the limit after cropping is sent at scale 1 and shrunk by llama.cpp. UI chrome inside a capture enlarges the crop.
**Revisit if:** Phase 2 adds strip splitting for whole-page captures.

---

## 2026-12-11 — Apple Silicon release pipeline moves into Phase 2
**Chosen:** User decision: keep the roadmap order (the tray app is built before the packaging), and finish Phase 2 with the Apple Silicon release pipeline: CI build, Developer ID signing and notarisation, and the Tauri updater on GitHub Releases. Windows, Linux and Intel Mac builds stay in Phase 3; the model repository and testers stay in Phase 4.
**Alternatives:** A walking skeleton first (a near-empty tray app shipped through the full pipeline before any feature); building all four targets at once.
**Why:** Jérémy asked for signed, auto-updating builds; the updater needs the tray app to exist, and one target keeps the first pipeline small enough to debug.
**Trade-offs:** Signing and notarisation problems (sidecar signing, entitlements, permissions across updates) surface at the end of Phase 2 rather than at its start.
**Revisit if:** The pipeline work turns out to need changes in the app's structure.

## 2026-12-11 — Portable server build and a parent-death watch as a second patch
**Chosen:** Build the sidecar with `GGML_NATIVE=OFF` and, on Apple Silicon, `GGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16`; fail the build if `otool -L` shows a library outside `/usr/lib` and `/System/Library`. Add `third_party/llama.cpp/llama.cpp-parent-watch.patch`, which makes `tools/server/main.cpp` start a thread that polls `getppid()` once a second against `TSO_PARENT_PID` and calls `_exit(0)` on a mismatch; `server_command` sets that variable to the app's PID.
**Alternatives:** `-mcpu=native` (default, ties the binary to the build machine's CPU); `PR_SET_PDEATHSIG` (Linux only, macOS has none); a pipe on the server's stdin that the server reads for EOF; killing the server only from the app's own exit hooks (does nothing after SIGKILL or a crash).
**Why:** The binary ships to other Macs, so it must not use instructions that only the build machine has; the flags above are the baseline of every Apple Silicon chip. A crashed or force-quit app must not leave a server holding several GB of model memory. Polling needs no change to the server's own I/O. The patch is separate from the first one so each stays reviewable and a llama.cpp bump can rebase them independently. It touches `main.cpp` (the real `main`; `server.cpp` only holds `llama_server`).
**Trade-offs:** Up to 1 s before an orphaned server exits. Windows gets no watch yet (a job object comes in Phase 3). A second patch to carry on every llama.cpp bump.
**Revisit if:** Upstream adds a parent watch, or the Phase 3 targets need a different mechanism.

---

## 2026-12-11 — Oversized pages are read in line-aligned strips
**Chosen:** Pages that still exceed the encoder's pixel limit at the wanted scale after cropping to their ink are cut into strips between text lines (`split_bands`, `prepare_bands`), one request per strip, texts joined with a newline. A single line wider than the limit is scaled down to fit.
**Alternatives:** Let llama.cpp shrink the whole page (undoes the upscale, text becomes unreadable); fixed-height tiles (cuts through lines).
**Why:** The model reads best at about 40 px lines; cutting only in blank gaps keeps every line whole.
**Trade-offs:** One request per strip (slower for dense pages); no context across strips; a page with no gap wide enough falls back to the capped scale.
**Revisit if:** Dense pages show errors at strip boundaries, or the encoder limit changes.

---

## 2026-12-11 — Model download: ureq with rustls, hand-written resume, sweep of old versions
**Chosen:** `models.rs` downloads with `ureq` (feature `rustls`, proxy from the environment, 30 s connect timeout, no global timeout), resumes `.part` files with a `Range` request while hashing incrementally, and restarts from zero when the server answers 200. A version is moved from `.staging-<version>` to `<version>` only after every file verified; `activate` writes `active.json` through a temp file and rename, then deletes every other folder holding a `manifest.json`.
**Alternatives:** `reqwest` (second HTTP stack next to the engine's `ureq`); downloading to the final folder and verifying afterwards (a failed update could break the working model).
**Why:** `ureq` is already a dependency; HTTPS needs a TLS backend, which the loopback-only engine agent did not. The staging folder and the rename keep the previous model usable until the new one is complete and verified.
**Trade-offs:** `Cargo.lock` pins `ureq` 3.5.0 (3.6.0 requires a rustls release missing from the local registry index); the hash of a `.part` is recomputed on resume; the sweep also deletes managed versions that are not the active one.
**Revisit if:** The registry index serves `rustls` 0.23.48 (then `cargo update -p ureq` can go back to 3.6), or models grow large enough that re-hashing on resume is slow.

---

## 2026-12-11 — Tray app skeleton: config in tauri.conf.json, icons from Jomolhari, engine in managed state
**Chosen:** App id, name, update URL, signing identity and (under `plugins.distribution`) the model manifest URL live in `src-tauri/tauri.conf.json` (G8); `tauri-build` accepts the unknown `distribution` plugin key, so no separate `distribution.json` was needed. `plugins.updater.pubkey` is empty until Task 8 and the updater plugin is not registered yet. The app icon and the three tray templates (outline = stopped, glyph with a dot = busy, filled = ready) are rendered by `scripts/make-icons.py` from the Tibetan letter ཨ in Jomolhari (OFL, installed at `~/Library/Fonts/Jomolhari-Regular.ttf`); the Android, iOS and Windows icon files `tauri icon` also writes are deleted. A `Supervisor` backed by the real engine is created in `app.rs` and kept in Tauri's managed state; its state callback switches the tray icon. `cli::log_path` became public so the tray app and the CLI share one log.
**Alternatives:** A separate `distribution.json`; keeping all generated icon sizes (dead weight for a macOS-only bundle).
**Why:** One file to edit for a hand-over; the supervisor is needed by the capture (Task 6) and settings (Task 7) work, and quitting must stop it so no `llama-server` outlives the app.
**Trade-offs:** `npx tauri build` exits non-zero after bundling while `createUpdaterArtifacts` is true and no `TAURI_SIGNING_PRIVATE_KEY` is set (the signed `.app` is produced first); pass `--config '{"bundle":{"createUpdaterArtifacts":false}}'` until Task 8. `ps` RSS of the idle app is about 100 MB (release), mostly shared system-framework pages; `footprint` reports 24 MB.
**Revisit if:** Windows or Linux builds start (icons and tray templates need other formats), or the 60 MB target is judged on RSS rather than physical footprint.

---

## 2026-12-11 — Capture flow: one capture at a time, model checked before Screen Recording, settings mirrored in the tray
**Chosen:** `flow::run_capture` is pure (fakes for capture, OCR and clipboard); `app.rs` wires it on a worker thread. A capture requested while one runs is ignored silently (the shortcut is not queued). Order of checks: active model present, then Screen Recording (request plus a notification, then stop), then capture. The tray format items mirror `Settings` (unicode and Wylie mutually exclusive; "Keep line breaks" is `!join_lines`), every click is saved, and the check items are re-synced after each click because macOS flips a check item on its own. The engine is stopped on `RunEvent::Exit`, not only from the Quit item. `screencapture` writes to a `tempfile` path that is always deleted. Notifications come from the Rust side, so the plugins need no JS capability.
**Alternatives:** Queueing captures; checking Screen Recording first; rebuilding the tray menu on each change.
**Why:** A queued capture would open a second selector after the first finished, which surprises the user. A missing model makes the permission prompt pointless. Keeping item handles avoids rebuilding the menu while it closes.
**Trade-offs:** With no model the app only notifies until the first-run window (Task 7) exists; a shortcut that cannot be registered is reported once at launch.
**Revisit if:** Users double-press the shortcut expecting two captures, or the settings window (Task 7) changes the shortcut at runtime (then re-registration is needed).

---

## 2026-12-11 — Windows: auto-saved settings, download job slot, windows opened on the main thread
**Chosen:** The settings window saves on every change (no Save button); `save_settings` validates `idle_minutes` against `IDLE_CHOICES`, registers a changed shortcut before anything else and unregisters the old one only after autostart succeeded, so a failure leaves the old shortcut live. One download job at a time: `Downloads` keeps the cancel flag of the running job and frees it before the terminal event (paused, done, error) goes out, so the window can restart at once; pause is the cancel flag, resume is a new job (partial files resume through `Range`). The manifest URL is settings override, else `TSO_MODEL_MANIFEST_URL`, else `plugins.distribution.modelManifestUrl`. A capture with no model now opens the first-run window instead of notifying. Windows are built through `run_on_main_thread` (the capture thread and menu callbacks are not the main thread). No interface-language selector until a second locale exists. Licence texts live in `src-tauri/licenses/` and reach the about window through the `licences` command (`include_str!`). The Apache-2.0 text is the standard one from a local crate copy; the model notice names BDRC and the Hugging Face repository only.
**Alternatives:** A Save button; letting the UI pause by dropping the job; reading licence files at runtime from the bundle.
**Why:** Auto-save matches the tray menu, which also saves each click; a slot cleared before the terminal event avoids a "download already running" error on instant resume; compiled-in licences cannot go missing from the bundle.
**Trade-offs:** The shortcut recorder cannot capture combinations macOS reserves; the first-run window shows progress only from the next event if opened mid-download; pause latency is one 64 KiB read.
**Revisit if:** A second locale is added (add the selector), or users report the window missing progress after reopening mid-download.

---

## 2026-12-11 — Updater: one signing key, kept outside the repository, update downloaded before it is offered
**Chosen:** Updates are signed with a Tauri minisign key pair generated on the maintainer's Mac and stored in `~/.tauri/tibetan-screen-ocr.key` (private, mode 600) with its password in `~/.tauri/tibetan-screen-ocr.key.password`; only the public key is in `tauri.conf.json`. CI will receive the key and password as the GitHub secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (not set yet). Checks run 30 s after launch and every 24 h when "Check for updates automatically" is on (read on each tick); an update is downloaded and verified in the background and only then offered in the tray as "Restart to update to X", so installing is instant. Manual checks always notify; automatic ones only when an update is ready.
**Alternatives:** Offering the update first and downloading on click; a key per release; storing the key in the repository or only in CI.
**Why:** An installed app trusts exactly one public key, so continuity of that key is what keeps existing installs updatable. Downloading ahead avoids a stalled menu click and a half-installed state.
**Trade-offs:** Losing the private key or its password means no existing install can ever update again: the key and password must be backed up in the maintainer's password manager. The 24 h tick holds an update in memory (about 20 MB) until restart or quit.
**Revisit if:** The project is handed over to BDRC: the hand-over must include this key and password, or a final release signed with the old key that ships a new public key. Also revisit if the key is suspected to be exposed.

---

## 2026-12-11 — Release pipeline: draft releases published by hand, macOS-only CI for now
**Chosen:** `release.yml` runs on `v*` tags, builds only `aarch64-apple-darwin`, signs with the Developer ID certificate, notarises through tauri-action's Apple API-key environment (`APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_PATH` from the `APPLE_API_KEY_P8` secret) and creates a draft release; a verification step then checks the signatures, the tickets and that the signed `llama-server` runs (`--version`). The `.app` ticket (stapler) is fatal; a missing ticket on the `.dmg` only warns, since Tauri staples the app. Publishing the draft is manual. `ci.yml` runs on `macos-latest` only (fmt, clippy with `-D warnings`, tests, bench scorer), with an empty placeholder sidecar. Eight secrets are set by `scripts/set-release-secrets.sh`, never by hand-typing values.
**Alternatives:** Publishing automatically on tag; an Apple ID and app-specific password for notarisation; a Linux or Windows CI matrix now.
**Why:** The updater serves `latest.json` from the latest published release, so a release that fails the manual first-run check must not go live by itself. The API key avoids a personal Apple ID password in CI. Every crate here touches macOS-only APIs (Screen Recording, tray, Metal), so other runners would test nothing the product ships yet.
**Trade-offs:** One extra manual click per release; the workflows cannot be run locally and the first tag run is the real test (what Tauri staples is unconfirmed); `macos-latest` image changes can break the build.
**Revisit if:** Windows, Linux or Intel Mac builds start (add a matrix and non-macOS test jobs), or releases become frequent enough that the manual publish is a burden.

---

## 2026-12-11 — Review fixes: stall timeouts, per-strip cleanup, quietest cut row, settings ordering
**Chosen:** Downloads fail after 30 s of silence (connect, response head, each body read) instead of waiting forever, with no total timeout; update checks time out after 30 s and the update download after 15 min in total. Each strip's answer is cleaned on its own and strips without Tibetan are dropped before joining. Strip cuts fall on the row with the least ink in the gap (the middle one on a tie). `save_settings` registers the new shortcut, applies autostart, writes the file, and only then commits the in-memory state and drops the old shortcut, undoing the earlier steps on any failure. Shortcuts are compared as parsed key combinations, and the live shortcut is unregistered while the settings recorder has focus. A capture file with content counts as a capture whatever the exit status of `screencapture`; an empty or missing file is a cancel.
**Alternatives:** A total download timeout (breaks slow links on a multi-GB model); cutting bands at the gap middle (clips sparse marks); a plain string comparison of accelerators.
**Why:** A half-open socket otherwise blocks the download thread, so Pause does nothing and Resume reports a running download. Joining before cleanup left a literal "empty page" line in the middle of the copied text. Writing the file before committing means a failed write cannot leave the app running on settings that are not on disk.
**Trade-offs:** A link that sends nothing for 30 s counts as stalled (the partial file is kept and resumes). A non-zero `screencapture` exit with no image is now silent, so a real capture failure with no file looks like a cancel. If the settings window closes while recording, the shortcut stays paused until the field loses focus.
**Revisit if:** Users on slow links report spurious stalls, or silent capture failures show up in practice.

---

---

## 2026-12-11 — App and menu bar icon: ཨ inside capture corners, saffron
**Chosen:** User decision, from three rendered options: the Tibetan letter ཨ (Jomolhari, OFL) inside four square capture corners, white on a saffron squircle for the app icon; the same shape as a monochrome template in the menu bar. Stopped = everything at 45%; ready = solid; loading/reading = solid letter with the corners blinking (two frames, 500 ms), as the spec's "animated" tray state. The letter is centred on its ink bounds, not on the font's box.
**Alternatives:** The first icon (letter alone, outline when stopped, a dot when busy); a dashed selection rectangle on dark blue; the letter with a crosshair.
**Why:** Jérémy found the outlined menu bar glyph hard to read and the letter off-centre. A dot for "busy" read as an exclamation mark next to the letter, so the corners carry the activity instead.
**Trade-offs:** The letter is smaller in the menu bar than a letter-only icon.
**Revisit if:** Testers find the stopped (45%) state too faint to spot.

## 2026-12-11 — Capture feedback: notification, sound or both, with sounds the OS ships
**Chosen:** A `feedback` setting (`notification`, `sound`, `both`; default `both`) and two sound choices stored as stable ids (`"screenshot"` for macOS's own screenshot sound, `"system:<Name>"` for a `.aiff` of `/System/Library/Sounds`, `null` for none), resolved to a path only when played. Defaults: Screenshot on success, Basso on failure. Finding no Tibetan text plays the failure sound; a cancel is silent. Sounds play through `/usr/bin/afplay`, spawned and reaped on a helper thread. With "sound" only, capture results post no notification; notifications that ask the user to act (Screen Recording, shortcut registration, missing model) are unaffected. The sound list is read from the system folder, so it follows the OS. The settings window is now 560x720 points so the extra section fits without scrolling, even with a download in progress.
**Alternatives:** Storing paths; bundling sound files; `NSSound` through Objective-C bindings; a fixed list of names.
**Why:** Ids survive OS moves of the files and cannot point the player at arbitrary paths (names are checked before they are joined to the folder). `afplay` ships with every macOS and needs no new dependency. Shipping no sound files keeps the repository free of Apple assets.
**Trade-offs:** If Apple removes or renames a sound, that choice silently plays nothing (it shows as "None" in the window). Sound-only users with a silent failure sound get no sign of a failed capture except the app log.
**Revisit if:** The app ships on another OS, or users ask for their own sound files.

---

## 2026-12-11 — App event log: a small module and chrono, no logging framework
**Chosen:** `src-tauri/src/applog.rs` appends one line per event to `app.log` in the engine log's folder (`~/Library/Caches/tibetan-screen-ocr/`), rotated at 5 MB with `ocr_core::engine::rotate_log`, line breaks folded so each event stays on one line, a mutex so threads do not interleave. Events: app start (version) and quit, each capture (cancelled, no text, copied with the character count, failed with the message; selection time and OCR time apart), engine start with load time, restart after an exit, failed start, idle stop, requested stop and unexpected exit (the supervisor gained an event sink for this), downloads (start, pause, done, error), update checks and installs, saved settings (names of the changed fields only). Local timestamps come from `chrono` with only its `clock` feature, which Tauri already pulls in, so no new crate is built.
**Alternatives:** `log` + `simplelog`/`fern`, `tracing` + `tracing-appender`; UTC timestamps from `std` alone; `libc::localtime_r` by hand.
**Why:** A dozen call sites do not need levels, filters or targets, and a framework would also capture the noise of every dependency that logs. Users read this log next to their own clock, so local time with the offset matters; `chrono` gives it safely and costs nothing extra in the tree, where hand-written `localtime_r` would need `unsafe`.
**Trade-offs:** No log levels; nothing goes to the macOS unified log (Console.app). The capture-failed line includes the engine's error, which can quote the last lines of `llama-server.log` but never the recognised text, and the clipboard is never read.
**Revisit if:** Diagnosis needs debug-level detail or structured logs, or the app grows enough call sites that a framework pays for itself.

---

## 2026-12-11 — Bundled CC0 sounds as the feedback defaults
**Chosen:** User decision, from A/B listening against CleanShot X's capture and error sounds: the app ships two CC0 sounds, `app:pop` (Kenney "drop_002") for success and `app:buzz` (Freesound 849841 "ui-popup-sfx" by JeffPearson) for failure, as the defaults. They live in `src-tauri/sounds/` (credits in `CREDITS.md` there), are bundled as resources and listed first in the sound menus, before the macOS sounds. App sound ids are checked against a fixed list before a path is built. This supersedes the "no bundled sound files" part of the previous feedback entry.
**Alternatives:** CleanShot's own files (proprietary, not ours to ship; playing them from a local CleanShot install was offered); sounds synthesised from scratch (judged too different by Jérémy); the macOS Screenshot and Basso sounds (kept as choices).
**Why:** Jérémy wants the feel of CleanShot's pop and "errr". The two CC0 files were the closest of about 480 candidates (five Kenney packs and a CC0-filtered Freesound search), ranked by spectrogram distance over the first 250 ms, then chosen by ear.
**Trade-offs:** About 100 KB of WAV in the bundle. The buzz comes from Freesound's high-quality MP3 preview (the original needs an account), which is inaudible at this length. Existing settings files that saved the old defaults keep them.
**Revisit if:** The app ships on another OS (the WAV files are portable, `afplay` is not).

---

## 2026-12-11 — Settings window: System Settings layout, clickable sounds, custom sounds
**Chosen:** User decision, from a canvas of five rendered styles (https://claude.ai/artifact/1mhV2nZEQV9xjS2U9HoAeJ): on macOS, a System Settings window: a sidebar of five sections (General, Capture, Feedback, Engine, Model) with coloured tiles, one section shown at a time, the traffic lights over the sidebar (overlay title bar), 760x600 points. Feedback uses two switches (notification, sound; the last one on cannot be turned off) mapped onto the existing `feedback` setting, and one radio group of sound buttons per event: a click plays the sound and picks it. Users add their own sounds ("Custom sound…"): AIFF, WAV, MP3, M4A or CAF, at most 5 MB and 5 seconds (measured with `afinfo`, which also rejects files that are not audio), copied into `<app data>/sounds/` under a sanitised, unique name, with the id `custom:<file name>`; they appear in both lists and are removed with a × shown on hover or focus. Removing a sound in use puts that event back on its default. The bundled `app:pop` is labelled "Bubble", since macOS has its own "Pop". On Windows the Fluent style (artboard C) and on Linux the GNOME/Adwaita style (artboard E) come in Phase 3 as stylesheets over the same markup.
**Alternatives:** Toolbar tabs (macOS 26 style, A); one branded look on every OS (D); keeping pop-up menus with a Play button; a file-picker plugin (`tauri-plugin-dialog`) instead of an `<input type="file">` whose bytes are sent as a raw IPC body.
**Why:** Jérémy picked B and asked to try sounds without a pop-up menu and to add his own. Native styles per OS because a settings window is where a web-based app looks most foreign; one markup keeps the logic and tests single. The raw IPC body avoids a new plugin and lets Rust do every check on the bytes it writes.
**Trade-offs:** About 18 buttons per list on macOS (two lists fit the window without scrolling today; a Mac with many more system sounds would scroll the pane). The sidebar has no search field (five sections). Custom sounds are checked with `afinfo`, so the import is macOS-only until Phase 3.
**Revisit if:** The sound lists grow past the window, or users want to manage many custom sounds.

---

## 2026-12-11 — Seven bundled sounds, Drop 4 by default; windows shown once drawn
**Chosen:** User decision: the app ships Kenney's four "drop" sounds (`app:drop1` … `app:drop4`, labelled Drop 1–4) and three error sounds (`app:buzz`, `app:balloon`, `app:deny`, from Freesound, all CC0); defaults are Drop 4 for success and Buzz for failure. The earlier `app:pop` id (= Drop 2) is gone: the app was not released, so no settings file outside Jérémy's needed migrating. Separately, every window is now built hidden and in the light theme, and its page shows it once its content is drawn, with a 1.5 s fallback in Rust.
**Alternatives:** Keeping `app:pop` as an alias; giving the drops descriptive names.
**Why:** Jérémy refers to the sounds by their Kenney numbers. The settings window used to open as an empty dark window (macOS in dark mode) before the light page replaced it.
**Trade-offs:** Up to 1.5 s with no window if a page fails before drawing.
**Revisit if:** A page legitimately needs longer than 1.5 s before it can draw.

---

## 2026-12-11 — Update window and automatic installs while idle
**Chosen:** User decision: our own update window on top of Tauri's updater plugin, shaped like the usual macOS one: icon and title, the release notes in a scrolling box, an "Install updates automatically" box, "Later" and "Restart now". It opens by itself when an automatic check has downloaded an update, and "Check for updates…" in the menu opens it at once to follow the check (checking, download percent, ready, up to date, failed), replacing the notifications. "Install updates automatically" (setting `auto_install`, off by default; in the window, the menu and the settings) means: once downloaded, the update is installed and the app restarts on its own as soon as no capture is running and no window is open, then a notification says which version is now running. Ticking it turns the automatic checks on too, since they are what finds updates. The notes come from the version's section of `CHANGELOG.md`, which the release workflow puts in the GitHub release and so in `latest.json`; Rust turns them into plain blocks (headings, lists, quotes, bold, code; link addresses dropped) that the window builds with `textContent`.
**Alternatives:** Sparkle through `tauri-plugin-sparkle-updater` (the standard macOS window for free, but a second update channel with its own appcast and key, a transition release, macOS only, and a small, little-used plugin carrying every future update); installing on quit, Sparkle's rule (a menu bar app almost never quits); fetching the notes from the GitHub API; rendering the Markdown as HTML in the page.
**Why:** Jérémy found the update flow from the menu bar poor (no sign of progress, a notification pointing at a menu item) and wanted the window to come by itself with the changelog and the choice. One updater serves macOS now and Windows and Linux in Phase 3. `latest.json` is not covered by the update signature, so its text is never treated as HTML, and the window opens no address.
**Trade-offs:** Our window has to be kept close to the platform's look by hand. An unattended restart can surprise someone who walks back to the Mac (it never cuts a capture short). Apps up to 0.2.0 do not have this window: the update to the first version that has it goes through the old menu item.
**Revisit if:** Users report unexpected restarts, or a well-maintained native updater UI becomes available for Tauri on every OS.

---

## 2026-12-11 — The resident-memory criterion is measured as the memory footprint
**Chosen:** User decision: Phase 2's "under 60 MB with the engine stopped" is measured as the physical memory footprint (what Activity Monitor's Memory column shows; `footprint`/`vmmap` "Physical footprint"), about 24 MB, not the resident set size (about 101 MB).
**Alternatives:** RSS, which counts the shared WebKit and system framework pages that other apps map too.
**Why:** The footprint is what the app costs the Mac; most of the RSS is shared pages that stay resident anyway.
**Trade-offs:** None in practice; the RSS figure is kept in mind if the app ships webviews that stay open.
**Revisit if:** The footprint at rest grows past 60 MB.

---

## 2026-12-11 — Intel Macs through one universal app
**Chosen:** User decision to support Intel Macs, with these calls of mine: a single universal app (`--target universal-apple-darwin`), so one `.dmg` and one update feed serve every Mac; on Intel the engine runs on the CPU, built with SSE4.2, AVX, AVX2, FMA, F16C and BMI2 (every Intel Mac from 2013, Haswell, on); the x86_64 server is cross-built on the Apple Silicon runner. Every slice of `llama-server` now targets the app's `minimumSystemVersion`, read from `tauri.conf.json`, and the release checks it.
**Alternatives:** Dropping Intel (the last Intel Macs date from 2020 and Apple is ending their macOS updates); a separate Intel `.dmg` and updater entry; llama.cpp's Metal backend on Intel GPUs (built for Apple GPUs, poor or unsupported on Intel and AMD ones); an AVX-only build for 2012 Macs (slower for everyone, and those Macs cannot run the app's macOS anyway).
**Why:** Jérémy expects many users to keep old iMacs and MacBooks. A universal app costs a `.dmg` about twice as large (about 28 MB) and nothing in the code. While adding it, the shipped `llama-server` turned out to declare macOS 26 as its minimum (CMake's default is the build machine's version): it would not have started below macOS 26.
**Trade-offs:** Capture on Intel is CPU-bound: 3.4 s on an M1 Max CPU, likely 5–10 s on a typical Intel MacBook (to be measured). A larger download for Apple Silicon users. The cross-built x86_64 server can only be run in CI through Rosetta, so the real test is on an Intel Mac.
**Revisit if:** Intel users report captures too slow to be useful, or a release drops macOS versions that Intel Macs run.

---

## 2026-12-12 — A pill beside the selection while a slow capture is read
**Chosen:** User decision: when reading a capture takes more than one second, a small pill appears below and to the right of the cursor (where the selection ended), "Reading the text…" with a spinner, and goes away as soon as the capture ends, before the notification and the sound. My calls: it is a native AppKit panel (`NSPanel`, non-activating, borderless, translucent HUD material, clicks pass through, on every Space and over full-screen apps), not a Tauri webview window; the delay is 1 s; the text never changes (no "starting the engine" stage, no band count).
**Alternatives:** A notification "Reading…" (it cannot update, so two notifications per capture, both left in Notification Center); the blinking menu bar icon alone (unnoticed at 10 s); a transparent Tauri window drawing the pill in HTML (needs `macOSPrivateApi` for transparency, starts a WebKit process while the engine has every core busy, and the window activation of a tray app is harder to keep from stealing focus).
**Why:** The CPU bench on GitHub's Intel runner reads a capture in about 10 s, and the first capture after the engine starts takes about 12 s on Apple Silicon too: with only the icon, it looks as if nothing happened. The native panel appears at once, costs nothing in memory when absent, and keeps the user's app focused, ready for the paste.
**Trade-offs:** macOS only: Windows and Linux need their own pill in this phase (a layered window, a GTK popup or a portal-friendly equivalent), behind the same `pill::while_reading`. The cursor can be away from the selection after a window capture (Space then click) or a keyboard-cancelled drag; the pill is then beside the cursor anyway.
**Revisit if:** Users find the pill distracting on fast Macs (raise the delay), or want progress for long multi-band captures.

---

## 2026-12-12 — Models in the local data folder
**Chosen:** User decision to keep models in `dirs::data_local_dir()` (`%LOCALAPPDATA%` on Windows) rather than `dirs::data_dir()` (`%APPDATA%`, which roams). Settings and custom sounds stay in the roaming folder. No code moves existing models: the only Windows installs are Jérémy's two test machines, moved by hand.
**Alternatives:** Keep `%APPDATA%`; move the folder at startup.
**Why:** A roaming profile copies `%APPDATA%` between PCs at every sign-in, which a 1.1 GB model must not ride along with. On macOS and Linux the two folders are the same, so nothing changes there.
**Trade-offs:** A pre-release Windows install loses its model until it is moved or downloaded again.
**Revisit if:** Never, unless the model becomes small.

---

## 2026-12-12 — Our own selection overlay on Windows
**Chosen:** User decision to draw the region selection ourselves on Windows instead of opening the Snipping Tool (`ms-screenclip:`). My calls: a native Win32 window, not a webview, spanning the virtual screen; the screens are captured first and shown frozen and dimmed, the selection at full brightness; Esc or a right click cancels; the crop comes from the frozen capture, so nothing goes through the clipboard.
**Alternatives:** Keep the Snipping Tool and ask users to turn off its auto-save; a Tauri webview overlay.
**Why:** The Snipping Tool is broken or missing on some PCs (Jérémy's Windows 10 ThinkPad: Win+Shift+S itself does nothing), shows its own "Screenshot copied" toast, saves every capture to `Pictures\Screenshots` by default, and replaces the clipboard with an image. A webview overlay would take a noticeable moment to appear and complicates spanning monitors with different scales.
**Trade-offs:** More code we own (capture, drawing, multi-monitor, DPI); no live content under the selection, since the screens are frozen.
**Revisit if:** Windows offers a selection API that returns pixels to the caller without the toast or the saved file.

---

## 2026-12-12 — One CPU backend per processor generation on Windows
**Chosen:** User decision for the approach upstream llama.cpp uses in its own Windows builds: `GGML_BACKEND_DL` with `GGML_CPU_ALL_VARIANTS`, so the server loads, at start, the CPU backend DLL that suits the PC (plain x86-64, SSE4.2, Sandy Bridge, Haswell, the AVX-512 generations, Alder Lake). My calls: MSVC rather than upstream's clang (the toolchain already in use; it skips only the Ivy Bridge, Piledriver, Zen 4 and Cooper Lake variants, whose PCs fall back to the one below); the C++ runtime stays linked into every DLL; OpenMP off, since MSVC's needs `vcomp140.dll`; the DLLs ship next to the sidecar through `tauri.windows.conf.json`. CI runs the server on a tiny public model natively and under Intel SDE as a Sandy Bridge and a Nehalem.
**Alternatives:** Keep one Haswell-baseline binary (fails on older PCs); ship two servers, Haswell and a no-AVX fallback, chosen by the app (fewer files, but 2011–2013 PCs would get the slowest one).
**Why:** The Haswell baseline, right for Intel Macs, crashed on Jérémy's Windows 10 ThinkPad with `0xc000001d` (illegal instruction): many Windows PCs still in use predate AVX2. Per-generation backends cover every x86-64 PC and give newer ones their best code.
**Trade-offs:** About a dozen DLLs in the install folder instead of one exe; a longer llama.cpp build in CI; each DLL carries its own copy of the C++ runtime, which is safe only because ggml and llama talk across DLLs through C APIs.
**Revisit if:** A crash points at memory crossing DLLs (switch to the shared runtime shipped app-local), or the Windows bench shows the thread pool slower than OpenMP.

---

## 2026-12-12 — The Windows server shares the DLL C++ runtime, shipped app-local
**Chosen:** Build llama.cpp on Windows with the DLL C++ runtime (`/MD`) and copy the runtime DLLs (`msvcp140*.dll`, `vcruntime140*.dll`, `concrt140.dll`) from the building Visual Studio's redistributable folder next to the server. This replaces the "runtime linked into every DLL" call of the entry above.
**Alternatives:** Keep a static runtime per DLL; require the Visual C++ redistributable on the PC.
**Why:** With a runtime copy in each DLL, the server died while loading any model (`FAST_FAIL_INVALID_ARG` in `llama.dll`, found by running it under cdb in CI): a C runtime object made by one DLL's copy was handed to another's, which rejects it. The DLL runtime is what upstream builds and tests; app-local deployment is supported by Microsoft and asks nothing of the user.
**Trade-offs:** Four or five more files in the install folder, and they are not serviced by Windows Update; a newer system copy is not used while ours sits next to the server.
**Revisit if:** The app moves to an installer that can install the redistributable, or Microsoft drops app-local deployment.

---

## 2026-12-13 — The vision encoder file depends on the processor
**Chosen:** User decision: the manifest keeps the f16 vision encoder in `files` and lists a Q8_0 encoder whose `ffn_down` tensors are F32 as an `alternatives` entry for CPUs without F16C. The app checks the CPU at download time (`is_x86_feature_detected!("f16c")`; always present on Apple Silicon) and downloads the alternative in place of the f16 file. App versions without the field ignore it and keep downloading `files`.
**Alternatives:** The Q8_0/F32 encoder for every PC; the f16 encoder everywhere; a plain Q8_0 encoder (its 27 `ffn_down` tensors stay F16, since their 4304 columns are not a multiple of 32).
**Why:** Measured on 120 images and on a real PC. On an i7-2760QM (Sandy Bridge, no F16C) a short line took 95 s with f16, 39 s with plain Q8_0 and 16 s with the Q8_0/F32 file: without F16C every f16 value is converted in software. Where F16C exists the Q8_0/F32 file is slower (GitHub Windows runner, CPU: 8.83 vs 7.75 s/image; Apple Silicon Metal: 0.97 vs 0.71 s/image). Accuracy is unchanged (core CER 3.65–3.92%, gate 4.5%; 2 of 120 outputs differ on Metal).
**Trade-offs:** A second encoder file to produce, upload and keep in step with the f16 one. The choice is made once, at download: a model copied from another machine is not swapped, and there is no automatic model update yet.
**Revisit if:** Model updates become automatic (re-check the choice then), a quantization is found that is as fast as f16 with F16C, or llama.cpp gains a fast f16 path for CPUs without F16C.

---

## 2026-12-13 — The Windows installer ships without an Authenticode signature, for now
**Chosen:** Release the NSIS installer unsigned. The updater artefacts are signed with the app's own updater key, as on the Mac, so updates are still verified.
**Alternatives:** A standard or EV code-signing certificate (yearly cost, identity checks, a hardware token or cloud HSM for new certificates); Azure Artifact Signing (monthly fee, identity validation, availability depends on the country and on being an organisation).
**Why:** No certificate exists yet and getting one is Jérémy's call (cost, identity). Signing does not change how the app works; it changes the first-run warning.
**Trade-offs:** SmartScreen shows "Windows protected your PC" on the first run of each new version until it builds reputation; users must click "More info" then "Run anyway". Some company PCs block unsigned installers.
**Revisit if:** Jérémy gets a certificate, or testers report that the warning stops them.

---

## 2026-12-13 — User decision: on Wayland, a slow capture shows a "Reading…" notification
**Chosen:** Under Wayland, once reading passes 1 s, a system notification says the text is being read; the result's notification (or sound) follows as usual. Under X11 the pill shows beside the selection, as on macOS and Windows.
**Alternatives:** The tray icon's blink alone (discreet, but easy to miss, and GNOME shows no tray icon without the AppIndicator extension); an undecorated pill the compositor places itself (usually mid-screen, far from the selection).
**Why:** Wayland does not let an app place a window next to the cursor, so the pill cannot sit beside the selection there. A notification is the one visible sign every Wayland desktop shows where the user expects it.
**Trade-offs:** A slow capture shows two notifications (reading, then the result).
**Revisit if:** GNOME supports the layer-shell protocol, or the notification proves noisy in use.

---

## 2026-12-15 — Linux capture goes through the Screenshot portal first, and its file is deleted
**Chosen:** Under Linux the app asks xdg-desktop-portal's Screenshot portal (interactive, modal) for the region, reads the file the portal returns and deletes it. Only a missing portal sends the capture to the tools (`gnome-screenshot`, `spectacle`, `maim`, the first installed): no portal on the bus, no session bus, or a `Response(Other)` answer. A cancelled response ends the capture; any other portal error is an error, never a fall-through to the tools.
**Alternatives:** The tools first (they differ per desktop and X11-only ones do nothing under Wayland); our own overlay over a frozen screen image, as on Windows (Wayland gives apps no screen contents without the portal); keeping the portal's file.
**Why:** The portal is the one route that works on GNOME and KDE under Wayland and X11 and asks the user's consent in the desktop's own UI. It saves the screenshot into the user's Pictures folder, so leaving it would keep a copy of whatever was on screen, which the app has no reason to keep; the file is removed even if reading it fails, and a failed removal is logged. `Response(Other)` falls back as a design choice: a backend may answer it when it cannot serve the request, and the tools are then the only route left.
**Trade-offs:** Not exercised against a real portal yet (unit tests and source reading only); a desktop's own screenshot UI shows instead of our selection overlay; a crash between the portal's write and our delete leaves a file in Pictures.
**Revisit if:** The VM test shows a desktop where `Response(Other)` hides a real failure, or portal backends stop writing files to Pictures.

---

## 2026-12-15 — The server's API key goes in a private file, on every OS
**Chosen:** The app writes the random API key to a temporary file (mode 0600 on Unix, removed when the engine drops) and starts `llama-server` with `--api-key-file`. The flag is in upstream llama.cpp itself (`common/arg.cpp` at the pinned commit), not in our patch: one key per line, blank and `#` lines skipped.
**Alternatives:** `--api-key` on the command line as before; an environment variable; a Linux-only change.
**Why:** A command line is readable by every local user in `/proc/<pid>/cmdline` (and in `ps` on macOS); the file is readable by the owner only. Keeping one code path for all three systems avoids a Linux-only branch to test.
**Trade-offs:** One more line in the llama.cpp patch to carry until upstream has the option; a file exists for as long as the engine runs.
**Revisit if:** Upstream llama.cpp gains an equivalent option, or the server can read the key from stdin.

---

## 2026-12-15 — ubuntu-22.04 is the Linux build floor
**Chosen:** Linux bundles are built and tested on `ubuntu-22.04` (glibc 2.35, webkit2gtk-4.1). They are expected to run on distributions with glibc 2.35+ and webkit2gtk-4.1, such as Ubuntu 22.04+; not tested on others.
**Alternatives:** `ubuntu-24.04` (newer toolchain, but the bundles would need glibc 2.39); a container with an older distribution; Flatpak.
**Why:** A binary needs a glibc at least as new as the one it was linked against, so the oldest supported system is where to build. 22.04 is the oldest Ubuntu with webkit2gtk-4.1, which Tauri 2 needs.
**Trade-offs:** An older compiler in CI; Ubuntu 20.04 and its relatives are out.
**Revisit if:** 22.04 reaches its end of support, or a dependency needs a newer glibc.

---

## 2026-12-15 — The Linux server finds its CPU backends through LD_LIBRARY_PATH and a `*.so*` resource glob
**Chosen:** `tauri.linux.conf.json` bundles `binaries/*.so*` as resources, and the app starts the server with its working directory and `LD_LIBRARY_PATH` set to the resource folder (Linux only).
**Alternatives:** `RPATH=$ORIGIN` alone (as in the AppImage); copying the libraries next to the sidecar in `/usr/bin`.
**Why:** In the `.deb` the sidecar sits in `/usr/bin` and resources in `/usr/lib/Tibetan Screen OCR/`, so `$ORIGIN` cannot reach them. The glob is `*.so*` because the libraries carry versioned sonames (`libllama.so.0`).
**Trade-offs:** The environment variable is inherited by anything the server starts (it starts nothing); the folder name has a space, which works but would break an unquoted shell use.
**Revisit if:** The bundle layout changes, or the libraries are linked statically.

---

## 2026-12-15 — The X11 reading pill detects a dark theme only from two settings
**Chosen:** The pill reads GTK's `gtk-application-prefer-dark-theme` and the theme's name, and is dark when either says so. In practice only a theme name ending in `-dark` (for example Yaru-dark) does it: every window is built with a light theme, so tao sets prefer-dark to false for the process, and GNOME never sets it. Nothing else is read, and the pill does not check that a compositor is running.
**Alternatives:** The desktop's colour-scheme setting (an XDG portal or GSettings key); sampling the pixels behind the pill; no theming.
**Why:** The two GTK settings are readable synchronously on the main thread without a new dependency. The cost is that plain Adwaita dark on GNOME (colour scheme set, theme name `Adwaita`) reads as light, so the pill shows light on a dark desktop there. Without a compositor an RGBA window has black corners; we did not add a check because the case is rare on desktops that run X11 sessions today.
**Trade-offs:** A light pill on some dark desktops; black corners with no compositor.
**Revisit if:** The VM test shows either defect, or testers report them.

---

## 2026-12-15 — Start at login relies on tauri-plugin-autostart's AppImage handling
**Chosen:** No autostart code of our own. The plugin uses `$APPIMAGE` as the program path when set, else the executable's path, and writes a `.desktop` entry with that path quoted.
**Alternatives:** Writing the `.desktop` file ourselves; a helper that chooses the path and passes it to the plugin (the plugin offers no override, so it would be dead code).
**Why:** The plugin already does what the port needs, and its quoting handles spaces and shell characters.
**Trade-offs:** The entry follows the path it was written with: it goes stale if the AppImage is moved, or if the user switches between the `.deb` and an AppImage (toggle the setting off and on). An empty `APPIMAGE` would give an empty command (not realistic).
**Revisit if:** Testers hit a stale entry often, or the plugin changes its path handling.

---

## 2026-12-16 — Updates install automatically by default
**Chosen:** User decision: "Install updates automatically" (`auto_install`) is on by default. It replaces the "off by default" of the 2026-12-11 entry; the behaviour itself is unchanged (install only once downloaded and verified, restart only when no capture is running and no window is open, then a notification). A settings file that already holds `auto_install` keeps its value; a new install, or a file written before the setting existed, gets the new default.
**Alternatives:** Keep it off and rely on the update window that opens by itself when an update is ready.
**Why:** A tray app is rarely looked at, so an update that waits for a click can wait for weeks, and most fixes so far (Intel Macs, macOS 13 pill, processor-specific model choice) only help once installed. The unattended restart never cuts a capture short.
**Trade-offs:** A bad release reaches every default install without anyone choosing it, so the checks before a release matter more (see the next entry). Someone who walks back to the computer may find the app restarted.
**Revisit if:** Users report surprise restarts, or a release has to be pulled after it auto-installed.

---

## 2026-12-16 — The CPU bench gate stays a manual run before releases
**Chosen:** User decision: `bench-cpu.yml` stays a manual dispatch, not a required step of `release.yml`. It must be run, and pass, before tagging any release that changes the engine: the model or mmproj files, the llama.cpp version or build flags, the server arguments, or the image preprocessing. A release that changes only the UI, the tray or the packaging does not need it.
**Alternatives:** Run the bench on Linux, Windows and Intel Mac as part of every release (about 20 more minutes per release, and the model download on each runner).
**Why:** Most releases so far touched no part of the engine, and the macOS Metal bench already runs locally during engine work. With updates now installing by default, the rule for when the bench is due has to be written down rather than remembered.
**Trade-offs:** Relies on whoever tags knowing whether the engine changed; a forgotten run ships an untested engine to every default install.
**Revisit if:** An engine regression ships, or releases become frequent enough that the judgement call is error-prone.

---

## 2026-12-18 — The model repository is public
**Chosen:** User decision, after BDRC's CTO (Elie Roux) agreed: `frerejeremy/tibetan-ocr-GGUF` on Hugging Face is public, with a model card (`base_model: BDRC/tibetan-ocr`, `base_model_relation: quantized`), the Apache-2.0 `LICENSE`, and a `NOTICE` that credits BDRC and PaddleOCR-VL, names the converted revision (`50506eb6d8`) and lists the changes (GGUF conversion, Q4_K_M text model, f16 and Q8_0/F32 vision encoders, no retraining). The card says the files need the sequential-position llama.cpp patch and gives the app's server and decoding settings. This is Phase 4's first task, done while Phase 3 waits for the Linux VM test.
**Alternatives:** BDRC hosting the GGUF files itself; sharing the files privately with testers; moving the repository into an organisation to add members.
**Why:** Elie wanted to test locally, and a private repository in a personal Hugging Face account cannot be shared with one person. Publishing makes the first-run download work for everyone, including the already released 0.3.x apps, whose manifest URL is unchanged. BDRC's own repository ships no LICENSE or NOTICE file, so ours carry the attribution Apache-2.0 asks of a modified redistribution.
**Trade-offs:** The files can now be copied and cached anywhere; publishing cannot be undone. Downloads count against Jérémy's Hugging Face account. The 0.3.2 release notes still say the model is not published.
**Revisit if:** BDRC wants to host the files itself (the manifest URL is in `tauri.conf.json`, and Hugging Face redirects a moved repository).

---

## 2026-12-18 — Release platforms build side by side; one last job writes the updater feed
**Chosen:** User decision: the release workflow creates the draft first, builds macOS, Windows and Linux in parallel with tauri-action's feed turned off (`uploadUpdaterJson: false`), then a last job writes `latest.json` once with `scripts/make-updater-feed.py`, which reproduces tauri-action v1's keys (`<os>-<arch>` and `<os>-<arch>-<bundle>`, a universal Mac archive serving both architectures), signatures, API asset URLs and notes.
**Alternatives:** Keep the jobs one after another (0.4.0: Mac, then Windows, then Linux, about an hour); run them in parallel and let each job update the feed.
**Why:** tauri-action updates `latest.json` by reading, extending and re-uploading it, so two jobs at once can drop one side's entries, and an Intel Mac, a PC or a Linux AppImage would then never see the update. Writing it once at the end removes the race and saves the 20–30 minutes the jobs spent waiting for one another. The script's output was checked against the feed tauri-action wrote for v0.4.0: same keys, signatures, URLs and notes.
**Trade-offs:** A copy of tauri-action's feed logic to keep in step: a new bundle kind (an MSI, an RPM) or a change of key format upstream needs the script updated.
**Revisit if:** tauri-action gains a feed-only mode, or the bundles or the updater plugin's key format change.

---

## 2026-12-25 — An official BDRC app
**Chosen:** User decision, agreed by BDRC's CTO (Élie Roux): the app is presented as BDRC's. The welcome guide and About show the knot of BDRC's logo and "by the Buddhist Digital Resource Center", and "unofficial" is gone from the app and the README. The app icon and the bundle identifier stay as they are.
**Alternatives:** Stay an unofficial tool that credits BDRC; replace the icon with BDRC's logo.
**Why:** The model is BDRC's, and BDRC wants to offer the app. The icon already uses the gold of BDRC's palette and says what the app does, which the knot would not. The identifier holds the users' settings and the Screen Recording permission, so changing it is a migration of its own.
**Trade-offs:** The repository, the Hugging Face model, the signing certificate and the update URL still belong to Jérémy's accounts.
**Revisit if:** The repository moves to BDRC: identifier, certificate and updater endpoint have to be planned together.

---

## 2026-12-25 — One look on every OS, light and dark
**Chosen:** User decision: every window has the same BDRC look on macOS, Windows and Linux. It replaces the skin per OS (System Settings, Fluent, Adwaita) of 2026-12-11 and Phase 3. The windows follow the system's theme, or the one set in `theme` (`system`, `light`, `dark`). Crimson `#8b1e2b` leads in light mode and gold `#e5a832` in dark mode, where crimson on the dark ground has a contrast of 1.8. Text stays in the OS's typeface; Jomolhari (Tibetan) and a subset of Source Serif 4 (the app's name) are bundled. About is a section of Settings.
**Alternatives:** Keep the native skins and tint them; light only.
**Why:** The app now carries an institution's identity, which three skins would dilute, and each window had to be designed and checked three times. Bundling Jomolhari makes the Tibetan in the guide look the same everywhere: Windows and Linux have other fonts, or none.
**Trade-offs:** The windows no longer pass for the OS's own. The fonts add about 360 KB.
**Revisit if:** Users find the windows out of place on one OS.

---

## 2026-12-25 — Default shortcut: Control+Option+Command+T on the Mac
**Chosen:** User decision: new installs on the Mac get Control+Option+Command+T, three keys in a row, easier to press than Command+Option+Shift+T. Windows and Linux keep Ctrl+Alt+Shift+T. An install from before 0.5 keeps the shortcut it had: `load_at_launch` recognises one by its settings file, or by its model when it never saved a setting.
**Alternatives:** The same keys everywhere; move existing users too.
**Why:** On a PC the key between Ctrl and Alt is the Windows key, whose combinations belong to the system. Changing a shortcut people have learnt, in an update that installs itself, would look like a broken app.
**Trade-offs:** Two defaults to document, and Macs that differ by install date.
**Revisit if:** The shortcut clashes with a common app.

---

## 2026-12-25 — Welcome guide, and how the Screen Recording permission is detected
**Chosen:** The first-run window becomes a guide in steps (welcome, model, permission on the Mac, try it, ready). Its step is saved in `guide_step`, so it comes back after a restart or a quit; `null` means over. While the permission step is shown, the app asks for the permission every second or so, in its own process and in a new process of itself (`--screen-recording-probe`). If neither sees it once the user is back from System Settings, the guide offers "Restart now".
**Alternatives:** Always ask for a restart; try a capture and look for window titles; only offer the button.
**Why:** macOS appears to answer a running process with what it knew when the process first asked, so a new process should see the change at once. `screencapture`, which takes the picture, is a new process too, so no restart should be needed.
**Trade-offs:** A short-lived process per second while that step is open. The behaviour is not documented by Apple, hence the restart button as a way out.
**Revisit if:** The test on a real grant shows that only a restart helps: then drop the probe.

---

## 2026-12-25 — The menu holds only actions
**Chosen:** User decision, after trying the new look: the menu bar menu is Capture (with its keys, on the Mac), Settings, Check for updates and Quit, plus "Restart to update" when an update is ready. The text format, line breaks and automatic installs are only in Settings; the log folder and About are in Settings > About.
**Alternatives:** Keep the quick switches for the text format in the menu.
**Why:** Eleven lines hid the one that matters, and every switch existed twice.
**Trade-offs:** Going back and forth between Unicode and Wylie now takes the settings window.
**Revisit if:** Users who alternate between the two ask for a quick switch.

---

## 2026-12-25 — One window at a time for the Screen Recording permission
**Chosen:** The first click in the guide only has macOS ask its own question, whose button leads to System Settings. The app remembers it was asked (`screen_recording_asked`), and later clicks open System Settings. The guide says to accept macOS's "Quit & Reopen": it saves its step, so it carries on after it.
**Alternatives:** Open System Settings at once and leave out macOS's question; do both, as before.
**Why:** Both at once put two windows in competition (seen in Jérémy's test). Without the question the app may not be listed in System Settings, and macOS asks it only once, so it cannot be the only way either.
**Trade-offs:** Someone who was asked by an older version sees nothing on the first click, and has to click "Open System Settings".
**Revisit if:** macOS changes how it asks.

---

## 2026-12-25 — macOS's other questions are asked from the guide, not over a capture
**Chosen:** On "Try it here" the guide takes a one-point picture and throws it away, so that macOS (15 and later) asks at once whether the app may read the screen directly; a line on the page says to choose Allow. The guide window stays over the others until a capture has worked. Captures made there show their result in the guide and send no notification; the first notification goes out on the last step, whose text says why macOS then asks about notifications.
**Alternatives:** Let each question come when macOS thinks of it.
**Why:** In Jérémy's test the first question came just after the selection; answering it left the guide behind the other windows, and the notifications question followed while the result was due. The system log shows macOS's question is tied to the first picture taken through the app, whatever its size.
**Trade-offs:** macOS does not say whether it asked, so the line shows on every Mac with macOS 15 or later. macOS repeats the direct access question from time to time, outside the guide.
**Revisit if:** The app moves to macOS's own window picker, which needs neither permission.

---

## 2026-12-25 — In the Dock and the menu bar by default, on the Mac
**Chosen:** User decision: new installs on the Mac show the app in the Dock and in the menu bar, and `app_icon` (`both`, `dock`, `menu_bar`) in Settings > General chooses. With a Dock icon the app has ⌘Tab and its own menus at the top of the screen; a click on the icon with no window open leads to the unfinished guide, or to Settings. Installs from before 0.5 stay in the menu bar only.
**Alternatives:** Menu bar only, as before; a Dock icon only while a window is open.
**Why:** In the menu bar only, a window that goes behind the others cannot be found again: no Dock icon, no ⌘Tab. That happened in Jérémy's test of the guide. A menu bar full of icons, or the notch, can also hide the app altogether.
**Trade-offs:** One more icon in the Dock for a tool mostly used by its shortcut. A Dock app still opens no window at launch, so that starting at login stays silent.
**Revisit if:** Users mostly switch it off.

---

## 2026-12-25 — A new bundle identifier must not reuse the old app's path
**Chosen:** Note for the hand-over to BDRC, found while testing: when the identifier changes but the app stays at the same path, macOS 27 takes the Screen Recording record of the old identifier for this app's, asks its question, and does not add the app to the list in System Settings, so the permission cannot be given.
**Alternatives:** None tried yet.
**Why:** Seen with a trial build whose identifier went from `.test` to `.test2` in the same folder; the system log says `markedDenied via=alreadyInTCC`, and `tccutil` refuses to reset the old identifier once no app has it.
**Trade-offs:** The updater replaces the app in place, so an update that changes the identifier would hit this on every Mac.
**Revisit if:** The identifier has to change: reset the old record while the old app is still installed, or ship under another file name, and try it first.

---

## 2026-12-25 — Notifications have their own step in the guide, on the Mac
**Chosen:** User decision: between "Try it here" and "You're ready", a step shows what a notification is for and what macOS's question looks like, with "Allow notifications" and "Just play a sound" (which turns notifications off, so macOS never asks). The app asks through `UNUserNotificationCenter`, which also tells the answer: the step ends on the same tick as the others, or offers System Settings after a refusal. It replaces the notification sent from the last step, decided earlier the same day.
**Alternatives:** A line of text on the last step, as first built; let the first notification bring the question up.
**Why:** macOS's message ("Notifications may include alerts, sounds and icon badges") says nothing about this app, disappears behind its Options menu, and is easily taken for an advertisement.
**Trade-offs:** A sixth step on the Mac. The notifications themselves still go through Tauri's plugin and the older macOS interface; both share one permission.
**Revisit if:** Tauri's plugin moves to `UNUserNotificationCenter` and exposes the permission itself.

---

## 2026-12-25 — Tight or careless selections: a margin, no letter scraps, no repeated line
**Chosen:** After the upscale, a side with less than a quarter of a line of blank page gets a full line of it. Before the upscale, ink that touches the left or right side and reaches at most a quarter of a line into the capture is erased. When the capture holds one line of ink and every line of the answer is that same line, one copy is kept.
**Alternatives:** The margin before the upscale (it counts in the height, so small text was upscaled less: 17% errors on 15 px text, bench gate failed). Erasing up to half a line (a final letter visible at more than 80% was dropped 28 times out of 28). Half a line of margin (one invented text left in 140, against none). General filters on repeated text (the spike's two made results worse, hence the strict condition).
**Why:** In Jérémy's test, selecting three syllables gave the text twice, or made-up text of up to 2,053 characters. The model takes a piece of a letter for the start of a word and writes a sequel; without a margin it also repeats lines or sees no text. Measured with the app's own code on 360 selections of the guide's page and of the test fonts: 44 invented texts and 8 empty results before, none after, and all 327 edge letters visible at 80% or more on the guide's page were kept. The bench went from 3.9% to 3.2%.
**Trade-offs:** A letter cut near its middle is often left out or misread. A tight selection makes a larger image, so a little more work on a slow processor. `spike/prep.py` no longer describes the whole preprocessing: `prepare` still matches it, `prepare_bands` adds the first two steps.
**Revisit if:** The model is trained on tight crops.

---

## 2026-12-25 — Settings: a taller window whose height the user can change
**Chosen:** User decision: the window opens 720 points tall instead of 590, less on a small screen (what is free, minus 60), and can be dragged taller or shorter, not wider. The page keeps the height in its own storage and restores it before the window shows. The Capture preview puts the page and the pasted text side by side, and "Show the app in" is three buttons side by side instead of a list.
**Alternatives:** Only taller, or only adjustable. Tauri's window-state plugin (a dependency for one number). A free width: the pages are drawn for 780 points and would only gain empty space. Three pictures for the app icon, like the theme (about 60 points more on the longest page).
**Why:** The last setting of Capture was out of sight at 590. At 720 every section shows whole, except Feedback with the Mac's own sounds (919) and an open licence.
**Trade-offs:** Sections with few settings leave more empty space at the bottom.
**Revisit if:** A section grows past 720 points, or the window gets a layout that uses more width.

---

## 2026-12-25 — The model can be deleted from Settings; "Download again" goes
**Chosen:** User decision: Settings > OCR model has "Delete…" with a question in place, and "Download" when there is no model. The command refuses while a capture or a download runs, stops the engine and waits for it, renames each version before deleting it (Windows refuses the rename while a file is open, and the model then stays whole), and removes what paused downloads left. Models placed by hand are never deleted: the button does not show for them.
**Alternatives:** "Show in Finder" and deleting by hand, as before. Keep "Download again" beside "Delete…".
**Why:** The model takes 1.1 GB and stays on the disk when a Mac app goes to the trash. "Download again" only served to repair a damaged file (the download is already checked by SHA-256) or to fetch a newer model, and deleting then downloading does both.
**Trade-offs:** Nothing in the app says that a newer model exists; before, "Download again" fetched it without saying so either.
**Revisit if:** BDRC publishes a second model version: the app should then notice it and offer it.

---

## 2026-12-25 — The guide shows the automatic installs
**Chosen:** User decision: the guide's last step has a second switch, "Install updates automatically", already on as it is in the settings of a new install.
**Alternatives:** A step of its own (the guide has six on the Mac already); leave it to Settings.
**Why:** The app replaces and restarts itself without asking: the user should learn it from the app, and be able to refuse, before it happens.
**Trade-offs:** One more thing to read on the last step. Turned off there, the app still checks for updates and asks before installing.
**Revisit if:** Users turn it off by mistake and stay on old versions.

---

## 2026-12-26 — An answer that cannot be true is checked, and read again
**Chosen:** `read_image` (`reading.rs`, used by the app and the command line) doubts an answer with more lines than the image's ink, the same sign eight times in a row, or the same words twice and nothing else. It then erases the letters that touch the sides, up to a whole line height wide, and reads again. The second answer is kept only when it raises no doubt itself; otherwise the first stays, without its lines of mere signs. Ink lines are counted without the bands that only hold vowel signs (`text_lines`), so that a repeated line is recognised in short selections too.
**Alternatives:** A higher limit for the pieces erased before the first reading: a narrow letter that is whole (0.4 line) is no wider than the pieces that cause loops (0.26 to 0.45 line), and earlier measures showed whole letters lost. Cutting the answer down to the number of ink lines: two lines that touch count as one, and a true line would go.
**Why:** Jérémy's capture of two syllables, cut in the next letter, gave 181 characters of signs. On the guide's page, 15 of 740 selections cut in that letter looped; all 15 now give the right two syllables.
**Trade-offs:** A doubtful answer costs a second reading. A cut letter may still be misread as another letter: only impossible answers are caught.
**Revisit if:** The model is trained on tight crops, or true texts often raise a doubt (`reread` in the command line's JSON tells).

---

## 2026-12-26 — The reading pill follows the cursor
**Chosen:** User decision: "Reading the text…" stays beside the cursor as the mouse moves, instead of staying where the selection ended (amends 2026-12-12). My calls: it appears where the cursor is at that moment; a timer reads the mouse about 60 times a second, only while the pill is shown; on Windows the pill keeps the size it had on the first monitor when the cursor goes to one with another scale.
**Alternatives:** A pill to drag or close (it would take clicks meant for the app below, and it is gone in seconds); a fixed corner of the screen (far from the eyes, and it covers something there too).
**Why:** The pill floats over the page being read, lets clicks through and so could not be moved away. Following the mouse, it can be: moving the mouse uncovers what is below.
**Trade-offs:** Something moves with the mouse while it reads. Nothing changes under Wayland, where the sign is a notification. The wrong size on a second monitor lasts for one reading.
**Revisit if:** Users find the moving pill distracting.

---

## 2026-12-26 — Straight to main, without pull requests
**Chosen:** User decision: finished work is merged into `main` directly, until other people start to contribute. CI runs on every push to `main`; a release is tagged only on a commit it has passed.
**Alternatives:** A pull request for each change, as until now.
**Why:** One person decides and nobody else reviews: the pull request adds a step and no second look.
**Trade-offs:** CI runs after the merge, so `main` can be broken on Windows or Linux until the next push.
**Revisit if:** Someone else contributes, or the repository moves to BDRC.

---

## 2026-12-26 — On the Mac, notifications go through the newer interface only
**Chosen:** `notification_access.rs` sends notifications through `UNUserNotificationCenter`, the interface that asks for the permission; Tauri's plugin stays for Windows and Linux. A refusal or a failure is written to the app log. Corrects a trade-off of 2026-12-25 ("both share one permission").
**Alternatives:** Keep the plugin and drop the guide's question (the guide could no longer tell the answer, and Macs that were already asked would stay silent).
**Why:** The plugin sends through the older `NSUserNotification`. Once an app has used the newer interface, macOS refuses the older one without an error ("You can't mix modern clients with legacy clients", in the system log only). Every Mac that went through the guide's notification step lost its notifications. Found by Jérémy on the installed 0.5.1.
**Trade-offs:** A second path to keep, on macOS alone. Outside an app bundle (`cargo run`) nothing is shown.
**Revisit if:** Tauri's plugin moves to `UNUserNotificationCenter`.

---

## 2026-12-26 — The website: a page to try the gesture on, in `site/`
**Chosen:** One static page in `site/`, published by a workflow with GitHub Pages. Its centre is a Tibetan page to drag over, whose text then appears below. The page knows its text and says so: no OCR runs in the browser. Fonts are served from the site. The README is for users; building, the command line and Linux have their own files in `docs/`.
**Alternatives:** `docs/` as the Pages folder, as in Scribello and Mic Light (it would publish the specs and plans too). A video of the app (heavy, and nobody can touch it). The model in the browser (a gigabyte). Google Fonts (a third party, on a page about privacy).
**Why:** The gesture is the whole product: doing it once explains more than a paragraph.
**Trade-offs:** The Tibetan font must be rebuilt when the page's Tibetan text changes (`scripts/make-site-font.sh`). The address changes when the repository moves to BDRC: `canonical`, `og:url`, `og:image`, the links and the release lookup.
**Revisit if:** The repository moves, or BDRC wants the page on its own domain.

---

## 2026-12-26 — MIT licence for the app
**Chosen:** User decision: the app's own code is under the MIT licence (`LICENSE`).
**Alternatives:** Apache-2.0, as the model. No licence, which leaves a public repository that nobody may reuse.
**Why:** Short, compatible with everything the app ships (llama.cpp is MIT, the model Apache-2.0), and used by Jérémy's other apps.
**Trade-offs:** No patent clause. The model, fonts and sounds keep their own licences, listed in the README.
**Revisit if:** BDRC asks for another licence when the repository moves.

---

## 2026-12-26 — The website counts its visits with Umami
**Chosen:** User decision: Jérémy's own Umami (`analytics.frerejeremy.me`), page views only, without cookies. The footer says so. The app itself still sends no statistics.
**Alternatives:** No count at all; GitHub's traffic page (14 days, repository only).
**Why:** To know whether people find the page.
**Trade-offs:** One script from another server on a page about privacy, hence the sentence in the footer.
**Revisit if:** The page moves to a BDRC domain: `data-domains` must follow.

---
