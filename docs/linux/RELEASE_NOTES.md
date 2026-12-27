**Fixed**

- After "End game" the browser board closes itself instead of showing "Connection to SImulator is lost".
- Answer options in the host window: every option is drawn, and the option the host picked stays marked after the reveal, as on the board.
- The board no longer asks for a sound with an empty name on every question ("Audio loading error").

**Checked**

- Every kind of media found in real packs plays on the browser board: H.264 and AV1 10-bit video, MP3 inside MP4, MP4 with the index at the end, MP3 and Opus audio, AVIF, GIF, WebP.
- Every question type: simple, stake, secret, secretPublicPrice, noRisk, forAll, stakeAll, final round.
- CI checks the board on a virtual screen on every change.

**Embedded board window:** it plays media through GStreamer. Without `gst-plugins-good`, `gst-plugins-bad` and `gst-libav` it stops at the first video; the browser board (the default) does not need them.

**Arch Linux / Omarchy:** download the `.pkg.tar.zst` file and run `sudo pacman -U sigame-bin-*-x86_64.pkg.tar.zst`. Then start SIGame from the app menu.
Keep **Browser** as the board screen.

Not tested yet: phones as buttons and a real projector (a virtual second screen works).
