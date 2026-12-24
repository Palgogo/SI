# Plans

Ideas, not promises. Nothing here is started.

## Next

- [ ] Check with a real projector: the board opens fullscreen on the second screen, sound comes from the speakers.
- [ ] Check phones as buttons with 10 players on one Wi-Fi network.
- [ ] Update to the current upstream version.

## Board on a TV by a short link

Open the board in the browser of a TV or another computer on the same network with a short address and a code, without a cable.
Today the board is available only on the host's own computer, so this needs a safe way to let other devices in.
Open questions: whether TV browsers play the videos, and sound that starts without a click.

## Board without a browser

Show the board in the app's own window instead of Chromium. An embedded WebKit window exists already, but it did not show the start logo in tests.
On Omarchy it also needs `gst-plugins-good` and `gst-libav`, and videos still stay paused with them (checked 2026-12-24).
Smooth 4K video is the main thing to measure.

## Demo in the browser

A public page where anyone can try the board with a small demo pack, for demonstration only.
