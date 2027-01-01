# Board checks without a second screen

## check.sh: answer options and closing the game

Two independent no-score select-question runs (four options, B is correct):

1. Pick wrong A, then press NEXT (the manual reveal/skip regression case).
2. Pick wrong A, then pick B directly, with no NEXT after the choices are shown. The generated SIQ
   includes a synthetic 16:9 image as the explicit answer, so a simple text fallback cannot pass.

Both boards (built-in window and browser) are checked by colour:

| Moment | A | B (right) | C, D |
|---|---|---|---|
| Options shown | grey | grey | grey |
| Host picked A | red | grey | grey |
| After NEXT / direct B | red | green | grey |

In the direct-B scenario the authored marker image must be absent in the first two screenshots and
visible in the left media pane after B. `choice_media.py` builds the image from two solid colour bands;
no external media is needed. On X11 (CI), the host window is required and checked in both guest modes:
every option button is drawn and wrong/right picks remain marked after reveal. After "End game" the
browser board must close its own tab (before 0.1.6 it stayed open with "Connection to SImulator is lost").
The direct-choice screenshots and logs are stored in the `direct/` subdirectory of each board mode.

`test_checks.py` exercises the colour classifier (including overlapping red/orange ranges) and the
synthetic image absence/presence assertion without a virtual screen.

## types.sh: every question type

`types.xml` has one question of each type the packs use: simple, stake, secret, secretPublicPrice, noRisk,
forAll, stakeAll and a final round. The board text is read after every NEXT; for each type the question text
must appear and then its answer. No sound may fail to load (empty sound settings used to request "/sounds/").

## Running

```bash
# Hyprland: a temporary headless monitor, removed at the end
DOTNET_ROOT=~/Projects/sigame/_lab/dotnet tools/linux/vscreen/check.sh --app /path/to/built/app
DOTNET_ROOT=~/Projects/sigame/_lab/dotnet tools/linux/vscreen/types.sh --app /path/to/built/app

# Any other Linux or CI (X11)
dbus-run-session -- xvfb-run -a -s "-screen 0 3840x1080x24" tools/linux/vscreen/check.sh --app /path/to/app
```

`vscreen.sh` runs any host scenario and takes screenshots; the steps are listed at its top.
Example: `vscreen.sh --board browser "START GAME" until:A A shot:chosen NEXT shot:reveal "End game" Yes board-closed`.

CI runs both in the `board` job of `linux-ci.yml` and uploads the screenshots as `board-screenshots`.
