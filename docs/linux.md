# Tibetan Screen OCR on Linux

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
- **Reading indicator.** A slow capture shows a pill beside the cursor under X11. Under Wayland an app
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
