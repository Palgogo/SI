**New**

- **Board volume and sound test:** the board has its own volume (0-300%) and a sound test, before and during the game.

**Fixed**

- The board no longer plays about 20 dB too quietly: it no longer shares the volume remembered for ordinary Chromium.
- Round timeout and the optional question and button sounds now play on Linux (PipeWire `pw-play`, or `paplay` / `ffplay`).
- The app closes on `kill`, logout or system shutdown, also during a game, and saves its settings.
- Settings are saved in the right folder on a fresh system where `~/.local/share` does not exist yet.

**Arch Linux / Omarchy:** download the `.pkg.tar.zst` file and run `sudo pacman -U sigame-bin-*-x86_64.pkg.tar.zst`. Then start SIGame from the app menu.
Keep **Browser** as the board screen.

Not tested yet: phones as buttons and a real projector (a virtual second screen works).

[Guide](https://github.com/Palgogo/SI/blob/linux/docs/linux/README.md) · [Инструкция](https://github.com/Palgogo/SI/blob/linux/docs/linux/README.ru.md)
