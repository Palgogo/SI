#!/usr/bin/env python3
"""Real X11 audience regression for the authored NASA photo quiz.

Checks actual player pixels at 1920x1080, 1280x720, 820x640:
one outlined question card, no separator, readable caption, uncropped
native-sized photo, unframed reveal, and no leakage of answer or old media.
"""
import csv
import io
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time

import cv2

binary, output = (Path(arg).resolve() for arg in sys.argv[1:3])
source = Path(__file__).resolve().parents[1] / "fixtures/photo-quiz"
output.mkdir(parents=True, exist_ok=True)
pack = output / "photo-quiz.siq"
sp.run([sys.executable, str(source / "build.py"), str(pack)], check=True)
cv2.setNumThreads(1)


def cmd(*args):
    return sp.check_output(args, stderr=sp.PIPE, text=True, timeout=15)


def geometry(window):
    return {k: int(v) for k, v in (line.split("=", 1) for line in
        cmd("xdotool", "getwindowgeometry", "--shell", window).splitlines()
        if "=" in line) if k in {"WIDTH", "HEIGHT", "X", "Y"}}


def park(window, x, y, w, h):
    cmd("xdotool", "windowsize", window, str(w), str(h))
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        cmd("xdotool", "windowmove", window, str(x), str(y))
        g = geometry(window)
        if abs(g["X"]-x) <= 2 and abs(g["Y"]-y) <= 2 and (g["WIDTH"], g["HEIGHT"]) == (w, h):
            return
        time.sleep(.25)
    raise AssertionError(f"window geometry not confirmed: {g}")


def capture(window, path):
    cmd("xdotool", "windowraise", window)
    g = geometry(window)
    cmd("import", "-window", "root", "-crop",
        f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}", "+repage", str(path))


def window(title):
    for _ in range(150):
        try:
            ids = cmd("xdotool", "search", "--onlyvisible", "--name", title).split()
            if len(ids) == 1:
                return ids[0]
        except sp.CalledProcessError:
            pass
        if process.poll() is not None:
            raise RuntimeError(f"host exited: {process.returncode}")
        time.sleep(.2)
    raise RuntimeError(f"no window {title}")


def norm(value):
    return re.sub(r"[^a-zа-яё0-9]+", "", value.casefold()).translate(
        str.maketrans("асекмортухвн", "acekmoptyxbh"))


def ocr(path, crop=None, langs="rus+eng", psm="11"):
    args = ["convert", str(path)]
    if crop:
        args += ["-crop", crop, "+repage"]
    mask = sp.check_output(args + ["-colorspace", "Gray", "-threshold", "55%", "-negate", "png:-"], timeout=15)
    p = sp.run(["tesseract", "stdin", "stdout", "-l", langs, "--psm", psm, "tsv"],
               input=mask, stdout=sp.PIPE, stderr=sp.PIPE, timeout=15, check=True)
    rows = [r for r in csv.DictReader(io.StringIO(p.stdout.decode()), delimiter="\t")
            if r.get("text", "").strip()]
    return norm(" ".join(r["text"] for r in rows)), rows


def click(label):
    path = output / "control.png"
    for _ in range(20):
        capture(host, path)
        _, rows = ocr(path, langs="eng+rus")
        found = [r for r in rows if norm(r["text"]) == norm(label)]
        if found:
            r = min(found, key=lambda x: (int(x["top"]), int(x["left"])))
            cmd("xdotool", "windowfocus", host)
            cmd("xdotool", "mousemove", "--window", host,
                str(int(r["left"])+int(r["width"])//2), str(int(r["top"])+int(r["height"])//2),
                "click", "1")
            if label != "EXIT":
                cmd("xdotool", "mousemove", "--window", host, "3", "3")
            return
        time.sleep(.3)
    raise AssertionError(f"no host control {label}")


def next_step():
    cmd("xdotool", "windowfocus", host)
    cmd("xdotool", "key", "n")


def match_photo(screen, name):
    """Match substantial full-frame RGB content, including aspect ratio."""
    original = cv2.imread(str(source / name))
    assert original is not None
    h, w = screen.shape[:2]
    frame = cv2.resize(screen, None, fx=.5, fy=.5, interpolation=cv2.INTER_AREA)
    ih, iw = original.shape[:2]
    fh, fw = frame.shape[:2]
    # Include native scale exactly: original JPEG assets must never upscale.
    scale = min(fw/iw, fh/ih, .5)
    best = (0., None)
    while scale * max(ih, iw) >= 95:
        sw, sh = max(1, round(iw*scale)), max(1, round(ih*scale))
        model = cv2.resize(original, (sw, sh), interpolation=cv2.INTER_AREA)
        _, score, _, (x, y) = cv2.minMaxLoc(cv2.matchTemplate(frame, model, cv2.TM_CCOEFF_NORMED))
        candidate = frame[y:y+sh, x:x+sw]
        if float(cv2.absdiff(candidate, model).mean()) < 22 and score > best[0]:
            best = (float(score), [2*x, 2*y, 2*sw, 2*sh])
        if best[0] > .97:
            break
        scale *= .96
    return best


def white_outline_runs(screen):
    """Count near-full-width bright rule bands, not the caption glyphs."""
    h, w = screen.shape[:2]
    stage_y = int(h * .17)
    central = screen[stage_y:, int(w*.04):int(w*.96)]
    bright = ((central > 230).all(axis=2)).mean(axis=1) > .90
    starts = [stage_y+i for i, row in enumerate(bright)
              if row and (i == 0 or not bright[i-1])]
    ends = [stage_y+i for i, row in enumerate(bright)
            if row and (i+1 == len(bright) or not bright[i+1])]
    return [[start, end] for start, end in zip(starts, ends)]


def verify(name, w, h, phrase, image, question, hidden_text, hidden_image=None):
    park(board, 1450, 0, w, h)
    path = output / f"{name}-{w}x{h}.png"
    deadline = time.monotonic()+25
    failure = None
    while time.monotonic() < deadline:
        capture(board, path)
        try:
            screen = cv2.imread(str(path))
            assert screen.shape[:2] == (h, w)
            all_text, _ = ocr(path)
            # Locate the caption in the actual stage independently of header
            # and picture; its glyph height must remain projector-readable.
            assert norm(hidden_text) not in all_text, all_text
            assert ("rightanswer" in all_text) != question, all_text
            outline = white_outline_runs(screen)
            assert len(outline) == (2 if question else 0), outline
            score, box = match_photo(screen, image)
            assert score > .83 and box is not None, (score, box)
            x, y, iw, ih = box
            assert abs((x + iw/2) - w/2) < w*.045, box
            original = cv2.imread(str(source / image))
            assert iw <= original.shape[1]+4 and ih <= original.shape[0]+4, box
            assert x >= 5 and y >= h*.18 and x+iw <= w-5 and y+ih <= h, box
            crop_y = int(h*.18)
            caption_bottom = max(crop_y+30, y-2)
            caption_text, rows = ocr(path, crop=f"{int(w*.90)}x{caption_bottom-crop_y}+{int(w*.05)}+{crop_y}", psm="6")
            assert norm(phrase) in caption_text, (phrase, caption_text, all_text)
            glyph_h = max(int(r["height"]) for r in rows)
            assert glyph_h >= w*.022, (w, glyph_h, caption_text)
            hidden_score = None
            if hidden_image:
                hidden_score, _ = match_photo(screen, hidden_image)
                assert hidden_score < .74, hidden_score
            report = {"resolution":[w,h], "caption":caption_text, "caption_glyph_height":glyph_h,
                      "photo_match":score, "photo_box":box, "outline_runs":outline, "hidden_match":hidden_score}
            path.with_suffix(".json").write_text(json.dumps(report, ensure_ascii=False, indent=2))
            print(name, report, flush=True)
            return
        except AssertionError as error:
            failure = error
            time.sleep(.3)
    raise AssertionError(f"{path.name}: {failure}")


def verify_theme(w, h):
    """The long authored theme must remain whole and readable, not ellipsized."""
    park(board, 1450, 0, w, h)
    path = output / f"theme-label-{w}x{h}.png"
    crop = f"{int(w*.36)}x{int(h*.25)}+{int(w*.02)}+{int(h*.735)}"
    deadline = time.monotonic()+20
    failure = None
    while time.monotonic() < deadline:
        capture(board,path)
        try:
            title,rows=ocr(path,crop=crop,langs="rus",psm="6")
            assert norm("Литература и кино") in title, title
            height=max(int(r["height"]) for r in rows)
            assert height>=w*.022, height
            print("full theme name visible", w,h,title,height,flush=True)
            return
        except AssertionError as error:
            failure=error
            time.sleep(.3)
    raise AssertionError(f"{path.name}: {failure}")


sizes = [(1920,1080), (1280,720), (820,640)]
with (output / "host.log").open("w") as log:
    process = sp.Popen([str(binary), "--selection-seconds", "0", str(pack), "Player 1", "Player 2"],
        env=dict(os.environ, WINIT_UNIX_BACKEND="x11"), stdout=log, stderr=sp.STDOUT)
    try:
        host = window("^SIGame Native Host$")
        park(host, 0, 0, 1100, 720)
        click("OPEN")
        board = window("^SIGame Player Board$")
        for w,h in sizes:
            verify_theme(w,h)
        park(board, 1450, 0, 1280, 720)
        # 200: prompt is text, expected image appears only on actual reveal.
        click("200")
        path = output/"question-no-answer-image.png"
        deadline = time.monotonic()+20
        while True:
            capture(board,path)
            raw,_ = ocr(path)
            if norm("снимок") in raw:
                break
            assert time.monotonic()<deadline, raw
            time.sleep(.3)
        score,_ = match_photo(cv2.imread(str(path)), "earthrise.jpg")
        assert score < .74, score
        assert norm("Восход Земли") not in raw, raw
        next_step()
        for w,h in sizes:
            verify("mixed-answer", w,h, "Восход Земли", "earthrise.jpg", False, "Какая планета")
        click("TABLE")
        # 300 combines the question caption and a different authored photo.
        click("300")
        for w,h in sizes:
            verify("mixed-question", w,h, "Какая планета", "saturn.jpg", True, "Сатурн", "earthrise.jpg")
        next_step()
        path = output/"saturn-reveal.png"
        deadline = time.monotonic()+20
        while True:
            capture(board,path)
            raw,_ = ocr(path)
            if norm("Сатурн") in raw and "rightanswer" in raw:
                break
            assert time.monotonic()<deadline, raw
            time.sleep(.3)
        screen = cv2.imread(str(path))
        assert not white_outline_runs(screen)
        score,_ = match_photo(screen, "saturn.jpg")
        assert score < .74, score
        click("EXIT")
        assert process.wait(timeout=10) == 0
        print("PASS real audience photo layout, answer secrecy and cleanup at three sizes", flush=True)
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=8)
            except sp.TimeoutExpired:
                process.kill()
                process.wait()
