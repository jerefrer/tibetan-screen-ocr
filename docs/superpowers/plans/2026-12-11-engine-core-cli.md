# Engine Core and CLI Implementation Plan (Phase 1)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `tibetan-screen-ocr ocr <image>...` preprocesses images in Rust, runs the patched `llama-server` on demand, prints Tibetan text, and a bench proves the pipeline matches the spike (mean core CER ≤ 4.5%).

**Architecture:** A Cargo workspace with a library crate `crates/ocr-core` (preprocessing, output handling, engine supervisor + OCR client, CLI runner) and a thin binary crate in `src-tauri/` (package `tibetan-screen-ocr`) whose `main` calls `ocr_core::cli::run`. `src-tauri` becomes the Tauri app in Phase 2, so the layout does not move. The patched `llama-server` is built by a script from the pinned llama.cpp commit and placed where Tauri expects sidecars (`src-tauri/binaries/llama-server-<triple>`). A stdlib-only Python bench scores the CLI's JSON output against the spike's ground truth.

**Tech Stack:** Rust 1.99 (edition 2024), `image` 0.25, `ureq` 3, `serde`/`serde_json`, `base64`, `getrandom`, `thiserror`, `clap` 4 (derive), `dirs`, `ewts` 1.1 (MIT OR Apache-2.0); llama.cpp at commit `62e9a6c5690a52758c4c0e0ae2512b3f5ddb6d1c` + the spike patch; CMake; Python 3 stdlib for the bench.

**Spec:** `docs/superpowers/specs/2026-12-11-screen-ocr-tool-design.md` (§5 constraints, §7.5 engine, §7.7 CLI, §9 quality gate, §10 milestone 1).

## Global Constraints

- Code, comments, messages and docs in English.
- Prompt, exactly: `<|begin_of_sentence|>User: {media_marker}Extract all Tibetan text. Preserve line breaks.\nAssistant:\n`.
- Decoding, exactly: `temperature 0`, `n_predict 2048`, `cache_prompt false`, `dry_multiplier 0.8`, `dry_base 1.75`, `dry_allowed_length 12`, `dry_penalty_last_n` = context size, `dry_sequence_breakers ["\u0001"]`.
- Server: `--host 127.0.0.1`, free port chosen at start, random `--api-key` per launch, `-np 1`, `--no-warmup`, `-c 8192`, env `MTMD_SEQUENTIAL_IMAGE_POS=1`; `--no-mmproj-offload` when GPU layers are 0.
- Media marker read from `GET /props` (`media_marker`), never hard-coded except as a fallback for a missing field.
- Preprocessing constants: `TARGET_LINE_PX = 40`, `MIN_HEIGHT_PX = 180`, `MAX_SCALE = 4.0`, ink threshold gray < 128, resize only when scale > 1.05, Lanczos.
- No network access other than 127.0.0.1 in this phase.
- Commits: Conventional Commits, co-author line `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Metal and the live tests need to run outside the macOS sandbox (spike gotcha).

## Review Focus

1. **Images with an alpha channel** (a PNG with a transparent background saved from a web page): the text must stay readable. Pillow drops alpha, which turns transparent black into solid black; the Rust port flattens onto white instead (identical for opaque images, which is all of the test set). Test in Task 3.
2. **Tiny or blank images** (a 1×1 PNG, an all-white strip): no panic, a valid upscaled image, and the model's `empty page` answer reported as "no text found", not an error. Tests in Tasks 3 and 4.
3. **Paths with spaces or non-ASCII characters** (macOS `Application Support`, a user folder in Tibetan): model and server paths reach `llama-server` as single arguments. Test in Task 5.
4. **The server dying mid-run** (killed, crashed on a bad image): the CLI reports an error for that file within the request timeout instead of hanging. Test in Task 5.
5. **A full-screen capture** (e.g. 2560×1600 with a small block of text): returns text, not an HTTP error from context overflow. Test in Task 5.

---

### Task 1: Baseline commits and branch

The spike, spec, decisions log and these planning files are staged but uncommitted on `main`.

**Files:** none created.

- [ ] **Step 1: Commit the baseline on `main` in three commits**

```bash
cd ~/Documents/Programming/tibetan-screen-ocr
git reset
git add .gitignore DECISIONS.md && git commit -m "chore: add gitignore and decisions log"
git add spike && git commit -m "feat(spike): benchmark local engines for screen ocr"
git add docs .claude/phases && git commit -m "docs: add screen ocr design, phases and phase 1 plan"
```
Each message ends with the co-author line. Expected: `git status --short` is empty.

- [ ] **Step 2: Branch**

Run: `git switch -c feature/engine-core-cli`

---

### Task 2: Reproducible patched `llama-server`

**Files:**
- Move: `spike/patches/*` → `third_party/llama.cpp/` (`git mv`), names kept
- Create: `scripts/build-llama-server.sh`
- Modify: `spike/README.md` (patch path), `.gitignore` (add `/build/`, `/target/`, `src-tauri/binaries/`)

**Interfaces:**
- Produces: `src-tauri/binaries/llama-server-<host triple>` (Tauri sidecar naming); later tasks find it through `engine::locate_server()`.

- [ ] **Step 1: Write `scripts/build-llama-server.sh`**

`set -euo pipefail`. Behaviour:
1. Triple = `$1` or the `host:` line of `rustc -vV`.
2. Source in `build/llama.cpp` (repo root, gitignored): if absent, `git init` + `git fetch --depth 1 https://github.com/ggml-org/llama.cpp <commit from third_party/llama.cpp/llama.cpp-base-commit.txt>` + `git checkout FETCH_HEAD`, then `git apply third_party/llama.cpp/llama.cpp-sequential-image-pos-and-converter.patch`. If present, verify `git rev-parse HEAD` equals the pinned commit and `git apply --reverse --check` succeeds (patch already applied), else exit 1 with a message saying to delete `build/llama.cpp`.
3. `cmake -S build/llama.cpp -B build/llama.cpp/build-<triple> -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DLLAMA_CURL=OFF -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF`, plus `-DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON` for `aarch64-apple-darwin` and `-DGGML_METAL=OFF` for other triples; `cmake --build … --target llama-server -j`.
4. Copy `bin/llama-server` to `src-tauri/binaries/llama-server-<triple>` (`.exe` suffix on Windows triples).

- [ ] **Step 2: Run it**

Run (outside the sandbox: `git init` and the fetch need it): `scripts/build-llama-server.sh`
Expected: `src-tauri/binaries/llama-server-aarch64-apple-darwin` exists.

- [ ] **Step 3: Verify the binary is self-contained and patched**

Run: `otool -L src-tauri/binaries/llama-server-aarch64-apple-darwin` → only `/usr/lib/…` and `/System/Library/Frameworks/…` entries (no `libllama`, `libggml`, `libmtmd`).
Run: `strings src-tauri/binaries/llama-server-aarch64-apple-darwin | grep MTMD_SEQUENTIAL_IMAGE_POS` → one match.
Run: `src-tauri/binaries/llama-server-aarch64-apple-darwin --version` → prints the build info, exit 0.

- [ ] **Step 4: Update `spike/README.md`** so its rebuild section points to `third_party/llama.cpp/` and to the script.

- [ ] **Step 5: Commit**

`build(llama): add pinned patched llama-server build script`

---

### Task 3: Workspace and preprocessing

**Files:**
- Create: `Cargo.toml` (workspace, `resolver = "3"`, members `crates/ocr-core`, `src-tauri`), `crates/ocr-core/Cargo.toml`, `crates/ocr-core/src/lib.rs`, `crates/ocr-core/src/preprocess.rs`, `crates/ocr-core/tests/preprocess_reference.rs`
- Create: `src-tauri/Cargo.toml` (package `tibetan-screen-ocr`, depends on `ocr-core`), `src-tauri/src/main.rs` (temporary `fn main() {}` until Task 6)

**Interfaces:**
- Produces (in `ocr_core::preprocess`):
  - `pub const TARGET_LINE_PX: f64 = 40.0; pub const MIN_HEIGHT_PX: f64 = 180.0; pub const MAX_SCALE: f64 = 4.0;`
  - `#[derive(Debug, Clone, PartialEq, serde::Serialize)] pub struct PrepInfo { pub inverted: bool, pub line_px: f64, pub lines: usize, pub scale: f64 }` (`scale` unrounded)
  - `pub fn line_heights(gray: &image::GrayImage) -> Vec<u32>`
  - `pub fn prepare(img: &image::DynamicImage) -> (image::RgbImage, PrepInfo)`
  - `pub fn encode_png(img: &image::RgbImage) -> Vec<u8>`

The port must reproduce `spike/prep.py` exactly. Details the Python hides:
- Gray is Pillow's `L`: `((r*19595 + g*38470 + b*7471 + 0x8000) >> 16) as u8`, not `image`'s own luma.
- Inversion when the mean of that gray (as `f64`) is `< 128.0`; invert RGB channels and gray.
- `line_heights`: a row is inked when its count of pixels `< 128` is `> max(2.0, 0.01 * width)`; runs of inked rows close after more than 2 consecutive blank rows; run height = last inked row − first + 1; drop runs `< 3`; then keep runs `>= 0.4 * max`. Port the loop in `prep.py` literally, including the end-of-image case.
- `line_px` = median with Python `statistics.median` semantics (mean of the two middle values for an even count), or `TARGET_LINE_PX` if there are no runs.
- `scale = min(MAX_SCALE, max(1.0, TARGET_LINE_PX / line_px, MIN_HEIGHT_PX / height))`.
- Resize only if `scale > 1.05`, to `((w * scale).round_ties_even(), (h * scale).round_ties_even())` (Python `round`), with `image::imageops::resize(…, FilterType::Lanczos3)`.
- Alpha (Review Focus 1): if the input has an alpha channel and any alpha < 255, composite onto white before everything else; otherwise drop alpha.

- [ ] **Step 1: Write the failing unit tests in `preprocess.rs`** (`#[cfg(test)]`, synthetic images built in code)

- `should_measure_two_bands_when_separated_by_three_blank_rows`: 100×40 white, black rows 5..15 and 18..28 → `line_heights == [10, 10]`.
- `should_merge_bands_when_gap_is_two_rows`: black rows 5..15 and 17..27 → `[22]`.
- `should_drop_bands_shorter_than_three_rows`: black rows 5..7 (2 rows) and 20..30 → `[10]`.
- `should_drop_bands_under_forty_percent_of_tallest`: black rows 0..30 and 35..40 (5 rows) → `[30]`.
- `should_measure_band_touching_bottom_edge`: 100×40, black rows 30..40 → `[10]`.
- `should_ignore_rows_with_two_or_fewer_ink_pixels`: 100×40, rows 5..15 with 2 black pixels each → `[]`.
- `should_invert_when_mean_is_dark`: 200×200 black with a white 10-row band → `info.inverted`, output pixel (0,0) is white.
- `should_not_resize_when_scale_at_most_1_05`: 400×200, one 40-row black band → `info.scale == 1.0`, output 400×200.
- `should_upscale_short_strip_to_min_height`: 300×60, one 40-row band → output height 180, width 900.
- `should_return_upscaled_image_when_input_is_1x1` (Review Focus 2): 1×1 white → no panic, `info.lines == 0`, output 4×4.
- `should_flatten_transparent_pixels_onto_white` (Review Focus 1): 100×60 RGBA, all `(0,0,0,0)` except opaque black rows 20..40 → `!info.inverted`, `info.lines == 1`, output pixel (0,0) white.

- [ ] **Step 2: Write the failing reference test `tests/preprocess_reference.rs`**

`should_match_spike_prep_for_every_test_image`: read `spike/testset3/prep_info.json` (path from `env!("CARGO_MANIFEST_DIR")/../../`); for each `stem`, load `spike/testset2/<stem>.png` or, if absent, `spike/testset2b/<stem>.png`; run `prepare`; collect mismatches, then assert the list is empty. Per image: `inverted` equal, `lines` equal, `line_px` equal (JSON int or float, compare as `f64`), `(scale * 100).round_ties_even() / 100` equal to the JSON `scale`, output dimensions equal to `spike/testset3/<stem>.png`'s. Assert 120 images were checked.

- [ ] **Step 3: Run the tests to see them fail**

Run: `cargo test -p ocr-core`
Expected: compile errors for the missing items.

- [ ] **Step 4: Implement `preprocess.rs`** per the interface and the details above.

- [ ] **Step 5: Run the tests to see them pass**

Run: `cargo test -p ocr-core`
Expected: all pass, the reference test reporting 120 images.

- [ ] **Step 6: Commit**

`feat(core): port capture preprocessing to rust`

---

### Task 4: Output handling

**Files:**
- Create: `crates/ocr-core/src/text.rs`
- Modify: `crates/ocr-core/Cargo.toml` (add `ewts = "1.1"`), `crates/ocr-core/src/lib.rs`

**Interfaces:**
- Produces (in `ocr_core::text`):
  - `pub fn clean_output(raw: &str) -> Option<String>`: trimmed text; `None` when the trimmed text equals `empty page` (case-insensitive) or contains no Tibetan letter (U+0F40..=U+0FBC).
  - `pub fn join_lines(text: &str) -> String`: trims each line, drops empty lines, joins with nothing after a line ending in U+0F0B or U+0F0C and with one space otherwise.
  - `pub fn to_wylie(text: &str) -> String`: `ewts::unicode_to_ewts(text).ewts`.
  - `#[derive(Debug, Clone, Copy, Default)] pub struct OutputOptions { pub wylie: bool, pub join_lines: bool }`
  - `pub fn format_output(text: &str, opts: OutputOptions) -> String`: join first, then Wylie.

- [ ] **Step 1: Write the failing tests** (`#[cfg(test)]` in `text.rs`)

- `should_return_none_when_model_answers_empty_page`: `"empty page"`, `"Empty page\n"` → `None`.
- `should_return_none_when_output_has_no_tibetan_letters`: `"hello"`, `"༄༅། །"` → `None`.
- `should_trim_surrounding_whitespace`: `"\n བཀྲ་ཤིས།  \n"` → `Some("བཀྲ་ཤིས།")`.
- `should_keep_inner_line_breaks`: `"བཀྲ་ཤིས།\nབདེ་ལེགས།"` unchanged.
- `should_join_without_space_after_tsheg`: `"བཀྲ་\nཤིས།"` → `"བཀྲ་ཤིས།"`.
- `should_join_with_space_after_shad`: `"བདེ་ལེགས།\nབཀྲ"` → `"བདེ་ལེགས། བཀྲ"`.
- `should_drop_blank_lines_when_joining`: `"ཀ་\n\n  \nཁ"` → `"ཀ་ཁ"`.
- `should_convert_to_wylie`: `"བཀྲ་ཤིས་བདེ་ལེགས།"` → `"bkra shis bde legs/"`.
- `should_keep_line_breaks_in_wylie`: `"བཀྲ་ཤིས།\nབདེ་ལེགས།"` → `"bkra shis/\nbde legs/"`.
- `should_join_then_convert_when_both_options_set`: `"བཀྲ་\nཤིས།"` with both → `"bkra shis/"`.

- [ ] **Step 2: Run** `cargo test -p ocr-core text::` → FAIL (missing items).
- [ ] **Step 3: Implement `text.rs`.**
- [ ] **Step 4: Run** `cargo test -p ocr-core text::` → PASS. If a Wylie expectation differs from `ewts`'s output, check it against the crate's README rules before changing the test; record any surprise in `DECISIONS.md`.
- [ ] **Step 5: Commit** `feat(core): add output cleanup, line joining and wylie`

---

### Task 5: Engine supervisor and OCR client

**Files:**
- Create: `crates/ocr-core/src/engine.rs`, `crates/ocr-core/build.rs`, `crates/ocr-core/tests/engine_live.rs`
- Modify: `crates/ocr-core/Cargo.toml` (`ureq` 3 with `json`, `serde`, `serde_json`, `base64`, `getrandom`, `thiserror`; dev: `tempfile`), `crates/ocr-core/src/lib.rs`

**Interfaces:**
- Consumes: nothing from earlier tasks (takes PNG bytes).
- Produces (in `ocr_core::engine`):
  - `pub const CONTEXT_SIZE: u32 = 8192;`
  - `pub struct ModelFiles { pub text: PathBuf, pub mmproj: PathBuf }` and `ModelFiles::from_dir(dir: &Path) -> Result<ModelFiles, EngineError>`: among `*.gguf` in `dir`, exactly one whose file name contains `mmproj` and exactly one other; otherwise `EngineError::Model` naming the directory and what was found.
  - `pub struct EngineConfig { pub server: PathBuf, pub model: ModelFiles, pub gpu_layers: u32, pub log_path: PathBuf, pub health_timeout: Duration, pub request_timeout: Duration }` with `EngineConfig::new(server, model, log_path)` defaulting `gpu_layers` to `default_gpu_layers()`, `health_timeout` 60 s, `request_timeout` 120 s.
  - `pub fn default_gpu_layers() -> u32`: `TSO_GPU_LAYERS` env if set and numeric, else 99 on `aarch64` macOS, else 0.
  - `pub fn locate_server_in(candidates: &[PathBuf]) -> Result<PathBuf, EngineError>`: first candidate that is a file; otherwise `EngineError::ServerNotFound(candidates.to_vec())`.
  - `pub fn server_candidates() -> Vec<PathBuf>`: in order, `TSO_LLAMA_SERVER` if set; `llama-server{EXE_SUFFIX}` next to `std::env::current_exe()` (where Tauri puts sidecars in bundles); in debug builds only, `<workspace>/src-tauri/binaries/llama-server-<TSO_TARGET_TRIPLE>{EXE_SUFFIX}`. `build.rs` exports `TSO_TARGET_TRIPLE` from Cargo's `TARGET`.
  - `pub fn locate_server() -> Result<PathBuf, EngineError>` = `locate_server_in(&server_candidates())`.
  - `pub fn server_args(cfg: &EngineConfig, port: u16, api_key: &str) -> Vec<OsString>`
  - `pub fn completion_body(media_marker: &str, png: &[u8]) -> serde_json::Value`: `{"prompt": {"prompt_string": <prompt>, "multimodal_data": [<standard base64 of png>]}, …decoding settings}`.
  - `pub struct Engine`; `Engine::start(cfg: EngineConfig) -> Result<Engine, EngineError>`; `Engine::ocr_png(&mut self, png: &[u8]) -> Result<String, EngineError>` (raw `content`, uncleaned); `Engine::pid(&self) -> u32`; `Engine::base_url(&self) -> String` (`http://127.0.0.1:<port>`); `Engine::stop(self)`; `impl Drop` kills and waits.
  - `#[derive(Debug, thiserror::Error)] pub enum EngineError { ServerNotFound(Vec<PathBuf>), Model(String), Spawn(std::io::Error), ExitedEarly { status: String, log_tail: String }, HealthTimeout { log_tail: String }, Http(String), BadResponse(String) }` with messages that say what to do (e.g. ServerNotFound: "run scripts/build-llama-server.sh or set TSO_LLAMA_SERVER").

Behaviour of `start`: free port by binding `127.0.0.1:0` and reading the port; API key = 32 random bytes from `getrandom`, hex; spawn with `Command` (args as `OsString`, no shell), env `MTMD_SEQUENTIAL_IMAGE_POS=1`, stdout null, stderr to `log_path` (created/truncated, parent dirs created); poll `GET /health` every 100 ms until 200, failing fast with `ExitedEarly` (last 20 log lines) if the child exits, or `HealthTimeout`; then `GET /props` with `Authorization: Bearer <key>` and keep `media_marker` (fallback `<__media__>` if absent). `ocr_png` POSTs `/completion` with the bearer key and `request_timeout`; a non-200 becomes `Http` with status and body; a missing `content` becomes `BadResponse`.

- [ ] **Step 1: Write the failing unit tests** (`#[cfg(test)]` in `engine.rs`)

- `should_bind_server_to_loopback_only`: `server_args` contains the pair `--host`, `127.0.0.1` and never `0.0.0.0`.
- `should_pass_api_key_port_and_single_slot`: pairs `--api-key` key, `--port` port, `-np` `1`, `-c` `8192`, and `--no-warmup` present.
- `should_disable_mmproj_offload_only_without_gpu`: `gpu_layers 0` → contains `--no-mmproj-offload` and `-ngl 0`; `99` → absent, `-ngl 99`.
- `should_keep_paths_with_spaces_as_single_arguments` (Review Focus 3): model at `/tmp/Application Support/ས་བོན/m.gguf` → that exact `OsString` follows `-m`; same for `--mmproj`.
- `should_build_prompt_with_media_marker`: `completion_body("<__abc__>", b"x")["prompt"]["prompt_string"]` equals `"<|begin_of_sentence|>User: <__abc__>Extract all Tibetan text. Preserve line breaks.\nAssistant:\n"`.
- `should_send_png_as_base64`: `multimodal_data[0] == "eA=="` for `b"x"`.
- `should_use_spike_decoding_settings`: `temperature 0`, `n_predict 2048`, `cache_prompt false`, `dry_multiplier 0.8`, `dry_base 1.75`, `dry_allowed_length 12`, `dry_penalty_last_n 8192`, `dry_sequence_breakers ["\u0001"]`.
- `should_find_text_and_mmproj_in_model_dir` (tempdir with `a-Q4_K_M.gguf`, `a-mmproj-f16.gguf`) → both paths set.
- `should_refuse_model_dir_with_two_text_models`: add `a-Q8_0.gguf` → `Err(Model(msg))`, `msg` names both files.
- `should_refuse_model_dir_without_mmproj` → `Err(Model(_))`.
- `should_list_tried_paths_when_server_missing`: `locate_server_in(&[a, b])` with two missing paths → `Err(ServerNotFound(vec![a, b]))`.
- `should_pick_first_existing_server_candidate`: tempdir file `b` exists, `a` and `c` do not → `locate_server_in(&[a, b, c]) == Ok(b)`.

- [ ] **Step 2: Run** `cargo test -p ocr-core engine::` → FAIL (missing items).
- [ ] **Step 3: Implement `engine.rs` and `build.rs`.**
- [ ] **Step 4: Run** `cargo test -p ocr-core engine::` → PASS.

- [ ] **Step 5: Write the live tests `tests/engine_live.rs`**, all `#[ignore]`, using `locate_server()` and `ModelFiles { text: spike/gguf/yigdzin-Q4_K_M.gguf, mmproj: spike/gguf/yigdzin-mmproj-f16.gguf }`, logs in a tempdir:

- `should_read_tibetan_from_preprocessed_capture`: `prepare` + `encode_png` on `spike/testset2/jomolhari__prose1.png`, `ocr_png`, `clean_output` → `Some(text)` whose CER against `truth.json["jomolhari__prose1"]` (NFD, U+0F0C→U+0F0B, whitespace removed, Levenshtein / len) is < 0.05. Put the small CER helper in the test file.
- `should_report_no_text_for_blank_image` (Review Focus 2): 400×200 white → `clean_output(raw) == None`.
- `should_reject_requests_without_api_key`: a raw `ureq` POST to `engine.base_url() + "/completion"` without the header → 401.
- `should_read_text_from_full_screen_capture` (Review Focus 5): paste `jomolhari__prose1.png` at (100, 100) on a 2560×1600 white canvas → `Ok`, cleaned text CER < 0.10.
- `should_fail_fast_when_server_dies` (Review Focus 4): start, `kill -9 <pid>`, then `ocr_png` returns `Err` in under 10 s.
- `should_stop_server_on_drop`: after `drop(engine)`, connecting to the old port fails.

- [ ] **Step 6: Run the live tests** (outside the sandbox, Metal)

Run: `cargo test -p ocr-core --test engine_live -- --ignored --test-threads=1`
Expected: 6 passed. If the full-screen test hits a context error, record the prompt token count from the log and raise `CONTEXT_SIZE` only after reporting it.

- [ ] **Step 7: Commit** `feat(core): supervise patched llama-server and send ocr requests`

---

### Task 6: `ocr` command line

**Files:**
- Create: `crates/ocr-core/src/cli.rs`, `src-tauri/tests/cli.rs`, `README.md`
- Modify: `crates/ocr-core/Cargo.toml` (`clap` 4 derive + env, `dirs`), `crates/ocr-core/src/lib.rs`, `src-tauri/src/main.rs`, `DECISIONS.md`

**Interfaces:**
- Consumes: `preprocess::{prepare, encode_png, PrepInfo}`, `text::{clean_output, format_output, OutputOptions}`, `engine::{Engine, EngineConfig, ModelFiles, locate_server}`.
- Produces: `pub fn run<I, T>(args: I) -> std::process::ExitCode where I: IntoIterator<Item = T>, T: Into<OsString> + Clone`; `src-tauri/src/main.rs` is `fn main() -> ExitCode { ocr_core::cli::run(std::env::args_os()) }`.

Command: `tibetan-screen-ocr ocr [--wylie] [--join-lines] [--format text|json] [--model-dir DIR | --model FILE --mmproj FILE] <IMAGE>...`
- `--model-dir` has env `TSO_MODEL_DIR` and defaults to `dirs::data_dir()/tibetan-screen-ocr/models`; `--model` and `--mmproj` require each other and conflict with `--model-dir`.
- Server log: `dirs::cache_dir()/tibetan-screen-ocr/llama-server.log`; every engine error message ends with that path.
- Images are decoded and preprocessed before the engine starts; the engine starts once, only if at least one image decoded, and is stopped before exit.
- Text format: one block per file that produced text, in argument order, blocks separated by one blank line. A file with no Tibetan text prints no block and `<path>: no Tibetan text found` on stderr — not a failure (*my call*: a blank region is a result, not an error, for scripts). Unreadable images and engine errors print `<path>: <error>` on stderr and continue with the next file.
- JSON format (for the bench): one object `{"load_seconds": f64, "files": [{"path", "stem", "text": string|null, "error": string|null, "seconds": f64, "prep": PrepInfo}]}`, text already formatted by the options.
- Exit codes: 0 when every file was read (with or without text), 1 when any file failed or the engine could not start, 2 for usage errors (clap's default).

- [ ] **Step 1: Write the failing tests `src-tauri/tests/cli.rs`** (each runs the real binary with `std::process::Command::new(env!("CARGO_BIN_EXE_tibetan-screen-ocr"))`, cwd = workspace root; `tempfile` as a dev-dependency)

- `should_reject_model_without_mmproj`: `ocr --model a.gguf x.png` → exit 2.
- `should_require_at_least_one_image`: `ocr` → exit 2.
- `should_report_unreadable_image_without_starting_engine`: `ocr /nonexistent.png` with `TSO_LLAMA_SERVER=/nonexistent` → exit 1, stderr contains `/nonexistent.png`, and does not mention the server (the engine was never needed).
- `should_explain_missing_server`: `ocr spike/testset2/jomolhari__prose1.png` with `TSO_LLAMA_SERVER=/nonexistent` and `--model-dir` pointing to a tempdir holding two empty `.gguf` files named as in Task 5 → exit 1, stderr mentions `scripts/build-llama-server.sh`.
- `should_print_two_blocks_for_two_images` (`#[ignore]`, live): `ocr --model … --mmproj … jomolhari__prose1.png jomolhari__mantra3.png` → exit 0, stdout split on `"\n\n"` gives 2 non-empty blocks.
- `should_emit_json_with_one_entry_per_file` (`#[ignore]`, live): `--format json` on the same two files plus `/nonexistent.png` → exit 1, `files.len() == 3`, third has `error` set and `text` null.

- [ ] **Step 2: Run** `cargo test -p tibetan-screen-ocr --test cli` → FAIL.
- [ ] **Step 3: Implement `cli.rs` and `main.rs`.**
- [ ] **Step 4: Run** `cargo test -p tibetan-screen-ocr --test cli` → PASS; then the live ones: `cargo test -p tibetan-screen-ocr --test cli -- --ignored --test-threads=1` (outside the sandbox) → PASS.
- [ ] **Step 5: Smoke test by hand**

Run: `cargo run -q -p tibetan-screen-ocr -- ocr --wylie --model spike/gguf/yigdzin-Q4_K_M.gguf --mmproj spike/gguf/yigdzin-mmproj-f16.gguf spike/testset2/jomolhari__prose1.png`
Expected: Wylie text on stdout, empty stderr, exit 0.

- [ ] **Step 6: Write `README.md`**: what the tool is (one paragraph, unofficial, credits the model by BDRC under Apache-2.0 and llama.cpp under MIT), building (`scripts/build-llama-server.sh`, `cargo build --release`), the `ocr` command with its options, env variables (`TSO_LLAMA_SERVER`, `TSO_MODEL_DIR`, `TSO_GPU_LAYERS`), exit codes.
- [ ] **Step 7: Log in `DECISIONS.md`**: workspace layout with `src-tauri` as a plain binary until Phase 2; Wylie through the `ewts` crate (Rust, MIT OR Apache-2.0, both directions) rather than `jsewts` in the UI; context size kept at the spike's validated 8192; CLI treats "no text found" as success.
- [ ] **Step 8: Commit** in two commits: `feat(cli): add ocr command for image files` (code, tests), `docs: add readme and phase 1 decisions` (README, DECISIONS).

---

### Task 7: Bench and quality gate

**Files:**
- Create: `bench/score.py`, `bench/test_score.py`, `bench/baseline.json`, `bench/run.sh`
- Modify: `README.md` (bench section), `.claude/phases/PHASE-01-active.md`

**Interfaces:**
- Consumes: the CLI's JSON format from Task 6.
- Produces (`bench/score.py`, Python stdlib only):
  - `norm(s) -> str`, `cer(hyp, ref) -> float`, `category(stem) -> str`: same as `spike/score2.py` (NFD, U+0F0C→U+0F0B, whitespace removed, capped at 1; prose1/prose3 → prose, mantra3/tinted-mantra → mantra; prose and mantra rows also counted under `uchen` or `umed` with the spike's `UMED` font set).
  - `summarize(rows: dict[str, float]) -> dict` with `cer_core` (mean excluding `dark-inverted`, `random3`, `random3-retina2x`) and `by_cat`.
  - `gate(summary, baseline, max_mean=0.045, max_cat_delta=0.01) -> list[str]`: one message per failure; empty means pass.
  - CLI: `python3 bench/score.py RESULTS.json [--truth spike/testset2/truth.json] [--baseline bench/baseline.json]`: prints mean, per-category table with the baseline beside it, then `GATE PASS` / `GATE FAIL` + failures; exit 0 / 1. A file with `text: null` scores against `""` (CER 1 unless the truth is empty); a stem missing from the results counts as a failure message.
- `bench/baseline.json`: `{"source": "spike Q4_K_M seq, Metal, preprocessed by prep.py", "cer_core": …, "by_cat": {…}}` copied from `spike/results/score_out3.json["llama_Q4_K_M_seq_ngl99_mmf16"]`.

- [ ] **Step 1: Generate `bench/baseline.json`** with a one-off `python3 -c` reading `score_out3.json` (values: `cer_core` 0.03926, `by_cat.mantra` 0.07142, …). Check: `python3 -c "import json;print(json.load(open('bench/baseline.json'))['cer_core'])"` → `0.0392566…`.

- [ ] **Step 2: Write the failing tests `bench/test_score.py`** (`unittest`)

- `test_should_ignore_whitespace_and_normalize_tsheg_when_scoring`: `cer("ཀ་ ཁ\n", "ཀ༌ཁ") == 0`.
- `test_should_cap_cer_at_one`: `cer("ཀཀཀཀཀ", "ཁ") == 1.0`.
- `test_should_exclude_dark_inverted_and_random_from_core`: rows `{"a__prose1": 0.1, "a__dark-inverted": 1.0, "a__random3": 1.0}` → `cer_core == 0.1`.
- `test_should_pass_gate_on_spike_baseline`: `summarize` of the spike's own `per_image` from `score_out3.json` → `gate(…) == []`.
- `test_should_fail_gate_when_mean_above_threshold`: summary with `cer_core 0.046` → one failure mentioning `4.6%`.
- `test_should_fail_gate_when_category_regresses_more_than_one_point`: `by_cat.mantra` = baseline + 0.011 → one failure naming `mantra`; + 0.009 → none.

- [ ] **Step 3: Run** `python3 -m unittest bench/test_score.py` → FAIL (no module).
- [ ] **Step 4: Implement `bench/score.py`.**
- [ ] **Step 5: Run** `python3 -m unittest bench/test_score.py` → PASS.

- [ ] **Step 6: Write `bench/run.sh`**: `set -euo pipefail`; `mkdir -p build/bench`; `cargo build --release -p tibetan-screen-ocr`; run `target/release/tibetan-screen-ocr ocr --format json --model "${BENCH_MODEL:-spike/gguf/yigdzin-Q4_K_M.gguf}" --mmproj "${BENCH_MMPROJ:-spike/gguf/yigdzin-mmproj-f16.gguf}" spike/testset2/*.png spike/testset2b/*.png > build/bench/results.json` (tolerating exit 1 so failures are scored, not hidden), then `python3 bench/score.py build/bench/results.json`, propagating its exit code.

- [ ] **Step 7: Run the bench on Metal** (outside the sandbox)

Run: `bench/run.sh`
Expected: 120 images, `GATE PASS`, mean core CER close to 3.9%. If it fails, compare per-image CER with the spike's `per_image` to see whether the gap comes from the Rust Lanczos (images whose preprocessing changed) before touching anything; report rather than loosen the gate.

- [ ] **Step 8: Run the bench on CPU once** (the path CI will gate in Phase 3)

Run: `TSO_GPU_LAYERS=0 bench/run.sh` (~7 min)
Expected: `GATE PASS`. Record mean CER and seconds per image in `DECISIONS.md` if they differ from the spike's CPU figures.

- [ ] **Step 9: Add a bench section to `README.md`**, tick the tasks in `.claude/phases/PHASE-01-active.md`.
- [ ] **Step 10: Commit** `test(bench): add quality gate against the spike baseline`

---

## Done when

All Phase 1 acceptance criteria in `.claude/phases/PHASE-01-active.md` hold. Renaming that file to `PHASE-01-done.md` and starting Phase 2 waits for Jérémy's go.
