# Tibetan Screen OCR — design

Date: 2026-12-11. Status: draft for approval. Working name: **Tibetan Screen OCR** (binary `tibetan-screen-ocr`).

Evidence behind every engine and preprocessing choice below is in `spike/` and its report
(`spike/results/tibetan-screen-ocr-benchmark.html`). Decisions are logged in `DECISIONS.md`.

## 1. Intent

Select a region of the screen, get the Tibetan text in it on the clipboard, a second later, without
leaving the machine.

The users are people who read and work with Tibetan on a computer: translators, editors, students,
BDRC staff. The text they want is usually already digital but not copyable: a PDF with a broken text
layer, an image on a web page, a scanned page in a viewer, a video still, a screenshot someone sent.
Whole books and scan collections go to the existing web app (ocr.bdrc.io), which keeps results in one
place so nothing is OCR'd twice; this tool is for the snippet in front of you, now, offline.

It starts as a beta published by Jérémy for a few testers, and is built so BDRC can take it over
(name, model hosting, update channel, code signing) without a rewrite.

## 2. Goals

- **G1 — capture to clipboard.** One shortcut (or tray click) opens the system's own region
  selector; the recognised text replaces the clipboard; a notification confirms with the first words.
- **G2 — quality.** On the spike's digital test set, mean character error rate (CER) of the shipped
  pipeline ≤ 4.5% (spike: 3.9%), measured by the bench in §9.
- **G3 — speed.** About 1 s per capture on a Mac with Metal once the engine is loaded; a few seconds on
  CPU only, which is what Windows and Linux get in the beta (§7.8). Cold start adds the engine load
  (~1 s from a warm disk cache).
- **G4 — memory when idle.** The OCR engine runs only while in use: it starts on the first capture and
  stops after an idle timeout (default 10 min). The resident app itself stays small (target < 60 MB).
- **G5 — macOS, Windows, Linux.** macOS arm64 and x86_64, Windows x86_64, Linux x86_64 (X11 and Wayland).
- **G6 — output options.** Unicode Tibetan by default; Wylie (EWTS) as an option; line breaks kept by
  default, with an option to join lines.
- **G7 — scripting.** The same binary OCRs image files from the command line
  (`tibetan-screen-ocr ocr page.png > page.txt`), answering the original "can I use it in scripts" need.
- **G8 — hand-over ready.** Everything BDRC would change (app id, display name, model URL, update URL,
  signing identity) lives in one place, and models are versioned separately from the app.

## 3. Non-goals (v1)

- Whole-page or multi-page OCR, PDFs, layout analysis, columns: that is the web app's job.
- Proofreading or editing UI; capture history beyond the last result.
- Other scripts or languages; mixed Tibetan/Latin lines are passed through as the model reads them.
- Linux on arm64, Windows on arm64, mobile.
- Signed Windows builds (Windows testers get unsigned builds with instructions; signing comes with BDRC).
  macOS builds *are* signed and notarised from the beta on (§7.8).
- Fixing the model's known weaknesses (Sanskrit marks, rare single-line duplication) — tracked in §11.

## 4. Anti-goals (failure even if it "works")

- Anything leaves the machine besides the model download and the update check: no telemetry, no
  capture upload, no crash reporting service.
- The model stays in memory while nobody is using it.
- A failed OCR overwrites the clipboard with nothing or with garbage.
- Installing it needs Python, a terminal, admin rights or a model download the user has to find.
- Quality silently drops below the spike (a llama.cpp update or a preprocessing change that regresses
  the bench ships anyway).
- The local OCR server is reachable by other processes or other machines.

## 5. Constraints

- **Engine:** the public model `BDRC/tibetan-ocr` (Yigdzin 1, Apache-2.0), converted to GGUF: text model
  Q4_K_M (224 MB) + vision encoder f16 (880 MB). It must be served with **sequential** image-token
  positions, which stock llama.cpp does not do: the shipped `llama-server` carries the spike's patch
  (`spike/patches/`, ~15 lines in `tools/mtmd/mtmd.cpp`, base commit in the same folder).
- **Decoding:** greedy, prompt `Extract all Tibetan text. Preserve line breaks.` through the model's chat
  template, DRY anti-loop guard with multiplier 0.8, base 1.75, allowed length 12, no sequence
  breakers (`["\u0001"]` in llama-server), penalty window = context size. These are the production
  settings the spike reproduced.
- **Preprocessing is mandatory** (spike: 25% CER raw → 3.9%): invert captures whose mean brightness is
  below mid-grey; upscale with Lanczos so the median inked text line is ~40 px and the image at least
  180 px tall, factor clamped to [1, 4]. Reference implementation and its constants: `spike/prep.py`.
- **Platform capture rules:** macOS needs the Screen Recording permission; Wayland forbids apps from
  grabbing the screen or registering global keys directly (portals only).
- **Licences:** the model's Apache-2.0 NOTICE must ship with it; llama.cpp is MIT.

## 6. Approaches considered

### Engine (decided by Jérémy after the spike)
| | Pros | Cons |
|---|---|---|
| **llama.cpp, GGUF Q4, patched — chosen** | 3.9% CER, = reference; 0.64 s/capture on Mac GPU, ~3.4 s CPU; small native binaries; Metal/Vulkan/CPU; reload < 1 s | Carry a patch until upstreamed; Windows/Linux speed unmeasured |
| Python + PyTorch (transformers) | Reference path, exact parity | 2–3 GB install, 9.9 s/capture on Mac GPU, slow CPU, heavy packaging |
| ONNX Runtime | Small runtime | Rewrite generation loop and DRY; community int8 export loops |
| Tesseract `bod` / BDRC `bod_uchen` | Tiny, fast (0.1 s) | ~38% CER, ~87% on dbu med, 50% on mantras |
| BDRC OCR desktop app models | Existing BDRC work | 53–85% CER on captures; line detector fails on small crops |

### Application shell (decided by Jérémy)
| | Pros | Cons |
|---|---|---|
| **Tauri 2 (Rust core + small web UI) — chosen** | ~20–40 MB resident, ~10 MB installers; official tray, global-shortcut, clipboard, notification, single-instance, updater plugins; sidecar mechanism fits `llama-server`; signing built in | Some Rust; global shortcut is X11-only on Linux |
| Python + Qt (PyInstaller/Nuitka) | Reuses `prep.py`, `pyewts`; like the BDRC app | 100–150 MB bundles, fragile packaging, painful macOS signing |
| Electron | Most familiar ecosystem | Chromium resident, 100–150 MB RAM at idle, against G4 |

## 7. Design

### 7.1 Components
- **Rust core (Tauri app):** tray icon and menu, shortcut registration, capture dispatch per platform,
  preprocessing, engine supervisor, OCR client, clipboard and notifications, settings store, model
  manager, CLI entry point.
- **Web UI (TypeScript, minimal):** three small windows only — first run, settings, about. No window
  is open during normal use.
- **Sidecar `llama-server`:** the patched build, one per target triple, shipped with the app
  (`externalBin`), started and stopped by the core.
- **Model files:** downloaded on first run into the app's data directory, not bundled in installers.

### 7.2 Capture flow
1. Trigger: global shortcut, tray menu "Capture", or `tibetan-screen-ocr --capture` (forwarded to the
   running instance by the single-instance plugin; this is also the Wayland path, see 7.4).
2. Open the platform's native region selector (7.4) and receive a PNG; cancelled selection ends the
   flow silently.
3. Preprocess (§5) in Rust.
4. Ensure the engine is running (7.5); send one completion request with the image.
5. Clean the output: trim; treat `empty page` (the model's no-text answer) or an output without Tibetan
   letters as "no text found"; apply the output options (Wylie, join lines).
6. On text: write it to the clipboard, notify "Copied: <first ~40 characters>". On no text or error:
   leave the clipboard as it was and notify why.
7. Delete the capture file. Reset the idle timer.

### 7.3 Tray, windows and settings
Tray icon shows three states: engine stopped, engine loading/reading (animated), engine ready.
Tray menu: Capture (with its shortcut) · Copy as: Unicode / Wylie · Keep line breaks ✓ · Settings… ·
Open log folder · Quit.

Settings: shortcut (recorder field), idle timeout (1 / 5 / 10 / 30 min / never), output format, keep
line breaks, start at login, interface language, model status (version, size, location, re-download).
First-run window: what the tool does, the 1.1 GB download with progress and pause/resume, and on macOS
how to grant Screen Recording. Interface language at launch: English, with every string in locale files
(as in the web app) so a Tibetan interface can be added when a translator supplies the text; the beta
does not wait for it — *my call*.

Default shortcuts — *my call*, all configurable: macOS ⌥⇧⌘T, Windows and Linux Ctrl+Alt+Shift+T
(Ctrl+Alt+T is the Ubuntu terminal).

### 7.4 Platform capture
| Platform | Region selector | Result |
|---|---|---|
| macOS | `screencapture -i -x <tmp.png>` (the ⌘⇧4 selector) | File; empty or missing when cancelled |
| Windows 10/11 | `ms-screenclip:` URI (Snipping Tool overlay) | Image lands on the clipboard; the core waits for a new clipboard image (sequence number change), with a timeout |
| Linux (any session with xdg-desktop-portal) | Screenshot portal, `interactive=true` (e.g. via the `ashpd` crate) | File URI |
| Linux X11 without a portal | First available of `gnome-screenshot -a -f`, `spectacle -rbno`, `maim -s` | File |

Global shortcut: Tauri's plugin on macOS, Windows and X11. On Wayland, use the GlobalShortcuts portal
where the desktop provides it (KDE; recent GNOME), otherwise the first-run window shows how to bind a
desktop shortcut to `tibetan-screen-ocr --capture`.

### 7.5 Engine supervisor
- Start `llama-server` on demand with: the two model files, `--host 127.0.0.1`, a free port chosen at
  start, a random `--api-key` per launch, `-np 1`, GPU layers on when a GPU backend is present,
  `MTMD_SEQUENTIAL_IMAGE_POS=1` (until the regime moves into GGUF metadata, see §11), warmup off.
- Health-check `/health`; read the media marker from `/props` (it is random per launch).
- Stop the process after the idle timeout, on quit, and when settings change the model.
- If it exits unexpectedly: restart once on the next request; a second failure notifies and points to
  the log. Keep the server's stderr in a rotating log in the app's log folder.
- Requests are serialised: a capture started while one is running waits for it.

### 7.6 Model manager
- A small manifest (JSON) next to the model files lists model version, file names, sizes and SHA-256.
- The manifest URL is configurable; the default points to the Hugging Face repository
  `frerejeremy/tibetan-ocr-GGUF` holding the GGUF files, the manifest and the model's NOTICE. Moving to BDRC = changing that
  URL in the shared config (G8).
- Download with resume, verify hashes, then atomically switch the active version; keep only the active
  version on disk.

### 7.7 Command line
- `tibetan-screen-ocr --capture`: trigger a capture in the running app (starts it if needed).
- `tibetan-screen-ocr ocr [--wylie] [--join-lines] <image>...`: preprocess, OCR, print text to stdout
  (one block per file, separated by a blank line); starts and stops its own engine instance; exits
  non-zero if any file fails. Works without the tray app running.

### 7.8 Building and releasing
- CI (GitHub Actions) builds the patched `llama-server` from the pinned llama.cpp commit + patch for
  each target triple: `aarch64-apple-darwin` (Metal), `x86_64-apple-darwin`, `x86_64-pc-windows-msvc`
  and `x86_64-unknown-linux-gnu` (CPU only for the beta, see below), renames it with the triple suffix, then
  builds the Tauri bundles: `.dmg` (both Mac architectures), NSIS `.exe` (Windows), AppImage and `.deb`
  (Linux).
- **Windows and Linux ship CPU-only in the beta** (~3 s per capture) — *my call*: Vulkan has never been
  measured and CI can only run the quality gate on CPU. Vulkan builds follow once the bench has run on
  real Windows/Linux GPU hardware; a Vulkan build that fails the gate falls back to CPU. The spike's
  CPU and Metal runs produced identical text on all 20 images both covered, so a CPU gate is meaningful.
- Releases go to the project's public GitHub repository; the Tauri updater reads them.
- **macOS: signed with Jérémy's Developer ID and notarised** (user decision). This keeps one stable code
  identity, so the Screen Recording permission survives updates, and Gatekeeper lets the app open
  without a workaround. CI needs the certificate and an App Store Connect API key as repository secrets,
  which Jérémy adds himself.
- **Windows: unsigned for the beta**, with tester instructions for SmartScreen ("More info" › "Run anyway").
- App id, display name, model manifest URL, update URL and signing settings sit in one config file (G8).

### 7.9 Hosting, licences and attribution
- Code: public GitHub repository `jerefrer/tibetan-screen-ocr`. Model files: public Hugging Face
  repository `frerejeremy/tibetan-ocr-GGUF` (the usual naming for a community conversion). Both are transferable to BDRC organisations later (old URLs redirect), and
  BDRC may prefer to host the GGUF files from the start: Jérémy is checking with BDRC's CTO before the
  first public upload. Nothing in the build depends on the answer beyond the two URLs (G8).
- The model is Apache-2.0: the GGUF repository ships `LICENSE`, BDRC's `NOTICE`, a statement of the
  changes (converted to GGUF; text model quantised to Q4_K_M; vision encoder kept in f16), and
  `base_model: BDRC/tibetan-ocr` in its model card, which calls it an unofficial conversion.
- No BDRC or Yigdzin naming for the app or the repositories, nothing implying endorsement; the About
  window credits "the Yigdzin OCR model by BDRC (Apache-2.0)" and llama.cpp (MIT), with their licences.

### 7.10 Privacy and security
Captures live only in a temporary file deleted after OCR. The server binds to 127.0.0.1 with a per-launch
API key (stock llama-server otherwise accepts any local caller with permissive CORS). Network use: model
download and update check only; both can be pointed elsewhere or disabled in settings.

## 8. Resources

| State | Memory (spike, M1 Max) |
|---|---|
| App idle, engine stopped | target < 60 MB |
| Engine loaded (GPU) | ~2.6 GB peak while reading |
| Engine loaded (CPU only) | ~1.9 GB peak |
| Disk | ~1.1 GB model + ~30–60 MB app and server |

## 9. Quality gate

- Unit tests: preprocessing (inversion decision, scale factor and output size against the values the
  spike's `prep.py` produced for `spike/testset2`), output cleanup, Wylie conversion, manifest checks.
- Bench: run the real pipeline (preprocessing + sidecar) on `spike/testset2` and `spike/testset2b`
  with `spike/testset2/truth.json`, scoring as `spike/score2.py` does (NFD, whitespace ignored, capped
  at 100%, excluding `dark-inverted` and the random controls from the main figure). Gate: mean CER ≤ 4.5%
  and no category worse than the spike by more than 1 point. Run it before every release and on every
  llama.cpp or preprocessing change; CPU is acceptable in CI (~3 s per image).

## 10. Suggested milestones

1. **Engine core on macOS:** pinned patched `llama-server` build, preprocessing in Rust, `ocr` CLI,
   bench passing.
2. **Tray app on macOS:** capture, clipboard, notifications, idle stop, settings, first-run download.
3. **Windows and Linux:** capture paths, shortcuts (incl. Wayland), CI builds of server and bundles.
4. **Beta release:** model repository and manifest, updater, tester instructions, first testers.

## 11. Known limitations and open work

- **Single-line duplication:** 2 of 26 single-line captures still come out duplicated or extended after
  preprocessing. Two output filters (cut to the detected line count; drop lines repeating an earlier
  start) were tried in the spike and made results worse. Open.
- **Sanskrit marks:** nada read as anusvara, halanta dropped, ai and reversed i read as i, the
  Kalachakra monogram reduced. Model-side; report to the model's authors.
- **Position-regime patch:** propose upstream a GGUF metadata key for the image-token position regime,
  so the environment variable and eventually the fork disappear.
- **Vision encoder size:** 880 MB in f16; quantizing it (e.g. Q8) could roughly halve the download if
  the bench holds.
- **Unmeasured:** Vulkan on Windows/Linux GPUs, CPU speed on ordinary laptops, behaviour of the
  Windows clipboard path with clipboard managers.
- **Checkpoint mismatch:** the public model is elie_v8; the web app serves elie_v6. Results can differ
  slightly between the tool and the website.

## 12. Left to the builder

- Rust crate choices (image processing, HTTP client, portal access), project layout, error types.
- How the Wylie conversion is done (a Rust port, or `jsewts` in the UI layer called by the core).
- Context size for `llama-server` (the spike used 8192; 4096 is probably enough), batch sizes,
  backend packaging details (e.g. dynamic backend loading for Vulkan/CPU on one binary).
- Exact tray icons, notification wording, log rotation, temp-file locations.
- The X11 fallback tool order and the clipboard wait timeout on Windows.
