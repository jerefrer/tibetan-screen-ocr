# Development

The design is in `superpowers/specs/2026-12-11-screen-ocr-tool-design.md`, and the reasons behind the choices in
[`DECISIONS.md`](../DECISIONS.md). The app is a Tauri 2 shell (`src-tauri/`, `ui/`) around `crates/ocr-core`, which prepares the image
and runs the model in a patched `llama-server` (`third_party/llama.cpp/`).

## Building the command line

Needs Rust 1.88+, CMake and a C++ compiler (Xcode command line tools on macOS).

```sh
scripts/build-llama-server.sh      # patched llama-server -> src-tauri/binaries/llama-server-<triple>
cargo build --release              # -> target/release/tibetan-screen-ocr
```

The model files are not in git. Download them from
[frerejeremy/tibetan-ocr-GGUF](https://huggingface.co/frerejeremy/tibetan-ocr-GGUF), or convert them as
described in `spike/README.md` (text model Q4_K_M + vision encoder f16).

## Building the app

Needs Rust 1.88+, Node 22+, CMake and the Xcode command line tools (on Linux: a C++ compiler and the
WebKitGTK 4.1, AppIndicator, librsvg, libxdo, OpenSSL and patchelf development packages, as in
`.github/workflows/ci.yml`; `npx tauri build` then writes an AppImage and a `.deb` under
`target/release/bundle/`).

```sh
npm ci
scripts/build-llama-server.sh                  # patched llama-server -> src-tauri/binaries/llama-server-<triple>
npx tauri build                                # -> target/release/bundle/macos/Tibetan Screen OCR.app and a .dmg
```

Without `TAURI_SIGNING_PRIVATE_KEY` set, `createUpdaterArtifacts` makes `tauri build` fail after it has
bundled; for a local build add `--config '{"bundle":{"createUpdaterArtifacts":false}}'`. To build a trial app
that lives beside the installed one, set `TSO_APP_DIR` (its model and log folder) when building and give it another
`identifier` and `productName` in `--config`. To test the first
run locally, serve a model folder as described in "Model manifest and first-run download" and launch the app
with `TSO_MODEL_MANIFEST_URL` pointing at it.

The app writes one line per event (start, each capture's outcome and timings, engine starts and stops,
downloads, update checks, saved settings) to `~/Library/Caches/tibetan-screen-ocr/app.log`, next to the
server log; Settings > About > "Log files" shows that folder. It never logs the recognised text.

## Releasing

CI (`.github/workflows/ci.yml`) checks formatting, clippy, the Rust and UI tests and the bench scorer on every push to `main`
and every pull request. A release is built by `.github/workflows/release.yml` as one universal app (Apple
Silicon and Intel; Intel Macs read on the CPU, about 10 s a capture):

1. One-off: run `scripts/set-release-secrets.sh <cert.p12> <AuthKey_XXXX.p8> <key-id> <issuer-id>` to set
   the eight repository secrets (`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`,
   `APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_P8`, `TAURI_SIGNING_PRIVATE_KEY`,
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`).
2. Run the bench (`bench/run.sh`), bump `version` in `src-tauri/Cargo.toml`, write the version's section in
   `CHANGELOG.md` (its release notes, shown on GitHub and in the app's update window), commit, and tag
   `vX.Y.Z`. The workflow fails if the tag and the version differ, or if the changelog has no section for
   it. Push the tag.
3. CI creates a **draft** GitHub release, then builds the three platforms side by side. The Mac job builds
   the patched server, signs the app with the Developer ID certificate, notarises it, creates the updater
   artefacts, notarises and staples the `.dmg` too, then checks the signature, the hardened runtime on the
   bundled `llama-server`, Gatekeeper, the notarisation tickets and that the sidecar launches; the Windows
   and Linux jobs install their bundle and check it. A last job writes the updater feed, `latest.json`,
   from every platform's signatures (`scripts/make-updater-feed.py`).
4. Open the draft, install the `.dmg` on a clean Mac (a first-run test against the model download), then
   publish, as a normal release (not a pre-release: the apps look for `releases/latest`). Installed apps
   pick up the release through `latest.json` once it is published: an update window shows the notes and
   offers to restart, or, if the user chose automatic installs, the app restarts on its own while idle.

To try the update window locally, build a bundle that claims an older version and run it from a copy
outside `/Applications`: `npx tauri build --bundles app --config '{"version":"0.0.1","bundle":{"createUpdaterArtifacts":false}}'`.
An install from `tauri dev` is refused: the updater would replace `target/debug` with the new bundle.

## Model manifest and first-run download

The app downloads the model from a `manifest.json` next to the files (SHA-256 per file, resumable, switched
atomically). Build one with `scripts/make-manifest.py <dir> <version> > manifest.json`. To test the first run
locally, serve a folder holding the GGUF files and the manifest and point the app at it:

```sh
python3 -m http.server 8000                                  # in that folder
TSO_MODEL_MANIFEST_URL=http://127.0.0.1:8000/manifest.json   # when launching the app
```

## Tests

```sh
cargo test                                                     # unit and reference tests
cargo test -- --ignored --test-threads=1                       # live tests: built server + spike/gguf model files
npm run test:ui                                                # the windows' logic: guide steps, shortcut recorder
```

## Quality bench

```sh
bench/run.sh                     # Metal on Apple Silicon
TSO_GPU_LAYERS=0 bench/run.sh    # CPU only
python3 -m unittest bench/test_score.py
```

Runs the whole pipeline on the spike's 120 synthetic captures (`spike/testset2`, `spike/testset2b`) and
scores it as the spike did (`spike/testset2/truth.json`; NFD, whitespace ignored, capped at 100%). The gate
fails when the mean core CER is above 4.5% or any category is more than 1 point worse than the spike's run
(`bench/baseline.json`). Run it before every release and after any change to llama.cpp or preprocessing.

## Website

`site/` is the page at <https://jerefrer.github.io/tibetan-screen-ocr/>: plain HTML, CSS and JavaScript, no build step.
`.github/workflows/pages.yml` publishes it when it changes on `main`. To see it locally: `python3 -m http.server -d site 8080`.
After changing its Tibetan text, run `scripts/make-site-font.sh`: its Tibetan font holds only the characters the page uses.
The download buttons find the newest release's files by the end of their names (`data-asset` in `site/index.html`).
