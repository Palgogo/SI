# Combined gameplay regression pack

One actual native game: a `forAll` question with text→captioned long decoded video,
two player verdicts on the same live helper, text→captioned image explicit answer,
a simple warmup for distinct final scores, theme elimination, hidden distinct
wagers, final text→image question, two private verdicts and atomic scores,
text→captioned image final reveal, then finished/clean shutdown. The 45-second
SMPTE color pattern is newly generated, silent, and deliberately long enough
to observe playback identity across two host actions; no commercial media.
The lunar photograph is the same attributed NASA public-domain still
`../photo-quiz/moon.jpg`; see [its attribution](../photo-quiz/README.md).
The unused final theme verifies elimination. The native run deliberately
chooses Astronomy and does not infer a random fixture selection.

```sh
python3 rust/fixtures/integrated-night/build.py /tmp/combined
SI_MEDIA_PLAYER=/absolute/path/si-media-play xvfb-run -a -s '-screen 0 3840x1200x24' \
  /usr/bin/python3 rust/tools/native-integrated-game.py /path/to/si-host /tmp/combined /tmp/evidence
```

All actions are actual visible native host controls. CI uses real X11 windows
and actual GStreamer-decoded video frames, not a fake playback backend or
injected state. The fixture and screenshots are retained on both success and
failure.
