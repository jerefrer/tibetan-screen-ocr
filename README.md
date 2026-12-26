<p align="center">
  <img src="src-tauri/icons/icon.png" width="120" height="120" alt="">
</p>

<h1 align="center">Tibetan Screen OCR</h1>

<p align="center">
  <strong>Copy Tibetan from anything on your screen.</strong><br>
  Drag over the text in a PDF, a picture or a video, then paste it anywhere as real text.<br>
  Free, and it works offline.
</p>

<p align="center">
  <a href="https://github.com/jerefrer/tibetan-screen-ocr/releases/latest"><b>Download</b></a>
  ·
  <a href="https://jerefrer.github.io/tibetan-screen-ocr/">Website</a>
  ·
  <a href="CHANGELOG.md">What changed</a>
  ·
  macOS · Windows · Linux
</p>

<p align="center">
  <a href="https://jerefrer.github.io/tibetan-screen-ocr/"><img src="site/images/og.png" width="860" alt="A Tibetan page with its first line selected, under the words: Copy Tibetan from anything on your screen"></a>
</p>

An app of the [Buddhist Digital Resource Center](https://www.bdrc.io) (BDRC).

## How it works

1. Press the shortcut: <kbd>⌃</kbd> <kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>T</kbd> on a Mac, <kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>Shift</kbd> <kbd>T</kbd> on Windows and Linux. You can change it.
2. Drag over the Tibetan text.
3. Paste.

It reads what the screen shows, so it also works where copying does not: PDFs made with fonts older than Unicode,
which copy as `<è0<-%,-*0<-%+-`, pictures, subtitles, and websites that do not let you select their text.

## What it does

- **Tibetan script or Wylie**, with the line breaks of the page or on one line.
- **Private.** The reading happens on your computer: nothing you capture is sent anywhere, there is no account and there are
  no usage statistics. The app goes online only to download its model, once, and to look for new versions, which you can turn off.
- **Printed and cursive styles.** In our tests on screen captures in 26 typefaces, about 97 characters out of 100 were right.
  Check Sanskrit mantras: their rarer signs are sometimes missed.
- **Light on memory.** The model loads when you capture, and leaves after ten minutes without a capture (you choose how long).
- **A notification or a sound** when the text is ready, and light and dark windows.

It is made for text on a screen. For scanned books and pechas, use [BDRC's OCR website](https://ocr.bdrc.io).

<p align="center">
  <img src="site/images/settings-capture.png" width="700" alt="Settings, Capture: a preview of the selection beside the text to paste, the shortcut, the choice between Tibetan Unicode and Wylie, and line breaks">
</p>

## Install

Get the file for your system from the [latest release](https://github.com/jerefrer/tibetan-screen-ocr/releases/latest):

| System | File | Needs |
|---|---|---|
| macOS | `…_universal.dmg` | macOS 12 or later, Apple silicon or Intel |
| Windows | `…_x64-setup.exe` | Windows 10 or 11, 64-bit |
| Linux, a first version | `…_amd64.AppImage` or `…_amd64.deb` | Ubuntu 22.04 or later, or a similar system; see [Linux](docs/linux.md) |

The first time, a guide helps you install the reading model (about 1.1 GB) and try a capture. After that the app works
offline and keeps itself up to date.

- **Windows says it protected your PC?** Choose "More info", then "Run anyway": the installer is not signed yet.
- **Speed:** about a second for a capture on a Mac with Apple silicon, 5 to 15 seconds on the other computers we tried.
- **Uninstalling?** Delete the model first, in Settings > OCR model: moving the app to the trash does not remove it.

Something missing or wrong? [Tell us](https://github.com/jerefrer/tibetan-screen-ocr/issues).

## For developers

- [Building, testing and releasing](docs/development.md)
- [The command line](docs/command-line.md), which reads image files
- [Notes for Linux](docs/linux.md)
- [Why things are the way they are](DECISIONS.md)

## Licence and credits

The app is under the [MIT licence](LICENSE). What it uses keeps its own:

- The [Yigdzin OCR model](https://huggingface.co/BDRC/tibetan-ocr) by BDRC (Apache-2.0), [converted to GGUF](https://huggingface.co/frerejeremy/tibetan-ocr-GGUF).
- [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT), with a small patch for the model's image-token positions (`third_party/llama.cpp/`).
- Fonts under the SIL Open Font License: Jomolhari, Source Serif 4 and, on the website, Source Sans 3.
- Capture sounds (CC0) by [Kenney](https://kenney.nl) and, on [Freesound](https://freesound.org), JeffPearson, Sadiquecat and
  ciapaqua (`src-tauri/sounds/CREDITS.md`).
