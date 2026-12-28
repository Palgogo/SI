**New**

- The package installs the media plugins with the game: `webkit2gtk-4.1`, `gstreamer`, `gst-plugins-base` (Ogg/Opus), `gst-plugins-good`, `gst-plugins-bad` and `gst-libav`. Video and sound in the embedded board window work without installing anything by hand.
- NEXT goes to the next question right away, without waiting for the selection timer.

**Fixed**

- The selection timer settings are kept after an upgrade.

**Updated from upstream**

- YamlDotNet 18, .NET 10 SDK for release builds, SIQuester join frame fix.

**Arch Linux / Omarchy:** download the `.pkg.tar.zst` file and run `sudo pacman -U sigame-bin-*-x86_64.pkg.tar.zst`. Then start SIGame from the app menu.
Keep **Browser** as the board screen.

Not tested yet: phones as buttons and a real projector (a virtual second screen works).
