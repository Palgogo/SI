# Board checks without a second screen

## check.sh: answer options and closing the game

A select question (B is right): the host picks A, presses NEXT, then ends the game.
Both boards (built-in window and browser) are checked by colour:

| Moment | A | B (right) | C, D |
|---|---|---|---|
| Options shown | grey | grey | grey |
| Host picked A | orange | grey | grey |
| After NEXT | orange | green | grey |

On X11 (CI) the host window is checked the same way: every option button is drawn and the host's pick stays
marked after the reveal. After "End game" the browser board must close its own tab
(before 0.1.6 it stayed open with "Connection to SImulator is lost").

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
