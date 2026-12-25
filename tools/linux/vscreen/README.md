# Board check without a second screen

`check.sh` opens a select question (B is right), lets the host pick A, presses NEXT and checks the option
colours on screenshots of both boards:

| Moment | A | B (right) |
|---|---|---|
| Options shown | grey | grey |
| Host picked A | orange | grey |
| After NEXT | orange | green |

```bash
# Hyprland: a temporary headless monitor, removed at the end
DOTNET_ROOT=~/Projects/sigame/_lab/dotnet tools/linux/vscreen/check.sh --app /path/to/built/app

# Any other Linux or CI (X11)
dbus-run-session -- xvfb-run -a -s "-screen 0 3840x1080x24" tools/linux/vscreen/check.sh --app /path/to/app
```

`vscreen.sh` runs any host scenario and takes screenshots; see the comment at its top.
Example: `vscreen.sh --board browser "START GAME" until:A A shot:chosen NEXT shot:reveal`.

CI runs the check in the `board` job of `linux-ci.yml` and uploads the screenshots as `board-screenshots`.
