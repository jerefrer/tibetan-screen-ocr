# Changelog

Each version's section is its release notes: the release workflow copies it to the GitHub release and to
the app's update window (`scripts/release-notes.sh`). Write it before tagging; a tag without a section
fails the release. Inside a section, use `###` headings, lists, `**bold**` and `` `code` ``.

## [0.3.2] - 2026-12-12

A fix for windows cut short on macOS 26.

> **Still not ready for new installs.** The OCR model is a one-time download, and the place it downloads from is not published yet. On a Mac that does not already have the model, the first-run download fails. This release is for people who already have the app.

### Fixed

- **The update window no longer cuts off its buttons.** On macOS 26 the title bar covers the top of a window, and the update window, which shrinks to fit when there are no release notes, hid its "Install updates automatically" box and its button during a download or a check. The welcome and About windows had lost the same strip at the bottom; every window now shows all of its content.

## [0.3.1] - 2026-12-12

The app now runs on Intel Macs too, and a slow capture shows that it is being read.

> **Still not ready for new installs.** The OCR model is a one-time download, and the place it downloads from is not published yet. On a Mac that does not already have the model, the first-run download fails. This release is for people who already have the app.

### What's new

- **Intel Macs.** The app is now universal: the same download runs on Apple Silicon and on Intel Macs from 2013 on, with macOS 12 or later. On an Intel Mac the text is read by the processor, in about 10 seconds a capture.
- **"Reading the text…"** When reading takes more than a second (the first capture after the engine starts, and every capture on an Intel Mac), a small pill beside the selection shows that it is under way. It goes away when the text is on the clipboard. It never takes the focus from the app you are working in.

### Fixed

- The text engine in 0.2.0 and 0.3.0 required macOS 26: on macOS 12 to 15 it could not start, and captures failed. It now runs on macOS 12 and later.

## [0.3.0] - 2026-12-11

Updates now come with a window that shows what changed, and the app can install them on its own.

> **Still not ready for new installs.** The OCR model is a one-time download, and the place it downloads from is not published yet. On a Mac that does not already have the model, the first-run download fails. This release is for people who already have the app.

### What's new

- **An update window.** When a new version has been downloaded, a window opens with its release notes, and offers to restart now or later. "Check for updates…" in the menu bar opens it straight away, so you can follow the check and the download.
- **Install updates automatically.** Tick it in the update window, the menu bar or the settings: the app then installs new versions by itself, restarting only when no capture is running and no window is open, and tells you which version is now running.
- **The disk image is notarised too**, so it opens without a warning after a download.

Updating from 0.2.0 still goes through the menu bar item "Restart to update to 0.3.0"; the update window is there from this version on.

## [0.2.0] - 2026-12-11

The first release of the macOS menu bar app: press a shortcut, drag over Tibetan text anywhere on screen, and the recognised text is on your clipboard. Everything runs on your Mac; nothing you capture is sent anywhere.

**Requirements:** a Mac with Apple Silicon (M1 or later), macOS 12 or later.

> **Not ready for new installs yet.** The OCR model is a one-time download, and the place it downloads from is not published yet. On a Mac that does not already have the model, the first-run download fails. This will be fixed in a coming release; until then this release is mainly for testing.

### What's in it

- **Capture from the menu bar or a shortcut** (⌘⌥⇧T by default). Press Esc to cancel a selection.
- **Unicode or Wylie output**, with or without the original line breaks.
- **Feedback after each capture**: a notification, a sound, or both. The app's own sounds are chosen by clicking them, and you can add your own short sounds.
- **The model loads on demand** and is unloaded after 10 minutes without a capture (adjustable), to give the memory back.
- **Signed and notarised** with a Developer ID, and **updates itself**: new versions are offered from the menu bar.
- An event log (never the recognised text) in `~/Library/Caches/tibetan-screen-ocr/`.

### Install

Download the `.dmg` below, open it, and drag Tibetan Screen OCR to Applications. On first use, macOS asks for the Screen Recording permission, which the app needs to read the area you select.

It is an unofficial tool, not made, endorsed or supported by BDRC. It runs the [Yigdzin OCR model by BDRC](https://huggingface.co/BDRC/tibetan-ocr) (Apache-2.0) in [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT). Sounds: CC0, by Kenney and, on Freesound, JeffPearson, Sadiquecat and ciapaqua.
