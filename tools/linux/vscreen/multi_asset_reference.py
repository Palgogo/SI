#!/usr/bin/env python3
"""Actual unmodified C# SImulator multi-asset board visual reference."""
import csv
import io
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile
import time

import cv2

binary, fixtures, output = (Path(arg).resolve() for arg in sys.argv[1:])
output.mkdir(parents=True, exist_ok=True)
ui = Path(__file__).with_name("ui.py")
cv2.setNumThreads(1)


def cmd(*args):
    return sp.check_output(args, stderr=sp.PIPE, text=True, timeout=15)


def geom(win):
    return {k: int(v) for k, v in (line.split("=", 1) for line in
        cmd("xdotool", "getwindowgeometry", "--shell", win).splitlines() if "=" in line)
        if k in {"WIDTH", "HEIGHT", "X", "Y"}}


def wait_window(name):
    for _ in range(150):
        try:
            visible = cmd("xdotool", "search", "--onlyvisible", "--name", name).split()
            if visible:
                return visible[0]
        except sp.CalledProcessError:
            pass
        assert process.poll() is None, "original exited early"
        time.sleep(.2)
    raise AssertionError(f"window missing: {name}")


def park(win, x, y, w, h):
    cmd("xdotool", "windowsize", win, str(w), str(h))
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        cmd("xdotool", "windowmove", win, str(x), str(y))
        g = geom(win)
        if (g["WIDTH"], g["HEIGHT"]) == (w, h) and abs(g["X"]-x) <= 2 and abs(g["Y"]-y) <= 2:
            return
        time.sleep(.2)
    raise AssertionError(g)


def capture(win, path):
    cmd("xdotool", "windowraise", win)
    g = geom(win)
    cmd("import", "-window", "root", "-crop",
        f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}", "+repage", str(path))


def norm(value):
    return re.sub(r"[^a-z0-9]+", "", value.lower())


def ocr(path, bounds=None, *, dark=True, psm=11, tsv=False, scale=1):
    image = cv2.imread(str(path))
    if bounds:
        x, y, w, h = bounds
        image = image[y:y+h, x:x+w]
    gray = cv2.cvtColor(image, cv2.COLOR_BGR2GRAY)
    threshold = cv2.THRESH_BINARY_INV if dark else cv2.THRESH_BINARY
    mask = cv2.threshold(gray, 140, 255, threshold)[1]
    if scale != 1:
        mask = cv2.resize(mask, None, fx=scale, fy=scale, interpolation=cv2.INTER_CUBIC)
    ok, png = cv2.imencode(".png", mask)
    assert ok
    args = ["tesseract", "stdin", "stdout", "-l", "eng", "--psm", str(psm)]
    if tsv:
        args.append("tsv")
    text = sp.run(args, input=png.tobytes(), stdout=sp.PIPE, stderr=sp.PIPE,
                  timeout=15, check=True).stdout.decode()
    if not tsv:
        return text.strip()
    rows = [r for r in csv.DictReader(io.StringIO(text), delimiter="\t") if r.get("text", "").strip()]
    return " ".join(r["text"] for r in rows), rows


def original_click(label):
    for _ in range(20):
        result = sp.run([str(ui), str(process.pid), label], stdout=sp.PIPE,
                        stderr=sp.PIPE, timeout=15, text=True)
        if result.returncode == 0 and result.stdout.strip() == "ok":
            return
        time.sleep(.3)
    raise AssertionError((label, result.stdout, result.stderr))


def table(price):
    """Unique one-theme fixture: never issue NEXT on actual random-question state."""
    deadline = time.monotonic() + 60
    hostpath, boardpath = output/"table-probe-host.png", output/"table-probe-board.png"
    while time.monotonic() < deadline:
        capture(host, hostpath)
        capture(board, boardpath)
        h, w = cv2.imread(str(hostpath)).shape[:2]
        hint = ocr(hostpath, (round(w*.43), round(h*.925), round(w*.24), round(h*.056)),
                   dark=True, psm=7, scale=3)
        seen = ocr(boardpath)
        controls = cmd(str(ui), str(process.pid), "list").splitlines()
        ready = "randomquestion" in norm(hint)
        grid = "formats1" in norm(seen) and sum(str(p) in seen for p in (100, 200, 300, 400)) >= 2
        if ready and grid and controls.count(f"button | {price}") == 1:
            print("TABLE", price, hint, seen, flush=True)
            original_click(str(price))
            return
        if not grid and "spaceor" in norm(hint):
            original_click("NEXT")
            time.sleep(1.0)
        else:
            time.sleep(.2)
    raise AssertionError((price, hint, seen, controls))


def box(path, asset):
    screen = cv2.imread(str(path))
    screen = cv2.resize(screen, None, fx=.5, fy=.5, interpolation=cv2.INTER_AREA)
    h, w = screen.shape[:2]
    template = cv2.imread(str(fixtures/"assets"/asset))
    th, tw = template.shape[:2]
    scale = min(w/tw, h/th)
    best = (-1., None)
    while scale * max(th, tw) >= 38:
        width, height = round(tw*scale), round(th*scale)
        if min(width,height) >= 18 and width <= w and height <= h:
            resized = cv2.resize(template, (width,height), interpolation=cv2.INTER_AREA)
            _, score, _, (x,y) = cv2.minMaxLoc(cv2.matchTemplate(screen, resized, cv2.TM_CCOEFF_NORMED))
            error = float(cv2.absdiff(screen[y:y+height,x:x+width], resized).mean())
            if error < 25 and score > best[0]:
                best = (float(score), [x*2,y*2,width*2,height*2])
        scale *= .94
    return {"score": best[0], "box": best[1]}


Q = ("left question.png", "right question.jpg")
A = ("left answer.jpg", "right answer.png")


def observe(name, assets, hidden, *, caption=None, order=None, attempts=8, require=True):
    hostpath, boardpath = output/(name+"-host.png"), output/(name+"-board.png")
    last = {}
    for _ in range(attempts):
        capture(board, boardpath)
        capture(host, hostpath)
        raw, rows = ocr(boardpath, tsv=True)
        host_raw = ocr(hostpath, dark=False)
        found = {asset: box(boardpath, asset) for asset in assets}
        absent = {asset: box(boardpath, asset) for asset in hidden}
        last = {"board_ocr": raw, "host_ocr": host_raw, "images": found, "hidden_assets": absent,
                "caption": caption, "order": order}
        if all(r["score"] >= .84 and r["box"] for r in found.values()) and all(r["score"] < .80 for r in absent.values()):
            boxes = [found[asset]["box"] for asset in assets]
            centers = [(x+w/2, y+h/2) for x,y,w,h in boxes]
            x,y,w,h = boxes[0]; a,b,c,d = boxes[1]
            overlap = max(0,min(x+w,a+c)-max(x,a)) * max(0,min(y+h,b+d)-max(y,b))
            okay = overlap < .06 * min(w*h, c*d)
            if order in ("horizontal", "before"):
                okay &= centers[0][0] < centers[1][0] and abs(centers[0][1]-centers[1][1]) < 160
            if caption:
                words = [r for r in rows if norm(r["text"]) == "caption"]
                if not words or norm(caption) not in norm(raw):
                    okay = False
                else:
                    cy = int(words[0]["top"])+int(words[0]["height"])/2
                    last["caption_y"] = cy
                    if order == "between":
                        okay &= centers[0][1] < cy < centers[1][1]
                    elif order == "before":
                        okay &= cy < min(c[1] for c in centers)
            if okay:
                (output/(name+".json")).write_text(json.dumps(last, indent=2))
                print(name, last, flush=True)
                return True
        time.sleep(.25)
    (output/(name+".json")).write_text(json.dumps(last, indent=2))
    if require:
        raise AssertionError((name, last))
    return False


def reveal(name, assets, hidden, **kwargs):
    # Check concrete image regions before any further progression. Once
    # actual answer media is announced or a reveal is shown, do not click
    # NEXT while WebKit is loading it (would skip the explicit answer).
    for step in range(8):
        if observe(name, assets, hidden, attempts=2, require=False, **kwargs):
            return
        evidence = json.loads((output/(name+".json")).read_text())
        board_text = norm(evidence["board_ocr"])
        if "formats1" in board_text and sum(str(p) in board_text for p in (100,200,300,400)) >= 2:
            raise AssertionError(f"returned to table before confirmed original reveal {name}: {evidence}")
        current_preview = ocr(output/(name+"-host.png"), (0, 76, 550, 108),
                              dark=False, psm=6, scale=2)
        started = "rightanswer" in board_text or any(norm(asset) in norm(current_preview) for asset in assets)
        if started:
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                if observe(name, assets, hidden, attempts=1, require=False, **kwargs):
                    return
            raise AssertionError(f"original announced explicit answer but did not render all assets: {name}")
        hint_path = output/"reveal-next-probe.png"
        capture(host, hint_path)
        h, w = cv2.imread(str(hint_path)).shape[:2]
        hint = ocr(hint_path, (round(w*.43), round(h*.925), round(w*.24), round(h*.056)),
                   dark=True, psm=7, scale=3)
        if "randomquestion" in norm(hint):
            raise AssertionError(f"refusing random NEXT before exact reveal {name}: {hint}")
        original_click("NEXT")
        time.sleep(1.0)
    raise AssertionError(f"missing original reveal {name}")


def run_case(price, port):
    global process, host, board
    # Separate actual original game instances avoid cross-question WebKit
    # image cache state. The original reused-asset sequence was preserved in
    # the initial failed CI artifact; see run 52020143485 (no hidden skips).
    with tempfile.TemporaryDirectory(prefix="original-multi-asset-") as tmp, (output/f"original-{price}.log").open("w") as log:
        data = Path(tmp)/"data"
        settings = data/"Khil-soft/SImulator/Settings"
        settings.mkdir(parents=True)
        (settings/"user.config").write_text('{"ScreenNumber":1,"PlayerCount":2,"SelectionTime":0}')
        env = dict(os.environ, XDG_DATA_HOME=str(data), XDG_CACHE_HOME=str(Path(tmp)/"cache"),
                   TMPDIR=tmp, SIMULATOR_BOARD_PORT=str(port))
        process = sp.Popen([str(binary), str(fixtures/"multi-asset-matrix.siq")],
                           env=env, stdout=log, stderr=sp.STDOUT)
        try:
            host = wait_window(r"^SImulator 0\.")
            original_click("START GAME")
            board = wait_window("^Game table$")
            park(host, 0, 0, 1100, 720)
            park(board, 1200, 0, 1280, 720)
            table(price)
            if price == 100:
                observe("01-original-question-pair", Q, A, order="horizontal", attempts=20)
                reveal("02-original-answer-pair", A, Q, order="horizontal")
            else:
                observe("03-original-caption-between", Q, A, caption="Caption between two pictures",
                        order="between", attempts=20)
                reveal("04-original-caption-before-pair", A, Q,
                       caption="Caption before two answer pictures", order="before")
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=8)
                except sp.TimeoutExpired:
                    process.kill()
                    process.wait()


run_case(100, 8094)
run_case(400, 8095)
print("PASS unmodified C# actual board simultaneous two-image and caption/audio fixture", flush=True)
