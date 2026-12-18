# Linux Port Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The tray app on Linux x86_64 (GNOME and KDE, Wayland and X11): shortcut → region selection → Tibetan text on the clipboard, a reading sign, feedback sounds, a GNOME skin, and AppImage and .deb bundles built and released by CI next to the Mac and Windows ones.

**Architecture:** Linux code follows the existing per-OS module pattern (`capture/linux.rs`, `pill/linux.rs`, `#[cfg(target_os = "linux")]` branches beside the macOS and Windows ones). Desktop services go through xdg-desktop-portal (`ashpd`): Screenshot for the selection, GlobalShortcuts for the shortcut under Wayland, with command-line tools and a "bind this command yourself" fallback where a portal is missing. The engine ships one `llama-server` plus ggml's per-CPU backend libraries, as on Windows, found through the server's working directory.

**Tech Stack:** Rust 2024, Tauri 2.13 (webkit2gtk-4.1, GTK 3 through `gtk` 0.19 already in the lock file), `ashpd` (latest 0.12+/0.13 that builds on zbus 5, `tokio` feature), pango/cairo through gtk-rs for the X11 pill, `tauri-action@v1`, Intel SDE for the CPU-variant check.

**Spec:** `.claude/phases/PHASE-03-active.md` (Linux tasks and acceptance criteria) and `DECISIONS.md` (2026-12-13: Wayland reading sign; per-CPU mmproj; Windows CPU backends). Design of the GNOME skin: canvas https://claude.ai/artifact/1mhV2nZEQV9xjS2U9HoAeJ, `project/Linux.dc.html` (artboard E).

## Global Constraints

- Work on a new branch `feature/linux-port` cut from `feature/windows-build`. Push only with `git push origin feature/linux-port:feature/linux-port` (push.default=tracking trap); pushing this branch for CI is allowed, tags and releases need Jérémy's go.
- Code, comments, logs, UI strings and docs in English. User-visible strings live in `ui/locales/en.json`; a Linux wording is a `key#linux` entry (see `locale.rs::for_os`).
- Conventional Commits ending with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. TDD for logic; test names `should_<behaviour>_when_<condition>`.
- A cancelled selection, a capture without Tibetan or an engine failure leaves the clipboard untouched.
- The model stays private: no model caching in Actions; downloads use `HF_TOKEN`.
- Linux builds run on `ubuntu-22.04` (glibc 2.35, webkit2gtk-4.1), so the bundles start on Ubuntu 22.04+, Debian 12+, Fedora 38+.
- Build deps for CI and local containers: `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev patchelf build-essential cmake`.
- Light theme only for every window.
- Local Linux checks: `docker run --rm -v "$PWD":/src -w /src rust:1-bookworm bash -c 'apt-get update -qq && apt-get install -y -qq <deps> && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace'` (arm64 natively; enough for cfg and logic). The x86_64-only parts (SDE, bundles) are checked in CI.
- Jérémy tests on an Ubuntu x86_64 VM in UTM (emulated: slow OCR); each test build he gets comes with a short French LISEZMOI in `~/Downloads/tibetan-screen-ocr-linux-test/`.

## Review Focus

1. GNOME's portal saves every interactive screenshot as a file in `~/Pictures/Screenshots`, the same annoyance Jérémy rejected with the Snipping Tool: the app deletes the file the portal returned once it has read it (Task 2).
2. Cancelling the portal's selection (Escape, close button) is a cancel, not an error: no notification, clipboard untouched (Task 2).
3. Neither the portal nor any screenshot tool is available: the notification names what to install (`xdg-desktop-portal-gnome`/`-kde`, or `gnome-screenshot`, `spectacle`, `maim`) rather than a D-Bus error (Tasks 1, 2).
4. GNOME 46 (Ubuntu 24.04) has no GlobalShortcuts portal: the first-run window and Settings show the exact command to bind in Keyboard settings, with the AppImage's own path when run from one (Task 3).
5. "Start at login" from an AppImage must point at the `.AppImage` file (`$APPIMAGE`), not the temporary mount it runs from (Task 9).

---

### Task 1: Linux compiles, is checked in CI, and captures with a screenshot tool

**Files:**
- Create: `src-tauri/src/capture/linux.rs`
- Modify: `src-tauri/src/capture.rs`, `src-tauri/src/open.rs` (only if it does not build), `.github/workflows/ci.yml`, `ui/locales/en.json`

**Interfaces:**
- Produces: `capture::capture_region() -> Result<Option<Vec<u8>>, String>` (same contract as macOS/Windows: `Ok(None)` = cancelled), `has_screen_recording() -> bool` (true), `request_screen_recording()` (no-op) on Linux.
- Produces in `capture/linux.rs`: `pub(crate) fn tool_commands(out: &Path) -> Vec<(&'static str, Vec<OsString>)>` in try order `gnome-screenshot -a -f <out>`, `spectacle -r -b -n -o <out>`, `maim -s <out>`; `pub(crate) fn capture_with_tools(out: &Path, exists: impl Fn(&str) -> bool, run: impl FnMut(&str, &[OsString]) -> std::io::Result<ExitStatus>) -> Result<Option<Vec<u8>>, String>`.

- [ ] **Step 1: Write failing tests** in `capture/linux.rs`: `should_try_gnome_then_spectacle_then_maim_when_listing_tools` (program names in that order, `<out>` last argument of each); `should_use_the_first_installed_tool_when_several_are_missing` (only `maim` exists → `maim` runs); `should_report_cancel_when_the_tool_leaves_no_file` (exit 0 or 1, empty/missing file → `Ok(None)`); `should_name_the_tools_to_install_when_none_exists` (error text equals `t("error.no_screenshot_tool")`).
- [ ] **Step 2: Run** `cargo test -p tibetan-screen-ocr capture::linux` in the Linux container. Expected: FAIL (module missing).
- [ ] **Step 3: Implement** `capture/linux.rs` and the Linux re-exports in `capture.rs` (module doc gains a Linux line). `capture_region` writes to a `tempfile` path, like `macos.rs`. Add `"error.no_screenshot_tool": "No screenshot tool was found. Install xdg-desktop-portal-gnome (GNOME) or xdg-desktop-portal-kde (KDE), or one of gnome-screenshot, spectacle or maim."`. Fix any other module that does not build on Linux with the smallest `cfg` change; `pill::while_reading` keeps its no-op Linux branch until Task 5.
- [ ] **Step 4: Add a `linux` job to `ci.yml`** on `ubuntu-22.04`: checkout, rust (clippy), rust-cache, node 22 + `npm ci && npm run build:ui`, the apt deps above, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. It skips the server build like the Windows job does.
- [ ] **Step 5: Run** the container check (Global Constraints). Expected: clippy clean, tests pass.
- [ ] **Step 6: Commit** `feat(linux): capture with the desktop's screenshot tool` (the CI job may go in a separate `ci(linux): …` commit). Push; the `linux` job must be green.

### Task 2: Capture through the Screenshot portal first

**Files:**
- Modify: `src-tauri/src/capture/linux.rs`, `src-tauri/Cargo.toml` (`[target.'cfg(target_os = "linux")'.dependencies] ashpd = { version = "…", default-features = false, features = ["tokio"] }`)

**Interfaces:**
- Consumes: `capture_with_tools` (Task 1).
- Produces: `pub(crate) fn file_path_from_uri(uri: &str) -> Option<PathBuf>` (only `file://`, percent-decoded); `enum PortalOutcome { Image(Vec<u8>), Cancelled, Unavailable }`; `capture_region` = portal, then tools only on `Unavailable`.

- [ ] **Step 1: Write failing tests:** `should_decode_spaces_when_the_uri_is_percent_encoded` (`file:///home/a/Pictures/Screenshot%20from%202026.png` → `/home/a/Pictures/Screenshot from 2026.png`); `should_refuse_when_the_uri_is_not_a_file` (`https://x/y.png` → `None`); `should_fall_back_to_tools_only_when_the_portal_is_unavailable` (a fake portal returning `Cancelled` must not run any tool; `Unavailable` runs them). Make the portal call injectable for that test (`capture_with(portal: impl FnOnce() -> PortalOutcome, tools: impl FnOnce() -> Result<Option<Vec<u8>>, String>)`).
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement** the portal request with `ashpd::desktop::screenshot::Screenshot::request().interactive(true).modal(true)` run on `tauri::async_runtime::block_on` (the capture runs on its own thread already). Map ashpd's `Response(Cancelled)` → `Cancelled`; a missing service/interface (zbus `ServiceUnknown`, `UnknownInterface`, `UnknownMethod`, `PortalNotFound`) → `Unavailable`; any other error → `Err` with the detail. Read the returned file, then **delete it** (Review Focus 1) and log `capture: portal file removed`.
- [ ] **Step 4: Run** tests in the container. Expected: PASS; clippy clean.
- [ ] **Step 5: Commit** `feat(linux): select the region through the Screenshot portal`.

### Task 3: The capture shortcut on Linux

**Files:**
- Create: `src-tauri/src/shortcut_linux.rs` (module `shortcut_linux`, `#[cfg(target_os = "linux")]`)
- Modify: `src-tauri/src/app.rs` (registration at setup and on change), `src-tauri/src/commands.rs`, `ui/src/settings.ts`, `ui/settings.html`, `ui/src/first-run.ts`, `ui/first-run.html`, `ui/locales/en.json`

**Interfaces:**
- Produces: `pub enum Session { X11, Wayland }`, `pub fn session_from_env(get: impl Fn(&str) -> Option<String>) -> Session` (`XDG_SESSION_TYPE=wayland` or a non-empty `WAYLAND_DISPLAY` → Wayland); `pub fn portal_trigger(accelerator: &str) -> String` (Tauri accelerator → XDG shortcut string); `pub fn capture_command() -> String` (`$APPIMAGE --capture` when `APPIMAGE` is set, else `tibetan-screen-ocr --capture`).
- Produces a Tauri command `shortcut_support() -> &'static str` returning `"app"` (macOS, Windows, Linux X11: the in-app recorder), `"portal"` (Wayland with GlobalShortcuts: the system dialog picks the keys) or `"system"` (Wayland without it: the user binds `capture_command()`), plus `capture_command() -> String`.

- [ ] **Step 1: Write failing tests:** `should_detect_wayland_when_session_type_says_so`; `should_detect_wayland_when_only_wayland_display_is_set`; `should_detect_x11_when_neither_is_set`; `should_convert_the_default_shortcut_when_asking_the_portal` (`CommandOrControl+Alt+Shift+T` → `CTRL+ALT+SHIFT+t`; `Super+Shift+O` → `LOGO+SHIFT+o`); `should_name_the_appimage_when_capture_runs_from_one`.
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement.** X11 keeps `tauri-plugin-global-shortcut`. Wayland: open a GlobalShortcuts session (`ashpd::desktop::global_shortcuts`), bind one shortcut id `capture` with description `t("settings.shortcut")` and `preferred_trigger(portal_trigger(&settings.shortcut))`, and spawn a task that calls `app::start_capture` on each `Activated` for `capture`. If the portal is missing, support is `"system"` and nothing is registered. Settings: for `"portal"` the recorder is replaced by the trigger the portal reports (read-only) and the new hint `settings.shortcut_portal_hint` ("Your desktop asks which keys to use the first time; change them in its keyboard settings.") and `settings.shortcut_system_hint` ("Your desktop does not let apps register shortcuts. In its keyboard settings, add a custom shortcut that runs:") (new key `settings.shortcut_system_hint`), followed by the command in a selectable `<code>`. First run shows the same system hint in its ready line when support is `"system"`.
- [ ] **Step 4: Run** tests and the container check. Expected: PASS, clippy clean; the macOS and Windows Settings unchanged (`shortcut_support` returns `"app"` there).
- [ ] **Step 5: Commit** `feat(linux): register the capture shortcut through the portal under Wayland`.

### Task 4: Launching the app again opens Settings

**Files:**
- Modify: `src-tauri/src/app.rs` (`handle_args` and the single-instance callback)

**Interfaces:**
- Produces: `pub enum LaunchAction { Capture, OpenSettings, Nothing }`, `pub fn later_launch_action(args: &[String]) -> LaunchAction` (for a second launch: `--capture` → `Capture`, no app argument → `OpenSettings`). The first launch keeps today's behaviour (no Settings window).

- [ ] **Step 1: Write failing tests:** `should_open_settings_when_the_app_is_launched_again_without_arguments` (`["/usr/bin/tibetan-screen-ocr"]` → `OpenSettings`); `should_capture_when_launched_again_with_capture` ; `should_ignore_debug_flags_when_deciding` (`--preview-pill` → `Nothing`).
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement** and call it from the single-instance callback only. This is the way into Settings on a GNOME without the AppIndicator extension (no tray icon), and harmless on macOS and Windows.
- [ ] **Step 4: Run** tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): open Settings when the app is launched again`.

### Task 5: The reading sign on Linux

**Files:**
- Create: `src-tauri/src/pill/linux.rs`
- Modify: `src-tauri/src/pill.rs` (Linux branch of `while_reading`, module list, `dead_code` cfgs), `src-tauri/Cargo.toml` (Linux: `gtk = "0.19"`, already in the lock file; add only the features needed), `ui/locales/en.json`

**Interfaces:**
- Consumes: `pill::raster` (`palette`, `fill`, `spinner`, `finish`, `SHADOW_BLUR`, `SHADOW_DROP`), `pill::place_top_down`, `pill::after`, `shortcut_linux::session_from_env` (Task 3), `app::notify`.
- Produces: `pill::linux::{cursor_location() -> (f64, f64), show(cursor, &str), hide()}` (X11 only), and the decision `pub fn reading_sign(session: Session) -> Sign` with `enum Sign { Pill, Notification }`.

- [ ] **Step 1: Write failing tests:** `should_use_the_pill_when_the_session_is_x11`; `should_use_a_notification_when_the_session_is_wayland`.
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement.** Wayland: after `SHOW_AFTER`, `notify(app, t("pill.reading"))`; hiding does nothing (DECISIONS.md 2026-12-13). X11: on the main thread (`run_on_main_thread`), a `gtk::Window` of type `Popup`, RGBA visual, app-paintable, `set_accept_focus(false)`, keep-above, input shape empty (click-through); size and placement as `pill/windows.rs` (HEIGHT 34, PADDING 14, SPINNER 16, SPACING 8, margin `ceil((blur + drop) * scale)`, `place_top_down` over the monitors' work areas, scale from the monitor's scale factor); draw the raster buffer into a cairo `ImageSurface` (`Format::ARgb32` is premultiplied BGRA on little-endian, the buffer `raster::finish` produces), the text with pango (`Cantarell`, falling back to `sans-serif`, 13 px × scale) before `finish`; redraw every 80 ms with `glib::timeout_add_local`; light/dark from `gtk::Settings::gtk_application_prefer_dark_theme` or a `-dark` theme name.
- [ ] **Step 4: Run** tests and the container check. Expected: PASS, clippy clean. In debug builds `--preview-pill` shows it (X11 check by Jérémy in the VM with an "Ubuntu on Xorg" session).
- [ ] **Step 5: Commit** `feat(pill): show the reading sign on Linux`.

### Task 6: Feedback sounds on Linux

**Files:**
- Modify: `src-tauri/src/feedback.rs`, `src-tauri/src/custom_sounds.rs` (doc of `IMPORTABLE` only)

**Interfaces:**
- Produces: Linux constants `SYSTEM_SOUNDS_DIR = "/usr/share/sounds/freedesktop/stereo"`, `SYSTEM_EXTENSION = "oga"`, `SCREENSHOT_PATH = "/usr/share/sounds/freedesktop/stereo/camera-shutter.oga"`; `pub(crate) fn player(installed: impl Fn(&str) -> bool) -> Option<&'static str>` picking `pw-play`, then `paplay`, then `aplay`.

- [ ] **Step 1: Write failing tests:** `should_prefer_pipewire_when_every_player_is_installed`; `should_fall_back_to_paplay_when_pipewire_is_missing`; `should_list_freedesktop_sounds_when_the_theme_is_installed` (temp dir with `bell.oga`, `complete.oga`, `notes.txt` → two `system:` sounds, using the existing `roots_in` helper pattern with the Linux extension).
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement** `play_file` for Linux like the macOS one (spawn, reap on a named thread); `aplay` only plays WAV, so skip `.oga` when it is the only player. Custom imports stay WAV-only (`IMPORTABLE`), durations from the WAV header as on Windows. Locale: `settings.custom_sounds_hint#linux` = the Windows wording.
- [ ] **Step 4: Run** tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(linux): play feedback sounds and list the freedesktop sounds`.

### Task 7: The server's API key leaves the command line

**Files:**
- Modify: `crates/ocr-core/src/engine.rs` (`server_args`, `server_command`, the engine struct holding the key), its tests

**Interfaces:**
- Produces: `server_args(cfg, port, api_key_file: &Path) -> Vec<OsString>` emitting `--api-key-file <path>`; the running engine owns the key file (`tempfile::TempPath`, mode 0600 on Unix) for its lifetime, so it is removed when the engine stops.

- [ ] **Step 1: Update the failing tests:** `should_pass_the_key_file_when_starting_the_server` (args contain `--api-key-file` followed by the path, and no `--api-key`); `should_not_put_the_key_on_the_command_line_when_starting_the_server` (no argument equals the key); on Unix, `should_make_the_key_file_private_when_writing_it` (mode `0o600`).
- [ ] **Step 2: Run** `cargo test -p ocr-core engine`. Expected: FAIL.
- [ ] **Step 3: Implement** for every OS (one code path; macOS `ps` shows arguments too). The pinned llama.cpp supports `--api-key-file` (`common/arg.cpp`).
- [ ] **Step 4: Run** the workspace tests on the Mac and the bench smoke (`bench/run.sh` on 10 images is enough) to prove the server still accepts the key. Expected: PASS.
- [ ] **Step 5: Commit** `fix(engine): pass the server's API key in a private file`.

### Task 8: A portable llama-server for Linux and a Linux test build

**Files:**
- Modify: `scripts/build-llama-server.sh` (a `x86_64-unknown-linux-gnu` case), `crates/ocr-core/src/engine.rs` (`EngineConfig::backend_dir: Option<PathBuf>`, used as the server's working directory), `src-tauri/src/app.rs` (sets it to the resource dir on Linux)
- Create: `src-tauri/tauri.linux.conf.json`, `scripts/check-linux-server.sh`, `.github/workflows/linux-test-build.yml`

**Interfaces:**
- Produces: `src-tauri/binaries/llama-server-x86_64-unknown-linux-gnu` plus `src-tauri/binaries/libggml*.so` (the CPU variants), bundled as resources at the resource dir root; ggml finds them through the working directory (`ggml-backend-reg.cpp` searches the executable's dir, then the cwd).

- [ ] **Step 1: Write the failing test** `should_start_the_server_in_the_backend_dir_when_one_is_set` (the built `Command`'s `get_current_dir()` equals it; unset → `None`).
- [ ] **Step 2: Run** it. Expected: FAIL. **Step 3:** implement it.
- [ ] **Step 4: Build script:** Linux uses the Windows flags (`-DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON -DGGML_OPENMP=OFF -DGGML_NATIVE=OFF`, no CUDA/Vulkan), `-DCMAKE_BUILD_RPATH='$ORIGIN'`, copies `libggml*.so` (and `libllama.so`/`libmtmd.so` if shared) next to the sidecar; `ldd` of the server must list nothing outside the system and those files.
- [ ] **Step 5: `tauri.linux.conf.json`:** `bundle.targets: ["appimage", "deb"]`, `bundle.resources: { "binaries/*.so": "" }`, `bundle.linux.deb.depends: ["libayatana-appindicator3-1", "libwebkit2gtk-4.1-0", "libgtk-3-0"]`.
- [ ] **Step 6: `check-linux-server.sh`** mirrors `check-windows-server.ps1`: tiny model, server starts and answers natively, then under Intel SDE `-snb` and `-nhm` (Linux SDE tarball, same version 10.13.1); exits non-zero on any failure.
- [ ] **Step 7: `linux-test-build.yml`** (push to `feature/linux-port`, manual dispatch), `ubuntu-22.04`: deps, build server, `check-linux-server.sh`, `npx tauri build --ci --config '{"bundle":{"createUpdaterArtifacts":false}}'`, install the .deb in the runner and check the app is still running 20 s later under `xvfb-run` (like the Windows install check), upload the AppImage and .deb as artifacts.
- [ ] **Step 7b: CPU bench on Linux:** add `{"runner":"ubuntu-22.04","triple":"x86_64-unknown-linux-gnu"}` and a `linux` choice to `bench-cpu.yml` (same apt deps step, guarded by `runner.os == 'Linux'`); dispatch it once: the gate must pass.
- [ ] **Step 8: Run** CI. Expected: both workflows green. **Step 9: Commit** in two commits: `feat(engine): start the server where its CPU backends are` and `ci(linux): build and check a Linux test bundle`.
- [ ] **Step 10:** Download the artifacts into `~/Downloads/tibetan-screen-ocr-linux-test/` with a French `LISEZMOI.txt` (VM setup: Ubuntu 24.04 desktop amd64 in UTM emulation, install the .deb, the GNOME AppIndicator extension is preinstalled on Ubuntu; what to try: Wayland session, then "Ubuntu on Xorg"; where the logs are). Ask Jérémy to test.

### Task 9: Linux in the release

**Files:**
- Modify: `.github/workflows/release.yml`, `src-tauri/src/app.rs` (autostart path)

**Interfaces:**
- Consumes: Task 8's build steps and scripts.

- [ ] **Step 1: Write the failing test** `should_start_the_appimage_at_login_when_running_from_one` for `fn login_item_path(appimage: Option<&str>, exe: &Path) -> PathBuf` (Review Focus 5); wire it into `tauri_plugin_autostart` (its `.app_name`/args builder, or the Linux `.desktop` `Exec` through `MacosLauncher`-independent options; check the plugin's Linux backend for the override).
- [ ] **Step 2–3:** run (FAIL), implement, run (PASS).
- [ ] **Step 4: Release job `linux`** with `needs: [release, windows]` (serialises `latest.json` writes after the Windows job), `ubuntu-22.04`, same cache keys pattern, `check-linux-server.sh`, `tauri-action@v1` with the updater secrets, `releaseId: ${{ needs.release.outputs.release-id }}`; then the feed check requires `linux-x86_64` in `latest.json` besides the three existing platforms (the updater serves the AppImage; the .deb is a download only).
- [ ] **Step 5: Commit** `ci(release): build and publish the Linux bundles`. No tag: the first release with Linux waits for Jérémy's go.

### Task 10: The GNOME skin

**Files:**
- Modify: `ui/style.css` (an `.os-linux` block after the Windows one), `ui/locales/en.json` if artboard E words anything differently

**Interfaces:**
- Consumes: the `os-linux` root class `i18n.ts` already sets.

- [ ] **Step 1:** Read `project/Linux.dc.html` from the canvas (artboard E) with the artifacts tools.
- [ ] **Step 2:** Write the skin: Cantarell/`system-ui`, Adwaita light palette, the sections as a view switcher in the header area and boxed lists (rounded 12 px cards with separators), Adwaita switches and buttons. Same markup as macOS and Windows; nothing in `settings.ts` changes unless the view switcher needs a class.
- [ ] **Step 3: Verify** with Playwright and a mocked `__TAURI__` (a Linux user agent: `X11; Linux x86_64`), all five panes plus the first-run window, screenshots kept in `~/Library/Caches/claude-playwright` and deleted after; the macOS and Windows renders unchanged.
- [ ] **Step 4: Commit** `feat(ui): give the windows a GNOME look on Linux`.

### Task 11: Docs and phase

**Files:**
- Modify: `README.md` (Linux install: .deb or AppImage; tray needs AppIndicator support on GNOME; Wayland shortcut behaviour; screenshot tools for desktops without a portal), `.claude/phases/PHASE-03-active.md` (tick the Linux tasks done, log what Jérémy's VM test showed), `DECISIONS.md` (the portal-first capture and the deleted portal file, the API key file, `ubuntu-22.04` as the build floor)

- [ ] **Step 1:** Write them. **Step 2:** Commit `docs(linux): document the Linux install and decisions`.
