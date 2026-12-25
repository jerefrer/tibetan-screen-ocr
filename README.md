# Tibetan Screen OCR

Select a region of the screen, get the Tibetan text in it, offline. A menu bar (tray) app for macOS
(Apple Silicon and Intel, macOS 12 or later), Windows 10 and 11 (x86_64) and Linux (x86_64, a first version,
see "Linux"): press the shortcut, drag over Tibetan text, and the recognised text is on the clipboard. It
also has a command line that reads image files. Design:
`docs/superpowers/specs/2026-12-11-screen-ocr-tool-design.md`.

It is an app of the [Buddhist Digital Resource Center](https://www.bdrc.io) (BDRC). It runs the [Yigdzin OCR model by BDRC](https://huggingface.co/BDRC/tibetan-ocr)
(Apache-2.0), converted to GGUF, in [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT) with a small
patch for the model's image-token positions (`third_party/llama.cpp/`). The capture sounds are CC0, by
[Kenney](https://kenney.nl) and, on [Freesound](https://freesound.org), JeffPearson, Sadiquecat and ciapaqua
(`src-tauri/sounds/CREDITS.md`). The windows use two bundled fonts under the SIL Open Font License: Jomolhari for
Tibetan, and Source Serif 4 for the app's name (`src-tauri/licenses/fonts-OFL-1.1.txt`).

## Linux

Released from 0.4.0 as a first version, for x86_64 only: a `.deb` and an AppImage. The build floor is Ubuntu 22.04, so the
bundles are expected to run on distributions with glibc 2.35+ and webkit2gtk-4.1, such as Ubuntu 22.04+; they are not tested on others.

- **Install:** `sudo apt install ./Tibetan*.deb`, or `chmod +x` the AppImage and run it. If the AppImage does not start, install
  `libfuse2`; some newer Ubuntu releases do not include it.
- **The tray icon** needs AppIndicator support. Ubuntu's GNOME has it preinstalled; on other GNOME
  desktops install the AppIndicator extension. If no icon appears, launch the app again: a second launch
  opens Settings.
- **The capture shortcut.** Under X11 the app registers it itself. Under Wayland an app cannot grab keys, so
  the app asks the desktop's GlobalShortcuts portal for one (only recent GNOME and KDE releases offer it); where the
  portal is missing or refuses, Settings and the welcome guide show the command to bind yourself in the
  desktop's keyboard settings: `<path of the AppImage> --capture`, or `tibetan-screen-ocr --capture` for the
  `.deb`.
- **Capture.** The app asks the desktop's Screenshot portal for a region (xdg-desktop-portal with the GNOME
  or KDE backend, `xdg-desktop-portal-gnome` or `xdg-desktop-portal-kde`). The portal leaves its screenshot
  in your Pictures folder; the app deletes that file once it has read it. Without a portal, it runs the
  first of `gnome-screenshot`, `spectacle` or `maim` that is installed; with none of them it says so.
- **Sounds** are played with `pw-play`, `paplay` or `aplay` (the first found; `aplay` reads WAV only, so
  the freedesktop `.oga` sounds need one of the other two). Without a player the capture is silent.
- **Reading indicator.** A slow capture shows a pill beside the selection under X11. Under Wayland an app
  cannot place a window there, so a "Reading..." notification is shown instead. The pill is dark only when the
  GTK theme's name ends in `-dark` (for example Yaru-dark).
- **Start at login** from an AppImage records the AppImage's path (`$APPIMAGE`). The entry goes stale if
  you move the file, or if you switch between the `.deb` and the AppImage: turn the setting off and on
  again to rewrite it.
- **The engine** runs on the CPU with one backend per processor generation (about 5 s a capture on a
  GitHub runner, core CER 3.65% on the bench).
- **Known gap:** the command line (`tibetan-screen-ocr ocr`) of the `.deb` cannot start the engine, which
  does not find its libraries; the app itself is not affected.
- Seen on a real desktop only in part: in an Ubuntu 24.04 VM under GNOME Wayland, the app starts and the
  engine loads; the Wayland shortcut portal, the X11 pill and a full capture have not been tried on a real
  desktop yet.

## Building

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

## Command line

```sh
tibetan-screen-ocr ocr [--wylie] [--join-lines] [--format text|json] \
    [--model-dir DIR | --model FILE --mmproj FILE] <image>...
```

- Prints the text of each image, in order, separated by a blank line. Images are inverted if dark and
  upscaled before OCR, as the model needs.
- `--wylie`: Extended Wylie instead of Tibetan Unicode. `--join-lines`: one line per image.
- `--format json`: one JSON report with each file's text, error, timing and preprocessing (used by the bench).
- The model folder must hold exactly one text model and one `*mmproj*` vision encoder `.gguf` file.
  Default: the platform data folder (`~/Library/Application Support/tibetan-screen-ocr/models` on macOS);
  if the app downloaded a model there (`active.json` names its version folder), that version is used.
- The OCR server starts for the run and stops at the end. It listens on 127.0.0.1 only, with a random API
  key. Its log is in the platform cache folder (`~/Library/Caches/tibetan-screen-ocr/llama-server.log`).

| Environment variable | Effect |
|---|---|
| `TSO_MODEL_DIR` | Model folder (same as `--model-dir`) |
| `TSO_LLAMA_SERVER` | Path of the `llama-server` binary; when set, no other location is tried |
| `TSO_GPU_LAYERS` | Layers on the GPU (default: all on Apple Silicon, none elsewhere; `0` forces CPU) |

Exit codes: `0` every image was read (an image without Tibetan text prints nothing and a note on stderr),
`1` an image could not be read or the engine failed, `2` wrong arguments.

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
