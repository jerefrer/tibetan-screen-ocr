# Changelog

Each version's section is its release notes: the release workflow copies it to the GitHub release and to
the app's update window (`scripts/release-notes.sh`). Write it before tagging; a tag without a section
fails the release. Inside a section, use `###` headings, lists, `**bold**` and `` `code` ``.

## [0.5.2] - 2026-12-26

### Fixed

- On the Mac, notifications no longer showed once the app had asked macOS for the permission, as the welcome guide does. The sound played, but nothing appeared.

### Other

- The app now has a licence: MIT. Its code can be reused freely.
- It also has a website, where you can try the gesture: `jerefrer.github.io/tibetan-screen-ocr`.

## [0.5.1] - 2026-12-26

### What's new

- **Delete the model from Settings.** Settings > OCR model > "Delete…" frees about 1 GB. Moving the app to the trash does not remove the model, so do this first if you uninstall it.
- **The welcome guide shows that updates install automatically**, and lets you turn that off.

### Improved

- **The Settings window is taller, and you can change its height.** It keeps the height you give it.
- Settings > Capture fits on one screen: the preview shows the page and what you will paste side by side.
- On the Mac, "Show the app in" shows its three choices at once: Dock, Menu bar, Both.
- "Reading the text…" follows the cursor: move the mouse to see what is under it. Under Wayland (Linux) it is still a notification.
- "Download again" is gone from Settings > OCR model: delete the model, then download it.

### Fixed

- A selection that cut through a letter could still give rows of signs or invented lines. The app now notices an answer that cannot match the image and reads again without the cut letter.

## [0.5.0] - 2026-12-25

Tibetan Screen OCR is now an app of the Buddhist Digital Resource Center, with a new look and a guide for the first steps.

### What's new

- **A new look**, in BDRC's crimson and gold, the same on macOS, Windows and Linux.
- **Light and dark.** The windows follow the system; Settings > General can set one or the other.
- **A welcome guide.** It installs the model, helps with the Screen Recording permission on the Mac, then gives you a page of Tibetan to try a capture on, and lets you change the shortcut there. On the Mac it also explains the notifications before macOS asks about them. Quit in the middle and it comes back where you left it. Settings > General > "Welcome guide" shows it again.
- **The guide notices when Screen Recording is allowed.** If macOS wants the app restarted first, it offers a button and comes back to the same step.
- **An easier shortcut on the Mac** for new installs: Control+Option+Command+T. If you already use the app, your shortcut does not change. On Windows and Linux it is still Ctrl+Alt+Shift+T.
- **Settings are easier to read**, with a preview of what you will paste and of the notification. About is now a section of Settings, with the log files.
- **In the Dock too, on the Mac.** New installs show the app in the Dock and the menu bar; Settings > General chooses one, the other or both. If you already use the app, it stays in the menu bar only.
- **A shorter menu**: capture, settings, updates, quit. The text format, the line breaks and automatic installs are set in Settings.

### Fixed

- Selecting a few words close to the text, or cutting through a letter, could give the text twice, made-up text, or nothing.

## [0.4.1] - 2026-12-25

The app now runs on Windows, and on Linux in a first version.

### What's new

- **Windows.** An installer for 64-bit Windows 10 and 11. It is not signed with a Windows certificate yet, so SmartScreen warns the first time you run it: click "More info", then "Run anyway". Press Ctrl+Alt+Shift+T, drag over Tibetan text, and the text is on the clipboard, as on the Mac. The text is read by the processor: about 5 seconds a capture on a recent PC, more on an older one.
- **Linux, a first version.** A `.deb` and an AppImage for 64-bit PCs with Ubuntu 22.04 or later (or a distribution as recent). It has been tested less than the Mac and Windows versions, so please report what does not work. Under Wayland, the region is selected with the desktop's own screenshot tool, and where the desktop cannot give the app a shortcut (GNOME), the app shows the command to bind to a key in the keyboard settings. Both update themselves; the `.deb` asks for your password to install an update.
- **Older PCs.** On processors from before 2012, which lack an instruction the vision encoder relies on, the first-run download picks a version of the encoder that runs about 6 times faster there.
- **Automatic installs are on by default.** New installs, and Macs where no setting was ever changed, install updates on their own, restarting only while no capture is running and no window is open. Where settings were already saved, they keep their choice: tick "Install updates automatically" in the settings to turn it on.
- **On Windows and Linux, launching the app again opens Settings**, a way in when the taskbar or the desktop hides the icon.

### Fixed

- The "Reading the text…" pill had a square shadow on older macOS versions; it is round now.
- The text engine's access key is no longer passed on its command line, where other programs on the computer could read it.
- On Linux with GNOME (Ubuntu's desktop), cancelling a capture, with Esc or the close button of the screenshot tool, no longer shows a "No screenshot tool was found" error.

## [0.4.0] - 2026-12-18

Built but never released: its changes went out in 0.4.1.

## [0.3.2] - 2026-12-12

A fix for windows cut short on macOS 26.

> **Update, December 18, 2026: new installs work.** The OCR model is now published. On first run the app downloads it once (about 1.1 GB), then reads captures offline. macOS only for now; Windows and Linux come with the next version.

### Fixed

- **The update window no longer cuts off its buttons.** On macOS 26 the title bar covers the top of a window, and the update window, which shrinks to fit when there are no release notes, hid its "Install updates automatically" box and its button during a download or a check. The welcome and About windows had lost the same strip at the bottom; every window now shows all of its content.

## [0.3.1] - 2026-12-12

The app now runs on Intel Macs too, and a slow capture shows that it is being read.

> **Update, December 18, 2026:** the OCR model is now published, so new installs work. Install the latest version rather than this one.

### What's new

- **Intel Macs.** The app is now universal: the same download runs on Apple Silicon and on Intel Macs from 2013 on, with macOS 12 or later. On an Intel Mac the text is read by the processor, in about 10 seconds a capture.
- **"Reading the text…"** When reading takes more than a second (the first capture after the engine starts, and every capture on an Intel Mac), a small pill beside the selection shows that it is under way. It goes away when the text is on the clipboard. It never takes the focus from the app you are working in.

### Fixed

- The text engine in 0.2.0 and 0.3.0 required macOS 26: on macOS 12 to 15 it could not start, and captures failed. It now runs on macOS 12 and later.

## [0.3.0] - 2026-12-11

Updates now come with a window that shows what changed, and the app can install them on its own.

> **Update, December 18, 2026:** the OCR model is now published, so new installs work. Install the latest version rather than this one.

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
