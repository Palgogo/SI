#!/bin/bash
# Drive the SImulator host window and take screenshots of the board without a real second screen.
#
#   vscreen.sh [--board window|browser] [--app DIR] [--pack FILE | --pack-xml content.xml] [--out DIR] STEP...
#
# --board window  - the built-in "Game table" window on a virtual second screen (default)
# --board browser - the board in headless Chromium, screenshots through the DevTools protocol
#
# Where it runs:
#   Hyprland - a temporary headless monitor; the window is moved there and made full screen.
#              Only the running session changes (gone after logout), the config files do not.
#   X11 (CI) - run inside "dbus-run-session -- xvfb-run -s '-screen 0 3840x1080x24'".
#              Without a window manager the app sees one screen, so the board is its 1280x720 window
#              (the same web board in WebKit); the shots are cut out by the window geometry.
#
# Steps:  a host button label (NEXT, A, "START GAME"...), LABEL*N (press N times),
#         until:LABEL (press NEXT until the button LABEL appears),
#         focus:LABEL, key:KEY, keyhold:KEY (X11 only; focus host button, send a key, hold key 1.3 s),
#         shot:NAME (screenshot to OUT/NAME.png; on X11 also the host window to OUT/NAME-host.png), sleep:SEC, list (print the host buttons),
#         board-closed (browser board: fail unless the board tab closed itself),
#         expect:TEXT (browser board: press NEXT until the board shows TEXT), text:NAME (board text to OUT/NAME.txt),
#         record:N[:SEC] (browser board: N x NEXT, waiting SEC; the board text after each press to OUT/record.log,
#         media states, loads and errors to OUT/media.log)
# Every press waits 1.5 s; a missing button is retried for 10 s, then the run fails with the visible buttons.
# On exit (also Ctrl+C) it stops every process it started by PID and removes the virtual monitor.
#
# Needs: python3-gi with Atspi, jq, node, chromium or google-chrome (browser board);
#        Hyprland: grim; X11: xwininfo, ImageMagick (import), WebKitGTK 4.1 (window board),
#        xdotool (focus/key/keyhold steps).
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
PACK_XML=$HERE/options.xml BOARD=window APP=${SIMULATOR_APP:-$ROOT/bin/.Release/SImulator.Avalonia/net10.0} PACK= OUT=$PWD/vscreen-shots
MON=SIGTEST RES=1920x1080 PORT=${VSCREEN_BOARD_PORT:-8094} CDP=${VSCREEN_CDP_PORT:-9334}

while [[ $# -gt 0 && $1 == --* ]]; do
  case $1 in
    --board) BOARD=$2 ;; --app) APP=$2 ;; --pack) PACK=$2 ;; --pack-xml) PACK_XML=$2 ;; --out) OUT=$2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
  shift 2
done

# The app starts in another folder, so relative paths would point elsewhere
[[ -n $PACK ]] && PACK=$(realpath "$PACK")
APP=$(realpath "$APP")
[[ -x $APP/SImulator ]] || { echo "No SImulator in $APP (build SImulator.Avalonia or pass --app)" >&2; exit 2; }
if [[ -n ${HYPRLAND_INSTANCE_SIGNATURE:-} ]]; then ENV=hyprland
elif [[ -n ${DISPLAY:-} ]]; then ENV=x11
else echo "Needs Hyprland or an X display (xvfb-run)" >&2; exit 2; fi
CHROME=$(command -v chromium || command -v google-chrome || command -v chromium-browser || true)

mkdir -p "$OUT"
RUN=$(mktemp -d /tmp/sigame-vscreen.XXXX)
APP_PID= CHR_PID= CDP_PID= MON_MADE= BOARD_GEO=

cleanup() {
  set +e
  [[ -n $CDP_PID ]] && kill "$CDP_PID" 2>/dev/null
  [[ -n $CHR_PID ]] && kill -- "-$CHR_PID" 2>/dev/null
  [[ -n $APP_PID ]] && kill "$APP_PID" 2>/dev/null
  for pid in $APP_PID $CHR_PID; do
    for _ in $(seq 20); do kill -0 "$pid" 2>/dev/null || break; sleep 0.25; done
    kill -0 "$pid" 2>/dev/null && echo "pid $pid still running" >&2
  done
  [[ -n $MON_MADE ]] && hyprctl output remove "$MON" >/dev/null
  [[ -n ${KEEP_LOG:-} ]] && cp "$RUN/log" "$OUT/simulator.log" 2>/dev/null
  [[ -f $RUN/media.log ]] && cp "$RUN/media.log" "$OUT/media.log"
  rm -rf "$RUN"
}
trap cleanup EXIT INT TERM

if [[ -z $PACK ]]; then
  # The default pack: one select question, options A-D, B is right
  PACK=$RUN/options.siq
  python3 - "$PACK_XML" "$PACK" <<'EOF'
import sys, zipfile
with zipfile.ZipFile(sys.argv[2], "w") as z:
    z.write(sys.argv[1], "content.xml")
    z.writestr("[Content_Types].xml", '<?xml version="1.0" encoding="utf-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="si/xml" /></Types>')
EOF
fi

# Screens in the app: real monitors (primary first), "Window", "Browser"
if [[ $BOARD == window && $ENV == hyprland ]]; then
  hyprctl output create headless "$MON" >/dev/null; MON_MADE=1; sleep 1
  # Scale 1: with the default scale 2 the board is laid out larger than its window
  hyprctl eval "hl.monitor({ output = '$MON', mode = '$RES@60', position = 'auto', scale = 1 })" >/dev/null
  sleep 0.5
  SCREEN=1
elif [[ $BOARD == window ]]; then
  # One X screen: index 1 is "Window", a 1280x720 board window; the shots are cut out by its geometry
  SCREEN=1
elif [[ $ENV == hyprland ]]; then
  SCREEN=$(( $(hyprctl monitors -j | jq length) + 1 ))
else
  SCREEN=$(( $(xrandr --listmonitors | head -1 | awk '{print $2}') + 1 ))
fi

mkdir -p "$RUN/data/Khil-soft/SImulator/Settings"
# An individual scenario can disable/override random selection for exact keyboard assertions.
selection_setting=
if [[ -n ${VSCREEN_SELECTION_TIME:-} ]]; then
  [[ $VSCREEN_SELECTION_TIME =~ ^(0|[1-9][0-9]*)$ ]] || { echo "Invalid VSCREEN_SELECTION_TIME" >&2; exit 2; }
  selection_setting=",\"SelectionTime\":$VSCREEN_SELECTION_TIME"
fi
echo "{\"ScreenNumber\":$SCREEN,\"PlayerCount\":0$selection_setting}" > "$RUN/data/Khil-soft/SImulator/Settings/user.config"
printf '#!/bin/bash\necho "$1" > %s/url\n' "$RUN" > "$RUN/opener"; chmod +x "$RUN/opener"
cat > "$RUN/go.sh" <<EOF
#!/bin/bash
${DOTNET_ROOT:+export DOTNET_ROOT=$DOTNET_ROOT}
export XDG_DATA_HOME=$RUN/data XDG_CACHE_HOME=$RUN/cache TMPDIR=$RUN
export SIMULATOR_BOARD_PORT=$PORT SIMULATOR_BOARD_OPENER=$RUN/opener
echo \$\$ > $RUN/pid
exec "$APP/SImulator" "$PACK" > $RUN/log 2>&1
EOF
chmod +x "$RUN/go.sh"

if [[ $ENV == hyprland ]]; then
  hyprctl eval "hl.exec_cmd('$RUN/go.sh', { workspace = '7 silent' })" >/dev/null
else
  "$RUN/go.sh" &
fi
for _ in $(seq 40); do [[ -s $RUN/pid ]] && break; sleep 0.5; done
APP_PID=$(cat "$RUN/pid")

press() {
  local try
  for try in $(seq 10); do
    kill -0 "$APP_PID" 2>/dev/null || { echo "SImulator exited:" >&2; tail -5 "$RUN/log" >&2; return 1; }
    "$HERE/ui.py" "$APP_PID" "$1" "${@:2}" > "$RUN/ui.out" 2>&1 && return 0
    sleep 1
  done
  echo "No host button '$1': $(tail -2 "$RUN/ui.out")" >&2
  return 1
}

# The host window is ready when its START GAME button is visible over AT-SPI
for _ in $(seq 60); do "$HERE/ui.py" "$APP_PID" list 2>/dev/null | grep -q "START GAME" && break; sleep 0.5; done
echo "SImulator pid $APP_PID, $ENV, board: $BOARD, shots: $OUT"

board_geo() {
  # The app moves its window after showing it, so the geometry is read again before every shot
  BOARD_GEO=$(xwininfo -root -tree | grep '"Game table"' | grep -oE '[0-9]+x[0-9]+\+-?[0-9]+\+-?[0-9]+' | head -1)
  [[ -n $BOARD_GEO ]]
}

place_board() {
  if [[ $ENV == x11 ]]; then
    for _ in $(seq 20); do board_geo && break; sleep 0.5; done
    [[ -n $BOARD_GEO ]] || { echo "No Game table window" >&2; return 1; }
    sleep 2; board_geo
    echo "board window $BOARD_GEO"
    return
  fi
  # Wayland does not let the app pick the monitor, so the script moves the window itself
  local addr ws
  for _ in $(seq 20); do
    addr=$(hyprctl clients -j | jq -r ".[] | select(.pid==$APP_PID and .title==\"Game table\") | .address")
    [[ -n $addr ]] && break; sleep 0.5
  done
  [[ -n $addr ]] || { echo "No Game table window" >&2; return 1; }
  ws=$(hyprctl monitors -j | jq -r ".[] | select(.name==\"$MON\") | .activeWorkspace.id")
  hyprctl eval "hl.dispatch(hl.dsp.window.move({ workspace = '$ws', window = 'address:$addr', follow = false }))" >/dev/null
  hyprctl eval "hl.dispatch(hl.dsp.window.fullscreen({ window = 'address:$addr' }))" >/dev/null || true
  sleep 1
  hyprctl clients -j | jq -r ".[] | select(.address==\"$addr\") | \"board on workspace \(.workspace.name), size \(.size)\""
}

start_browser() {
  [[ -n $CHROME ]] || { echo "No chromium or google-chrome" >&2; return 1; }
  for _ in $(seq 20); do [[ -s $RUN/url ]] && break; sleep 0.5; done
  [[ -s $RUN/url ]] || { echo "The app did not open the browser board" >&2; return 1; }
  setsid "$CHROME" --headless=new --window-size=1280,720 --no-first-run --autoplay-policy=no-user-gesture-required ${CI:+--no-sandbox} --remote-debugging-port=$CDP --user-data-dir="$RUN/chromium" "$(cat "$RUN/url")" > "$RUN/chromium.log" 2>&1 &
  CHR_PID=$!
  for _ in $(seq 120); do
    curl -s "http://127.0.0.1:$CDP/json/list" >/dev/null && break
    kill -0 "$CHR_PID" 2>/dev/null || { echo "Chromium exited:" >&2; tail -5 "$RUN/chromium.log" >&2; return 1; }
    sleep 0.25
  done
  VS_DIR=$RUN VS_CDP_PORT=$CDP node "$HERE/board-cdp.mjs" > "$RUN/cdp.log" 2>&1 &
  CDP_PID=$!
  for _ in $(seq 20); do [[ -f $RUN/ready ]] && break; sleep 0.5; done
  [[ -f $RUN/ready ]] || { echo "The browser board did not load: $(cat "$RUN/cdp.log")" >&2; return 1; }
  sleep 2
  echo "board in headless Chromium: $(cut -d'#' -f1 "$RUN/url")"
}

board_text() {
  [[ $BOARD == browser ]] || { echo "expect: needs --board browser" >&2; exit 2; }
  rm -f "$RUN/text-now.txt"; touch "$RUN/req-text-now"
  for _ in $(seq 20); do [[ -f $RUN/text-now.txt ]] && break; sleep 0.25; done
  mv "$RUN/text-now.txt" "$1" 2>/dev/null || : > "$1"
}

shot() {
  if [[ $BOARD == browser ]]; then
    touch "$RUN/req-$1"
    for _ in $(seq 20); do [[ -f $RUN/$1.png ]] && break; sleep 0.25; done
    mv "$RUN/$1.png" "$OUT/$1.png"
  elif [[ $ENV == hyprland ]]; then
    grim -o "$MON" "$OUT/$1.png"
  else
    board_geo || { echo "No Game table window" >&2; return 1; }
    import -window root "$RUN/root.png"
    convert "$RUN/root.png" -crop "$BOARD_GEO" +repage "$OUT/$1.png"
    [[ -n ${KEEP_LOG:-} ]] && convert "$RUN/root.png" -resize 50% "$OUT/$1-whole.png"
  fi
  # X11 also captures the host for both guest modes (the browser guest is headless).
  # Missing host shots are a test failure: otherwise the check silently skipped them.
  if [[ $ENV == x11 ]]; then
    local host
    host=$(xwininfo -root -tree | grep '"SImulator 0\.' | grep -oE '[0-9]+x[0-9]+\+-?[0-9]+\+-?[0-9]+' | head -1) || true
    [[ -n $host ]] || { echo "No SImulator host window" >&2; return 1; }
    [[ $BOARD != browser ]] || import -window root "$RUN/root.png"
    convert "$RUN/root.png" -crop "$host" +repage "$OUT/$1-host.png"
  fi
  echo "shot $OUT/$1.png"
}

started=
for step in "$@"; do
  case $step in
    shot:*) shot "${step#shot:}" ;;
    sleep:*) sleep "${step#sleep:}" ;;
    focus:*)
      [[ $ENV == x11 ]] && command -v xdotool >/dev/null || { echo "focus needs X11 and xdotool" >&2; exit 2; }
      # Focus the native host (the browser guest is headless; the WebKit guest may be frontmost).
      host_id=$(xdotool search --onlyvisible --name '^SImulator 0\.' | head -1)
      [[ -n $host_id ]] || { echo "No SImulator host window" >&2; exit 1; }
      xdotool windowfocus --sync "$host_id"
      press "${step#focus:}" --focus; sleep .2
      echo "focused ${step#focus:}"
      ;;
    key:*|keyhold:*)
      [[ $ENV == x11 ]] && command -v xdotool >/dev/null || { echo "key needs X11 and xdotool" >&2; exit 2; }
      key=${step#*:}; [[ $key == Space ]] && key=space
      if [[ $step == keyhold:* ]]; then
        xdotool keydown "$key"; sleep 1.3; xdotool keyup "$key"
      else
        xdotool key --clearmodifiers "$key"
      fi
      sleep 1.5; echo "sent $step"
      ;;
    board-closed)
      # The browser board must close its own tab when the game ends
      for n in $(seq 20); do
        curl -s "http://127.0.0.1:$CDP/json/list" | grep -q '/webtable/' || break
        [[ $n == 20 ]] && { echo "FAIL the browser board is still open" >&2; exit 1; }
        sleep 0.25
      done
      echo "board closed"
      ;;
    record:*)
      # Browser board: press NEXT N times, saving the board text after each press to OUT/record.log
      # record:N or record:N:SEC (wait SEC after each press, default 1.2); the browser board also logs its media state
      spec=${step#record:}; count=${spec%%:*}; wait=1.2; [[ $spec == *:* ]] && wait=${spec#*:}
      for n in $(seq "$count"); do
        press NEXT; sleep "$wait"
        board_text "$RUN/now.txt"; touch "$RUN/req-media-now"
        printf '%s\t%s\t%s\n' "$n" "$(date +%s%3N)" "$(tr '\n' ' ' < "$RUN/now.txt")" >> "$OUT/record.log"
      done
      echo "recorded $count x NEXT"
      ;;
    text:*) board_text "$OUT/${step#text:}.txt"; echo "text ${step#text:}: $(tr '\n' '|' < "$OUT/${step#text:}.txt" | cut -c1-120)" ;;
    expect:*)
      # Browser board: press NEXT until the board text contains TEXT (at most 15 times)
      want=${step#expect:}
      for n in $(seq 16); do
        board_text "$RUN/now.txt"
        echo "--- NEXT x$((n - 1)), want '$want'" >> "$OUT/board-text.log"; cat "$RUN/now.txt" >> "$OUT/board-text.log"
        grep -qF -- "$want" "$RUN/now.txt" && break
        [[ $n == 16 ]] && { echo "FAIL the board never showed '$want' (see $OUT/board-text.log)" >&2; exit 1; }
        press NEXT; sleep 1.5
      done
      echo "board shows '$want' after $((n - 1)) x NEXT"
      ;;
    list) echo "buttons: $("$HERE/ui.py" "$APP_PID" list | grep -vE 'Viewbox|Thumb|RepeatButton' | cut -d'|' -f2- | paste -sd,)" ;;
    until:*)
      want=${step#until:}
      for n in $(seq 25); do
        "$HERE/ui.py" "$APP_PID" list 2>/dev/null | grep -qx "button | $want" && break
        [[ $n == 25 ]] && { echo "No button '$want' after 24 x NEXT" >&2; exit 1; }
        press NEXT; sleep 1.5
      done
      echo "NEXT until $want: $((n - 1)) presses"
      ;;
    *)
      label=${step%\*[0-9]*}; times=1
      [[ $step == *\*[0-9]* ]] && times=${step##*\*}
      for _ in $(seq "$times"); do press "$label"; sleep 1.5; done
      echo "pressed $label x$times"
      if [[ -z $started && $label == "START GAME" ]]; then
        started=1
        if [[ $BOARD == window ]]; then place_board; else start_browser; fi
      fi
      ;;
  esac
done
