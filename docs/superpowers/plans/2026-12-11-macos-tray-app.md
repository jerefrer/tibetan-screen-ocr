# macOS Tray App and Release Pipeline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the Phase 1 CLI into a signed, notarised, self-updating macOS (Apple Silicon) tray app: shortcut → native region selector → Tibetan text on the clipboard, engine stopped when idle, first-run model download, released by CI to GitHub Releases.

**Architecture:** `crates/ocr-core` gains the engine-independent logic (encoder strips, a supervisor over a backend trait, the model manager), all unit-tested without `llama-server`. `src-tauri` becomes a Tauri 2 app whose `main` dispatches `ocr` to the existing CLI and everything else to the tray app; the capture flow is a pure function over injected capture/OCR/clipboard/notify closures so its clipboard guarantees are unit-tested. Three plain-TypeScript windows (settings, first run, about) talk to Rust commands. A tag-triggered GitHub Actions workflow builds the patched server and the signed bundle; the Tauri updater reads `latest.json` from GitHub Releases.

**Tech Stack:** Rust 2024 (workspace), Tauri 2.13 (`tray-icon`, `image-png`), plugins single-instance 2.5, global-shortcut 2.4, clipboard-manager 2.5, notification 2.8, autostart 2.7, updater 2.14; `core-graphics` 0.25 (Screen Recording preflight); `sha2` 0.10; esbuild + TypeScript for the UI; `tauri-apps/tauri-action@v1`.

**Spec:** `docs/superpowers/specs/2026-12-11-screen-ocr-tool-design.md` (§2 goals, §4 anti-goals, §7.2–7.10). Phase file: `.claude/phases/PHASE-02-active.md`. Tauri API notes gathered for this plan are summarised inline where a step depends on them.

## Global Constraints

- Code, comments, logs, UI strings and docs in English. Every user-visible string lives in `ui/locales/en.json` (Rust and UI both read it).
- Conventional Commits; each commit ends with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never push, tag or publish a release without Jérémy's explicit go.
- TDD for every piece of logic (test fails first, then passes). Test names: `should_<behaviour>_when_<condition>`.
- Nothing leaves the machine except the model download and the update check, and both can be disabled (§4, §7.10).
- A cancelled selection, a capture without Tibetan, or an engine failure leaves the clipboard untouched (§4).
- The server binds 127.0.0.1 with a per-launch API key (unchanged from Phase 1).
- G8: app id, display name, model manifest URL, update URL, updater public key and signing identity live in `src-tauri/tauri.conf.json` only.
- App identifier `me.frerejeremy.tibetan-screen-ocr`; product name `Tibetan Screen OCR`; binary `tibetan-screen-ocr`.
- Default shortcut macOS `CommandOrControl+Alt+Shift+T` (⌥⇧⌘T). Idle timeout choices 1 / 5 / 10 / 30 min / never, default 10 min.
- Model files and the server log stay where the CLI already puts them (`dirs::data_dir()/tibetan-screen-ocr/models`, `dirs::cache_dir()/tibetan-screen-ocr/`), so the CLI and the app share one model.
- Default model manifest URL: `https://huggingface.co/frerejeremy/tibetan-ocr-GGUF/resolve/main/manifest.json` (published in Phase 4; until then override with `TSO_MODEL_MANIFEST_URL`).
- Update endpoint: `https://github.com/jerefrer/tibetan-screen-ocr/releases/latest/download/latest.json`.
- The bench gate (`bench/run.sh`) must pass after any change to preprocessing or the server build.
- Live tests and anything touching Metal, the keychain, `codesign`, `notarytool` or `~/Applications` run outside the sandbox.

## Review Focus

1. **A whole dense page selected** (above the encoder limit even after cropping): every line comes out, in order, with no line duplicated or cut at a strip boundary. → Task 2 test `should_cut_bands_only_in_gaps_when_page_exceeds_limit`.
2. **The app is force-quit or crashes while the engine is loaded:** `llama-server` exits within a few seconds instead of holding ~2 GB. → Task 1 live test `should_exit_server_when_parent_is_killed`.
3. **The download is interrupted** (laptop sleeps, network drops, user pauses) and resumed later: it continues from the partial file, and a corrupted file is never activated. → Task 4 tests `should_resume_from_partial_file_when_server_supports_range` and `should_keep_previous_model_when_hash_mismatches`.
4. **Settings file missing, from an older version, or corrupt:** the app starts with defaults instead of failing. → Task 6 test `should_fall_back_to_defaults_when_settings_file_is_corrupt`.
5. **A second capture is triggered while one is being read:** it waits, then runs; the two never interleave on the clipboard. → Task 3 test `should_serialize_requests_when_called_from_two_threads`.

---

## File Structure

```
third_party/llama.cpp/llama.cpp-parent-watch.patch    new: server exits when its parent dies (macOS/Linux)
scripts/build-llama-server.sh                         portable flags, second patch
scripts/make-icons.py                                 app + tray icons from one glyph (Pillow)
scripts/make-manifest.py                              manifest.json for a folder of GGUF files
scripts/set-release-secrets.sh                        Jérémy runs it: puts signing secrets in GitHub
crates/ocr-core/src/preprocess.rs                     + split_bands, prepare_bands
crates/ocr-core/src/supervisor.rs                     new: OcrBackend trait, Supervisor
crates/ocr-core/src/models.rs                         new: manifest, resumable download, activation, resolution
crates/ocr-core/src/engine.rs                         + Engine::is_running, rotate_log, parent pid env
crates/ocr-core/src/cli.rs                            uses prepare_bands and models::resolve_model_dir
src-tauri/tauri.conf.json, Info.plist, entitlements.plist, capabilities/ui.json, icons/
src-tauri/build.rs
src-tauri/src/main.rs                                 dispatch: `ocr` → CLI, else app::run
src-tauri/src/app.rs                                  Builder, plugins, setup, run-event loop
src-tauri/src/locale.rs                               t(key) over ui/locales/en.json
src-tauri/src/settings.rs                             Settings load/save
src-tauri/src/flow.rs                                 capture flow over injected effects (pure, tested)
src-tauri/src/capture.rs                              macOS screencapture + Screen Recording preflight
src-tauri/src/tray.rs                                 tray icon, menu, state icons
src-tauri/src/commands.rs                             #[tauri::command]s for the windows
src-tauri/src/download.rs                             model download job (pause/resume, progress events)
src-tauri/src/updates.rs                              update check, background download, restart
ui/build.mjs, ui/src/*.ts, ui/*.html, ui/style.css, ui/locales/en.json
package.json, package-lock.json, tsconfig.json
.github/workflows/ci.yml, .github/workflows/release.yml
```

---

### Task 1: Portable server build with parent-death watch

**Files:**
- Create: `third_party/llama.cpp/llama.cpp-parent-watch.patch`
- Modify: `scripts/build-llama-server.sh`, `crates/ocr-core/src/engine.rs` (server_command), `src-tauri/tests/cli.rs`, `DECISIONS.md`

**Interfaces:**
- Produces: env var `TSO_PARENT_PID` set by `server_command` to `std::process::id()`; the patched server exits when its parent changes. `src-tauri/binaries/llama-server-aarch64-apple-darwin` built with `GGML_NATIVE=OFF`.

- [ ] **Step 1: Write the failing unit test** in `engine.rs` tests: `should_pass_parent_pid_when_building_server_command` — `server_command(&cfg(99), 8091, "k")` has env `TSO_PARENT_PID` == `std::process::id().to_string()`.
- [ ] **Step 2: Write the failing live test** `should_exit_server_when_parent_is_killed` in `src-tauri/tests/cli.rs` (ignored, next to `should_stop_server_when_cli_is_terminated`, reusing its helpers): run `env!("CARGO_BIN_EXE_tibetan-screen-ocr") ocr <image>` with the real built server and model, wait until `pgrep -P <cli pid> llama-server` finds the server, `kill -9` the CLI, assert the server pid is gone within 5 s (`kill(pid, 0)` fails).
- [ ] **Step 3: Run both** — `cargo test -p ocr-core should_pass_parent_pid` FAILS; the live test FAILS (server survives).
- [ ] **Step 4: Write the patch** against `tools/server/server.cpp` at the pinned commit: at the start of `main`, when `TSO_PARENT_PID` is set and on a POSIX system, start a detached thread that every 1 s compares `getppid()` with the parsed pid and calls `_exit(0)` when they differ. Guard with `#if !defined(_WIN32)` (Windows gets a job object in Phase 3). Generate it with `git diff` in `build/llama.cpp` after applying the first patch.
- [ ] **Step 5: Update `scripts/build-llama-server.sh`:** apply both patches in order (sequential-image-pos, then parent-watch) and check both in the "already applied" branch; add `-DGGML_NATIVE=OFF` and, for `aarch64-apple-darwin`, `-DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16` (every Apple Silicon chip). After the build, fail if `otool -L` lists anything outside `/usr/lib` and `/System/Library`.
- [ ] **Step 6: Set `TSO_PARENT_PID` in `server_command`** (after the `LLAMA_*` stripping).
- [ ] **Step 7: Rebuild and verify:** `rm -rf build/llama.cpp && scripts/build-llama-server.sh` succeeds; `cargo test -p ocr-core` passes; `cargo test -- --ignored --test-threads=1` passes including the new live test.
- [ ] **Step 8: Bench:** `bench/run.sh` → `GATE PASS`, mean core CER within 0.3 points of 3.92%. Record the figures.
- [ ] **Step 9: Log in `DECISIONS.md`** (portable flags; the parent watch as a second patch and why not `PR_SET_PDEATHSIG`: macOS has none). Commit: `build(server): portable apple silicon build and exit when the parent dies`.

### Task 2: Encoder strips for whole pages

**Files:**
- Modify: `crates/ocr-core/src/preprocess.rs`, `crates/ocr-core/src/cli.rs`, `crates/ocr-core/tests/preprocess_reference.rs`

**Interfaces:**
- Consumes: `prepare`, `line_heights`, `MAX_PIXELS`, `ink_bounds`, `scale_for` (existing).
- Produces: `pub fn split_bands(gray: &GrayImage, scale: f64) -> Vec<(u32, u32)>` (half-open row ranges covering the image) and `pub fn prepare_bands(img: &DynamicImage) -> Vec<(RgbImage, PrepInfo)>` (one entry when the image fits; otherwise one per band, top to bottom). Callers join band texts with `"\n"`.

- [ ] **Step 1: Write the failing tests:**
  - `should_return_one_band_when_image_fits_limit`: a 600×200 image of 3 text lines → `prepare_bands(...).len() == 1` and the image equals `prepare(...)`'s.
  - `should_cut_bands_only_in_gaps_when_page_exceeds_limit`: synthetic 1200×3000 page, 60 ink lines 20 px tall separated by 30 px gaps; `split_bands` ranges are contiguous, cover `0..3000`, every cut row lies in a gap (no ink row on either side of a cut belongs to a line split in two), and each band's `w·h·scale²` ≤ `MAX_PIXELS`.
  - `should_fall_back_to_capped_scale_when_one_line_exceeds_limit`: a single 4000×300 ink block → one band whose output is ≤ `MAX_PIXELS`.
- [ ] **Step 2: Run** `cargo test -p ocr-core bands` → FAIL (functions missing).
- [ ] **Step 3: Implement.** `prepare_bands`: convert/invert/crop to ink as `prepare` does and compute the uncapped scale; if the result fits, return `vec![prepare(img)]`. Otherwise `split_bands` on the cropped gray image with the uncapped scale: walk the ink runs found by the line-height run algorithm, greedily add lines while `width·(band_end−band_start)·scale² ≤ MAX_PIXELS`, cut at the middle of the gap before the line that would overflow; then `prepare` each band crop (it keeps its 16 px margin logic and caps a single oversized band).
- [ ] **Step 4: Switch the CLI** to `prepare_bands`, OCR each band in order, `clean_output` the joined raw text. JSON `prep` reports the first band's info plus `"bands": n`.
- [ ] **Step 5: Run** `cargo test --workspace` (reference test still 120/120) and `bench/run.sh` → GATE PASS with identical figures (no bench image exceeds the limit).
- [ ] **Step 6: Commit** `feat(core): split pages above the encoder limit into line-aligned bands`.

### Task 3: Engine supervisor

**Files:**
- Create: `crates/ocr-core/src/supervisor.rs`
- Modify: `crates/ocr-core/src/lib.rs`, `crates/ocr-core/src/engine.rs`

**Interfaces:**
- Produces:
  ```rust
  pub trait OcrBackend: Send { fn ocr_png(&mut self, png: &[u8]) -> Result<String, EngineError>; fn is_running(&mut self) -> bool; }
  impl OcrBackend for Engine   // Engine::is_running via child.try_wait()
  pub type BackendFactory = Box<dyn Fn() -> Result<Box<dyn OcrBackend>, EngineError> + Send + Sync>;
  #[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum EngineState { Stopped, Loading, Ready, Busy }
  pub struct Supervisor;  // Clone (Arc inside)
  impl Supervisor {
      pub fn new(factory: BackendFactory, idle: Option<Duration>, on_state: Arc<dyn Fn(EngineState) + Send + Sync>) -> Supervisor;
      pub fn with_poll_interval(self, every: Duration) -> Supervisor;   // tests use 20 ms; default 1 s
      pub fn ocr_png(&self, png: &[u8]) -> Result<String, EngineError>;
      pub fn set_idle_timeout(&self, idle: Option<Duration>);
      pub fn stop(&self);
      pub fn state(&self) -> EngineState;
  }
  pub fn rotate_log(path: &Path, max_bytes: u64) -> std::io::Result<()>   // in engine.rs; renames to `<name>.1` when larger
  ```
  `Engine::start` calls `rotate_log(&cfg.log_path, 5 * 1024 * 1024)` and opens the log in append mode.

- [ ] **Step 1: Write the failing tests** with a fake backend (counts starts, calls, live concurrency; can be told to die):
  - `should_start_backend_on_first_request_when_stopped` (1 start, state Ready after).
  - `should_stop_backend_when_idle_timeout_elapses` (idle 100 ms, poll 20 ms; after 400 ms state Stopped and the backend was dropped).
  - `should_never_stop_when_idle_timeout_is_none`.
  - `should_restart_transparently_when_backend_died_between_requests` (2 starts, request succeeds).
  - `should_retry_once_then_fail_when_backend_dies_during_request` (backend dies on every call → `Err`, exactly 2 starts).
  - `should_serialize_requests_when_called_from_two_threads` (max concurrency observed = 1).
  - `should_report_loading_busy_ready_states_in_order` (on_state sequence for a first request: Loading, Busy, Ready).
  - `should_rotate_log_when_larger_than_limit` (engine.rs).
- [ ] **Step 2: Run** `cargo test -p ocr-core supervisor` → FAIL.
- [ ] **Step 3: Implement.** One `Mutex<Inner { backend: Option<Box<dyn OcrBackend>>, last_used: Instant, idle: Option<Duration> }>` held for the whole request; a watcher thread (holding a `Weak`) wakes every poll interval and drops the backend when idle; it exits when the supervisor is dropped. Retry rule: if the call errors and `is_running()` is now false, drop it, start again, retry once.
- [ ] **Step 4: Run** `cargo test -p ocr-core` → PASS; live tests still pass.
- [ ] **Step 5: Commit** `feat(core): engine supervisor with idle stop and one restart`.

### Task 4: Model manager

**Files:**
- Create: `crates/ocr-core/src/models.rs`, `crates/ocr-core/tests/models_download.rs` (with a std `TcpListener` HTTP test server that honours `Range` and can drop the connection after N bytes), `scripts/make-manifest.py`
- Modify: `crates/ocr-core/Cargo.toml` (`sha2 = "0.10"`), `crates/ocr-core/src/cli.rs`, `README.md`

**Interfaces:**
- Produces:
  ```rust
  #[derive(Serialize, Deserialize, Clone, Debug, PartialEq)] pub struct Manifest { pub version: String, pub files: Vec<ManifestFile> }
  #[derive(Serialize, Deserialize, Clone, Debug, PartialEq)] pub struct ManifestFile { pub name: String, pub size: u64, pub sha256: String }
  pub enum ModelError { Http(String), Io(std::io::Error), Hash { name: String }, Cancelled, BadManifest(String) }  // thiserror
  pub const DEFAULT_MANIFEST_URL: &str = "https://huggingface.co/frerejeremy/tibetan-ocr-GGUF/resolve/main/manifest.json";
  pub fn models_root() -> PathBuf;                                   // dirs::data_dir()/tibetan-screen-ocr/models
  pub fn fetch_manifest(url: &str) -> Result<Manifest, ModelError>;
  pub fn file_url(manifest_url: &str, name: &str) -> String;         // sibling of the manifest
  pub fn download(root: &Path, manifest_url: &str, m: &Manifest, cancel: &AtomicBool, progress: &mut dyn FnMut(u64, u64)) -> Result<(), ModelError>;
  pub fn activate(root: &Path, m: &Manifest) -> Result<PathBuf, ModelError>;
  pub fn active_model(root: &Path) -> Option<(String, ModelFiles)>; // version + files
  pub fn resolve_model_dir(root: &Path) -> PathBuf;                  // active version dir, else root (flat layout)
  ```
  Layout: `root/.staging-<version>/<name>.part` while downloading; `root/<version>/` with the files and a copy of `manifest.json` once verified; `root/active.json` = `{"version": "..."}` written via temp file + rename.

- [ ] **Step 1: Write the failing tests:**
  - `should_resolve_file_url_next_to_manifest` (`…/resolve/main/manifest.json` + `a.gguf` → `…/resolve/main/a.gguf`).
  - `should_download_and_verify_files_when_hashes_match` (test server; progress reaches `total`).
  - `should_resume_from_partial_file_when_server_supports_range` (server drops after half; second call sends `Range: bytes=<n>-`, final hash OK, total bytes served < 1.5× size).
  - `should_restart_from_zero_when_server_ignores_range` (server answers 200 to a range request).
  - `should_stop_with_cancelled_and_keep_partial_when_cancel_is_set`.
  - `should_keep_previous_model_when_hash_mismatches` (`Err(Hash)`, `active.json` unchanged, no `root/<version>`).
  - `should_switch_active_version_and_remove_old_one_when_activating` (old managed version dir — one with `manifest.json` — deleted; flat `*.gguf` files in root left alone).
  - `should_resolve_flat_dir_when_no_active_version` (backward compatibility with Phase 1).
- [ ] **Step 2: Run** `cargo test -p ocr-core --test models_download` and unit tests → FAIL.
- [ ] **Step 3: Implement** with `ureq` (same agent settings as the engine but a proxy-respecting agent, 30 s connect timeout, no global timeout) and incremental `sha2::Sha256` (hash the existing `.part` before appending).
- [ ] **Step 4: CLI:** the default model dir becomes `resolve_model_dir(&models_root())`; `--model-dir` and `TSO_MODEL_DIR` unchanged.
- [ ] **Step 5: `scripts/make-manifest.py <dir> <version>`** prints `manifest.json` (name, size, sha256 per `.gguf`, mmproj last). Document in README how to test the first run locally: `python3 -m http.server` in a folder with the GGUF files and the manifest, then `TSO_MODEL_MANIFEST_URL=http://127.0.0.1:8000/manifest.json`.
- [ ] **Step 6: Run** `cargo test --workspace` → PASS. Commit `feat(core): model manifest, resumable verified download and atomic activation`.

### Task 5: Tauri app skeleton, config and tray

**Files:**
- Create: `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/Info.plist`, `src-tauri/entitlements.plist` (empty `<dict/>`), `src-tauri/capabilities/ui.json`, `src-tauri/icons/*` (from `scripts/make-icons.py`), `src-tauri/src/app.rs`, `src-tauri/src/tray.rs`, `src-tauri/src/locale.rs`, `ui/locales/en.json`, `ui/build.mjs`, `ui/about.html` (placeholder until Task 7), `package.json`, `tsconfig.json`
- Modify: `src-tauri/Cargo.toml`, `src-tauri/src/main.rs`, `.gitignore` (`node_modules/`, `ui/dist/`), `src-tauri/tests/cli.rs`

**Interfaces:**
- Produces:
  - `main`: drop args starting with `-psn_`; if `argv[1] == "ocr"` → `ocr_core::cli::run`; else `app::run(args)`.
  - `pub fn run(args: Vec<String>) -> ExitCode` in `app.rs`: single-instance first (its callback calls `app::handle_args(&AppHandle, &[String])`, which triggers a capture for `--capture`), then the other plugins; `ActivationPolicy::Accessory`; `RunEvent::ExitRequested { code: None }` → `prevent_exit()`.
  - `pub fn t(key: &str) -> String` and `pub fn t_with(key: &str, vars: &[(&str, &str)]) -> String` (`{name}` placeholders) in `locale.rs`, reading `include_str!("../../ui/locales/en.json")`; a missing key returns the key.
  - `tray.rs`: `pub fn build(app: &AppHandle) -> tauri::Result<()>`; `pub fn set_state(app: &AppHandle, s: EngineState)` (template icons `tray-stopped`, `tray-busy`, `tray-ready`; Loading and Busy share `tray-busy`); menu ids `capture`, `format-unicode`, `format-wylie`, `keep-lines`, `settings`, `check-updates`, `install-update` (hidden until an update is ready), `open-logs`, `about`, `quit`. Menu labels come from `t()`.
  - `tauri.conf.json` (G8): `productName`, `identifier`, `version` from Cargo, `app.windows: []`, `withGlobalTauri: true`, CSP `default-src 'self'; style-src 'self' 'unsafe-inline'`, `build.frontendDist: "../ui/dist"`, `build.beforeBuildCommand: "npm run build:ui"`, `bundle.targets: ["app","dmg"]`, `createUpdaterArtifacts: true`, `externalBin: ["binaries/llama-server"]`, `bundle.macOS { minimumSystemVersion: "12.0", hardenedRuntime: true, entitlements: "entitlements.plist", signingIdentity: "Developer ID Application: Jeremy Frere (3J4HCZ8V25)" }`, `plugins.updater { pubkey: "" (Task 8), endpoints: [update URL] }`, `plugins.distribution { modelManifestUrl: DEFAULT_MANIFEST_URL }`. Read the last one at runtime from `app.config().plugins.0["distribution"]`; if tauri-build rejects an unknown plugin key, move it to a top-level `src-tauri/distribution.json` and log that deviation in `DECISIONS.md`.
  - Icons: `scripts/make-icons.py` renders ཨ in Jomolhari (OFL) as the app icon (1024 px, then `npx tauri icon`) and three 44 px black-on-transparent tray templates (outline glyph = stopped, glyph with a dot = busy, filled glyph = ready).
  - `package.json` scripts: `build:ui` (`node ui/build.mjs`: esbuild `ui/src/*.ts` → `ui/dist/`, copies `ui/*.html`, `ui/style.css`, `ui/locales/`), `typecheck` (`tsc --noEmit`), `tauri`. Dev deps pinned: `@tauri-apps/cli@2.13`, `esbuild`, `typescript`.

- [ ] **Step 1: Write the failing tests:** in `locale.rs`, `should_return_key_when_translation_missing` and `should_fill_placeholders_when_vars_given`; `should_define_every_key_used_by_rust` (a `const RUST_KEYS: &[&str]` listing every key used in `src-tauri/src`, each present in `en.json`). Extend `src-tauri/tests/cli.rs`: `should_run_ocr_subcommand_without_starting_gui` (the existing CLI tests keep passing through the new `main`).
- [ ] **Step 2: Run** `cargo test -p tibetan-screen-ocr` → FAIL.
- [ ] **Step 3: Implement** the files above. Tray menu actions in this task: `quit` (stops the supervisor, then `app.exit(0)`), `open-logs` (`open` the log folder), `about` (opens the about window); other ids are wired in Tasks 6–8.
- [ ] **Step 4: Verify:** `npm ci && npm run build:ui && cargo test --workspace` PASS; `npx tauri build --debug --bundles app` produces `target/debug/bundle/macos/Tibetan Screen OCR.app` with `Contents/MacOS/llama-server`; launching it shows the tray icon, no Dock icon, and Quit works. Resident memory with the engine stopped (`ps -o rss= -p <pid>`) recorded — target < 60 MB.
- [ ] **Step 5: Commit** (two commits): `chore(app): tauri 2 tray app skeleton with central config` and `chore(app): app and tray icons`.

### Task 6: Settings, capture flow, shortcut and Screen Recording

**Files:**
- Create: `src-tauri/src/settings.rs`, `src-tauri/src/flow.rs`, `src-tauri/src/capture.rs`
- Modify: `src-tauri/src/app.rs`, `src-tauri/src/tray.rs`, `src-tauri/Cargo.toml` (`core-graphics = "0.25"`, `tempfile`), `ui/locales/en.json`

**Interfaces:**
- Consumes: `Supervisor`, `EngineState` (Task 3), `prepare_bands` (Task 2), `resolve_model_dir`, `models_root` (Task 4), `clean_output`, `format_output`, `OutputOptions` (Phase 1).
- Produces:
  ```rust
  // settings.rs — stored as JSON in app_config_dir()/settings.json, serde(default) on every field
  pub struct Settings { pub shortcut: String, pub idle_minutes: Option<u32>, pub wylie: bool, pub join_lines: bool,
                        pub start_at_login: bool, pub check_updates: bool, pub model_manifest_url: Option<String> }
  impl Default for Settings  // "CommandOrControl+Alt+Shift+T", Some(10), false, false, false, true, None
  pub fn load(path: &Path) -> Settings;              // missing/corrupt → default (corrupt file renamed to settings.json.bad)
  pub fn save(path: &Path, s: &Settings) -> std::io::Result<()>;   // temp file + rename
  pub const IDLE_CHOICES: [Option<u32>; 5] = [Some(1), Some(5), Some(10), Some(30), None];

  // flow.rs — pure orchestration, no Tauri types
  pub enum CaptureOutcome { Cancelled, NoText, Copied { preview: String }, Failed { message: String } }
  pub struct Effects<'a> {
      pub capture: &'a mut dyn FnMut() -> Result<Option<Vec<u8>>, String>,   // PNG bytes; None = cancelled
      pub ocr: &'a mut dyn FnMut(&[u8]) -> Result<String, String>,           // raw model text for one band
      pub write_clipboard: &'a mut dyn FnMut(&str) -> Result<(), String>,
  }
  pub fn run_capture(fx: Effects, opts: OutputOptions) -> CaptureOutcome;   // decode PNG → prepare_bands → encode_png → ocr per band → join "\n" → clean_output → format_output → clipboard
  pub fn preview(text: &str) -> String;     // first 40 chars (by char, not byte), "…" when cut, newlines → spaces

  // capture.rs
  pub fn has_screen_recording() -> bool;    // CGPreflightScreenCaptureAccess
  pub fn request_screen_recording();        // CGRequestScreenCaptureAccess
  pub fn capture_region() -> Result<Option<Vec<u8>>, String>;   // `screencapture -i -x <tmp>.png`; missing/empty file → None; temp file always deleted
  ```
  The app wires `run_capture` with `capture_region`, the shared `Supervisor`, and the clipboard plugin, then notifies from the outcome (`Copied` → "Copied: {preview}"; `NoText`, `Failed` → their messages; `Cancelled` → nothing). Captures run on a worker thread; a capture triggered while one runs is ignored with no notification (the shortcut is not queued — my call; the supervisor still serialises OCR).
  Supervisor wiring: factory = `Engine::start(EngineConfig::new(locate_server()?, active model, log_path))`; `on_state` → `tray::set_state`. No active model → the flow is not run; the first-run window opens instead (Task 7).
  Before capture: if `!has_screen_recording()`, call `request_screen_recording()`, notify with the "grant Screen Recording" message and stop.

- [ ] **Step 1: Write the failing tests:**
  - settings: `should_return_defaults_when_file_missing`, `should_fall_back_to_defaults_when_settings_file_is_corrupt`, `should_keep_known_fields_when_file_has_unknown_or_missing_fields`, `should_round_trip_when_saved_and_loaded`.
  - flow (fakes record clipboard writes): `should_not_touch_clipboard_when_capture_cancelled`, `should_not_touch_clipboard_when_no_tibetan_found` (ocr returns `"empty page"`), `should_not_touch_clipboard_when_ocr_fails`, `should_not_touch_clipboard_when_capture_fails`, `should_copy_wylie_when_wylie_option_set`, `should_join_band_texts_in_order_when_page_has_bands` (a tall synthetic PNG producing ≥ 2 bands; fake ocr returns the band index), `should_report_failed_when_clipboard_write_fails`.
  - preview: `should_cut_preview_at_40_chars_without_splitting_a_char` (Tibetan input).
  - capture: `should_return_none_when_capture_file_is_empty` (extract `fn read_capture(path: &Path) -> Result<Option<Vec<u8>>, String>` and test it; it deletes the file).
- [ ] **Step 2: Run** `cargo test -p tibetan-screen-ocr` → FAIL.
- [ ] **Step 3: Implement** the three modules and wire: global shortcut from settings (registration failure → notification naming the shortcut), tray `capture`, `--capture` from argv at launch and from the single-instance callback, format/keep-lines check items (persisted, mirrored from settings), idle timeout from settings applied with `set_idle_timeout`.
- [ ] **Step 4: Run** `cargo test --workspace` → PASS.
- [ ] **Step 5: Manual check** on a debug bundle (`npx tauri build --debug --bundles app`, models in the flat dir): ⌥⇧⌘T → select Tibetan on screen → clipboard holds the text, notification shows the preview; Esc → clipboard unchanged; select an image without Tibetan → "no text" notification, clipboard unchanged; second capture after load ≈ 1 s; after idle 1 min the `llama-server` process is gone; `<app>/Contents/MacOS/tibetan-screen-ocr --capture` from a terminal opens the selector in the running instance. Note: in a debug/ad-hoc build the Screen Recording grant does not survive rebuilds.
- [ ] **Step 6: Commit** (two commits): `feat(app): settings store` and `feat(app): capture to clipboard with shortcut, tray and --capture`.

### Task 7: Windows: first run, settings, about

**Files:**
- Create: `ui/first-run.html`, `ui/settings.html`, `ui/about.html`, `ui/style.css`, `ui/src/i18n.ts`, `ui/src/first-run.ts`, `ui/src/settings.ts`, `ui/src/about.ts`, `src-tauri/src/commands.rs`, `src-tauri/src/download.rs`, `src-tauri/licenses/` (llama.cpp MIT text, model Apache-2.0 + NOTICE text)
- Modify: `src-tauri/src/app.rs`, `ui/locales/en.json`, `src-tauri/capabilities/ui.json`

**Interfaces:**
- Consumes: `Settings`, `load`/`save`, `IDLE_CHOICES` (Task 6); `fetch_manifest`, `download`, `activate`, `active_model`, `models_root` (Task 4); `has_screen_recording`, `request_screen_recording` (Task 6).
- Produces commands (all `Result<_, String>`): `get_settings() -> Settings`, `save_settings(settings: Settings)` (re-registers the shortcut, applies idle timeout, toggles autostart via the plugin, persists; returns an error string if the shortcut cannot be registered and keeps the old one), `model_status() -> ModelStatus { version: Option<String>, bytes: u64, path: String }`, `start_download()`, `pause_download()`, `screen_recording_status() -> bool`, `open_screen_recording_settings()` (`open x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture`), `locale() -> serde_json::Value` (the `en.json` object). Event `download-progress { downloaded: u64, total: u64, state: "running"|"paused"|"verifying"|"done"|"error", message: Option<String> }`.
  `download.rs`: one job at a time on a thread, cancel flag for pause; manifest URL = settings override, else `TSO_MODEL_MANIFEST_URL`, else `plugins.distribution.modelManifestUrl`; on success `activate` and stop the supervisor so the next capture uses the new model.
  Windows are created from Rust with labels `first-run`, `settings`, `about` (`WebviewWindowBuilder`, fixed sizes, not resizable, focused; an open one is focused instead of duplicated). First run opens at launch when `active_model` is `None` and the flat dir has no model.
  UI: plain TS over `window.__TAURI__.core.invoke`/`event.listen`; every string through `i18n.ts` (`t(key)` from the `locale` command); system font stack, light theme only. First run: what the tool does, the ~1.1 GB download with progress bar and pause/resume, the Screen Recording step with a button and live status. Settings (no interface-language selector until a second locale exists — my call): shortcut recorder field, idle timeout select, output format, keep line breaks, start at login, check for updates, model status with re-download. About: version, credits "Yigdzin OCR model by BDRC (Apache-2.0)" and "llama.cpp (MIT)" with their licence texts, link to the repository, statement that it is unofficial.

- [ ] **Step 1: Write the failing tests** (Rust): `should_prefer_settings_manifest_url_over_env_and_config` (`fn manifest_url(settings: &Settings, env: Option<String>, config: &str) -> String` in `download.rs`), `should_reject_unknown_idle_value_when_saving` (`idle_minutes` not in `IDLE_CHOICES` → error), `should_emit_done_after_verifying_when_download_succeeds` (job run against the Task 4 test server with an injected emitter closure).
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** `cargo test --workspace && npm run typecheck` → PASS.
- [ ] **Step 5: Manual check:** with the model folder moved aside and `TSO_MODEL_MANIFEST_URL` pointing to a local `http.server`, launching the debug bundle opens the first-run window; pause/resume works; after "done" a capture works. Settings changes persist across restart; changing the shortcut takes effect immediately.
- [ ] **Step 6: Commit** (two commits): `feat(app): first-run download and settings windows` and `feat(app): about window with credits and licences`.

### Task 8: Auto-update

**Files:**
- Create: `src-tauri/src/updates.rs`
- Modify: `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`), `src-tauri/src/app.rs`, `src-tauri/src/tray.rs`, `ui/locales/en.json`, `DECISIONS.md`

**Interfaces:**
- Produces: `pub fn spawn_checks(app: AppHandle)` (if `settings.check_updates`: first check 30 s after launch, then every 24 h), `pub fn check_now(app: AppHandle, manual: bool)`, `pub fn install_and_restart(app: AppHandle)`. When an update is found it is downloaded in the background (`Update::download`), then the tray shows `install-update` ("Restart to update to {version}") and a notification says so. Manual checks always notify ("up to date" / "update ready" / error); automatic checks only notify when an update is ready. Install: `supervisor.stop()`, `Update::install(bytes)`, `app.restart()`.
- Keys: `npx tauri signer generate --ci -w ~/.tauri/tibetan-screen-ocr.key -p <random 32-char password>`; password saved to `~/.tauri/tibetan-screen-ocr.key.password` (mode 600). The public key goes into `tauri.conf.json`. Never print either private value.

- [ ] **Step 1: Write the failing test** `should_parse_version_label_when_update_found` for `fn install_label(version: &str) -> String` and `should_skip_automatic_checks_when_disabled` for `fn should_schedule(settings: &Settings) -> bool`.
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement**, generate the keys, set the pubkey. **Step 4: Run** `cargo test --workspace` → PASS; `npx tauri build --debug --bundles app` with `TAURI_SIGNING_PRIVATE_KEY`/`_PASSWORD` exported produces `*.app.tar.gz` and `.sig`.
- [ ] **Step 5: Tell Jérémy** to back up `~/.tauri/tibetan-screen-ocr.key` and its password in his password manager (losing it means existing installs can never update), and log the key custody in `DECISIONS.md` (BDRC hand-over includes this key or a final release that switches keys).
- [ ] **Step 6: Commit** `feat(app): background update checks and restart to update`.

### Task 9: CI and release workflows

**Files:**
- Create: `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `scripts/set-release-secrets.sh`
- Modify: `README.md` (Building the app, Releasing), `DECISIONS.md`

**Interfaces:**
- `ci.yml` (push to main, pull requests; `macos-latest`): checkout, Rust stable + `rust-cache`, Node 22 + `npm ci`, `npm run build:ui`, `npm run typecheck`, create an empty placeholder `src-tauri/binaries/llama-server-aarch64-apple-darwin` (tauri-build requires the file), `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `python3 -m unittest bench/test_score.py`.
- `release.yml` (tags `v*`; `macos-latest`, `permissions: contents: write`): check the tag equals `v` + the version in `src-tauri/Cargo.toml`; cache `build/llama.cpp` keyed on the hash of `third_party/llama.cpp/*` and `scripts/build-llama-server.sh`; `scripts/build-llama-server.sh aarch64-apple-darwin`; write `$RUNNER_TEMP/AuthKey.p8` from `secrets.APPLE_API_KEY_P8`; `tauri-apps/tauri-action@v1` with env `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_PATH`, `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `GITHUB_TOKEN`, and inputs `tagName: v__VERSION__`, `releaseName: Tibetan Screen OCR v__VERSION__`, `releaseDraft: true`, `args: --target aarch64-apple-darwin`; then a verification step on the built `.app`: `codesign --verify --deep --strict`, `codesign -dvv` on `Contents/MacOS/llama-server` shows the Developer ID and `runtime` flag, `spctl -a -vv`, `xcrun stapler validate` on the `.dmg`; then run the bundled binary's `ocr` on a blank test PNG with no model to prove the signed sidecar launches (`TSO_LLAMA_SERVER` unset; expect the "model not found" error, exit 1, not a code-signing kill).
- `scripts/set-release-secrets.sh <cert.p12> <AuthKey_XXXX.p8> <key-id> <issuer-id>`: prompts for the .p12 password with `read -s`, sets the eight secrets with `gh secret set` reading from stdin, never echoes a value; `APPLE_SIGNING_IDENTITY` read from `tauri.conf.json`; the Tauri key and password from `~/.tauri/`.

- [ ] **Step 1:** Write both workflows and the script. Validate YAML with `actionlint` if installed (`brew install actionlint` is acceptable) — expected: no findings.
- [ ] **Step 2:** Push the branch (Jérémy's go required) and open the Phase 2 PR; `ci.yml` must pass. Fix clippy findings in existing code in a separate `style:`/`refactor:` commit if any appear.
- [ ] **Step 3:** README: building the app locally (`npm ci`, `scripts/build-llama-server.sh`, `npx tauri build`), testing first run locally, releasing (bump version in `src-tauri/Cargo.toml`, tag `vX.Y.Z`, CI makes a draft release, verify, publish). DECISIONS: draft releases + manual publish; macOS-only CI for now.
- [ ] **Step 4: Commit** `ci: test workflow and signed apple silicon release workflow`.

### Task 10: First signed release and update check (with Jérémy)

**Files:** `src-tauri/Cargo.toml` (versions), `.claude/phases/PHASE-02-active.md` (tick boxes)

- [ ] **Step 1: Jérémy creates the Apple credentials:** exports the "Developer ID Application" certificate with its key as `.p12` (Keychain Access → right-click → Export, with a password) and creates an App Store Connect Team API key with the Developer role (Users and Access → Integrations → Team Keys), noting Key ID and Issuer ID; then runs `scripts/set-release-secrets.sh` and deletes the `.p12`/`.p8` copies.
- [ ] **Step 2:** After the PR is merged (Jérémy's go), set version `0.2.0`, tag `v0.2.0`, push the tag (Jérémy's go). The release workflow must pass, including the verification step.
- [ ] **Step 3: Verify the draft release:** assets `.dmg`, `.app.tar.gz`, `.sig`, `latest.json` with a `darwin-aarch64` entry whose URL points at the `v0.2.0` tag. Download the `.dmg`, `spctl -a -vv -t install`, install to `/Applications`, open it: no Gatekeeper warning. Publish the draft (`gh release edit v0.2.0 --draft=false`, Jérémy's go).
- [ ] **Step 4: Acceptance on the installed app** (Jérémy performs the captures): Screen Recording prompt names "Tibetan Screen OCR"; capture → clipboard ≈ 1 s once loaded; cancelled/no-text/engine-failure leave the clipboard untouched; engine gone after the idle timeout; resident memory with the engine stopped < 60 MB; `kill -9` of the app leaves no `llama-server` after 5 s.
- [ ] **Step 5: Update test:** bump to `0.2.1` (README line only), tag, release, publish. The installed `0.2.0` shows "Restart to update to 0.2.1" after "Check for updates"; after restart the About window shows 0.2.1 and a capture works without a new Screen Recording prompt.
- [ ] **Step 6:** Tick the phase file, log measured figures in `DECISIONS.md`, commit `docs: phase 2 acceptance results`.
