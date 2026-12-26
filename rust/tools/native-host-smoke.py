#!/usr/bin/env python3
"""Exercise the actual X11 native host, with OCR assertions on rendered pixels.

Run inside an isolated Xvfb session. No application state injection, test-only
view, replay or browser. The SIQ is opened by the release binary.
"""
import csv
import io
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import unicodedata
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo
from xvfb_startup import mark_host_window, record_pre_window_exit

binary = Path(sys.argv[1]).resolve()
output = Path(sys.argv[2]).resolve()
output.mkdir(parents=True, exist_ok=True)
source = Path(__file__).resolve().parents[1] / "fixtures" / "host-text"
pack = output / "host-text.siq"
with ZipFile(pack, "w", compression=ZIP_DEFLATED) as archive:
    for name in ("content.xml", "[Content_Types].xml"):
        info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.compress_type = ZIP_DEFLATED
        archive.writestr(info, (source / name).read_bytes())


def cmd(*args):
    return subprocess.check_output(args, text=True, timeout=15, stderr=subprocess.PIPE)



def park(window, x, y, width=None, height=None):
    if width and height:
        cmd("xdotool", "windowsize", window, str(width), str(height))
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        cmd("xdotool", "windowmove", window, str(x), str(y))
        geometry = dict(line.split("=", 1) for line in cmd("xdotool", "getwindowgeometry", "--shell", window).splitlines() if "=" in line)
        if abs(int(geometry["X"])-x) <= 2 and abs(int(geometry["Y"])-y) <= 2 and (
                width is None or (int(geometry["WIDTH"]) == width and int(geometry["HEIGHT"]) == height)):
            print("window geometry", window, geometry, flush=True)
            return
        time.sleep(0.25)
    raise AssertionError(f"window did not move/resize: {geometry}")


def capture_root(window, path):
    # Crop the actual virtual desktop, not XGetImage on an obscured client
    # drawable (which can return stale pixels after opening another window).
    g = dict(line.split("=", 1) for line in cmd("xdotool", "getwindowgeometry", "--shell", window).splitlines() if "=" in line)
    geom = f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}"
    cmd("import", "-window", "root", "-crop", geom, "+repage", str(path))


def normalized(value):
    value = unicodedata.normalize("NFKD", value.casefold()).replace("−", "-")
    value = re.sub(r"-\s*(?=\d)", " minus ", value)
    return " ".join(re.sub(r"[^a-z0-9 ]", " ", "".join(
        c for c in value if not unicodedata.combining(c)
    )).split())


def ocr(path, languages="eng+pol"):
    # Preserve the original PNG. OCR gets a black-on-white mask of the
    # same pixels; colored button backgrounds confuse sparse text detection.
    mask = subprocess.check_output(
        ["convert", str(path), "-colorspace", "Gray", "-threshold", "55%", "-negate", "png:-"],
        timeout=15,
    )
    data = subprocess.run(
        ["tesseract", "stdin", "stdout", "-l", languages, "--psm", "11", "tsv"],
        input=mask, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=15, check=True,
    ).stdout.decode("utf-8")
    words = [r for r in csv.DictReader(io.StringIO(data), delimiter="\t") if r.get("text", "").strip()]
    return normalized(" ".join(r["text"] for r in words)), words


env = dict(os.environ, WINIT_UNIX_BACKEND="x11")
with (output / "host.log").open("w") as log:
    process = subprocess.Popen([str(binary), "--selection-seconds", "0", str(pack)], env=env, stdout=log, stderr=subprocess.STDOUT)
    try:
        deadline = time.monotonic() + 25
        window = None
        while time.monotonic() < deadline:
            if process.poll() is not None:
                record_pre_window_exit(output, process.returncode)
                raise RuntimeError(f"Native host exited before opening: {process.returncode}")
            try:
                window = cmd("xdotool", "search", "--onlyvisible", "--name", "^SIGame Native Host$").split()[0]
                mark_host_window(output, [window])
                break
            except (subprocess.CalledProcessError, IndexError):
                time.sleep(0.2)
        if window is None:
            raise RuntimeError("Native host window not found")
        cmd("xdotool", "windowfocus", window)
        park(window, 0, 0, 1000, 720)

        def frame(name, required, *, forbidden=(), alternatives=(), target=window):
            path = output / f"{name}.png"
            deadline = time.monotonic() + 25
            rendered = ""
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise RuntimeError(f"host exited during {name}")
                cmd("xdotool", "windowraise", target)
                cmd("xdotool", "windowfocus", target)
                capture_root(target, path)
                rendered, words = ocr(path)
                if target != window:
                    # Crop the central audience content, which sparse whole-window
                    # OCR can miss even when the visible question is perfectly clear.
                    w,h = map(int,cmd("identify","-format","%w %h",str(path)).split())
                    geom = f"{int(w*.90)}x{int(h*.70)}+{int(w*.05)}+{int(h*.23)}"
                    mask = subprocess.check_output(
                        ["convert",str(path),"-crop",geom,"+repage","-colorspace","Gray","-threshold","55%",
                         "-trim","+repage","-negate","-bordercolor","white","-border","15","png:-"],timeout=15)
                    body_text = subprocess.run(["tesseract","stdin","stdout","-l","eng+pol","--psm","6"],
                        input=mask,stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=True,timeout=15).stdout.decode()
                    rendered += " " + normalized(body_text)

                if (all(normalized(s) in rendered for s in required)
                        and not any(normalized(s) in rendered for s in forbidden)
                        and (not alternatives or any(normalized(s) in rendered for s in alternatives))):
                    (output / f"{name}.txt").write_text(rendered + "\n")
                    print(f"{name}: {rendered}", flush=True)
                    return rendered, words
                time.sleep(0.25)
            (output / f"{name}.txt").write_text(rendered + "\n")
            raise AssertionError(f"{name}: expected {required} / {alternatives}; forbidden {forbidden}; rendered {rendered!r}")

        def click(words, label, occurrence=0):
            matches = [r for r in words if normalized(r["text"]) == normalized(label)]
            if not matches or not -len(matches) <= occurrence < len(matches):
                raise AssertionError(f"can't find visible control {label!r} in {matches}")
            rect = matches[occurrence]
            x = int(rect["left"]) + int(rect["width"]) // 2
            y = int(rect["top"]) + int(rect["height"]) // 2
            cmd("xdotool", "windowraise", window)
            cmd("xdotool", "windowfocus", window)
            cmd("xdotool", "mousemove", "--window", window, str(x), str(y), "click", "1")
            # Move the cursor off the control so hover doesn't affect screenshots.
            if label != "EXIT":
                cmd("xdotool", "mousemove", "--window", window, "3", "3")

        def find_board(present=True):
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                try:
                    ids = cmd("xdotool", "search", "--onlyvisible", "--name", "^SIGame Player Board$").split()
                except subprocess.CalledProcessError:
                    ids = []
                if present and len(ids) == 1:
                    park(ids[0], 1080, 0, 1280, 720)
                    return ids[0]
                if not present and not ids:
                    return None
                time.sleep(0.2)
            raise AssertionError(f"unexpected player board windows: {ids}")

        def crop_ocr(path, geometry, numeric=False):
            # Trim dark background before OCR: Geologica's stylized zero/three
            # otherwise get confused with letters in a large empty region.
            mask = subprocess.check_output(
                ["convert", str(path), "-crop", geometry, "+repage", "-colorspace", "Gray",
                 "-threshold", "55%", "-trim", "+repage", "-negate", "-bordercolor", "white",
                 "-border", "15", "-resize", "300%" if numeric else "180%", "png:-"], timeout=15)
            args = ["tesseract", "stdin", "stdout", "-l", "eng", "--psm", "7"]
            if numeric:
                args += ["-c", "tessedit_char_whitelist=-0123456789"]
            def read(ocr_args):
                return subprocess.run(ocr_args, input=mask, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                      check=True, timeout=15).stdout.decode().strip()
            result = read(args)
            if numeric and not result:
                args[args.index("--psm")+1] = "6"
                result = read(args)
            return result

        def score_cards(name, expected):
            path = output / f"{name}.png"
            width, height = map(int, cmd("identify", "-format", "%w %h", str(path)).split())
            card_h = int(height*.122)
            name_h = int(card_h*.53)
            for player, score in enumerate(expected):
                for part, offset, part_height, expectation in (
                    ("name", 0, name_h, f"player {player+1}"),
                    ("score", name_h, card_h-name_h, str(score)),
                ):
                    actual = crop_ocr(path, f"{width//2}x{part_height}+{player*(width//2)}+{offset}", part=="score")
                    assert normalized(expectation).replace(" ","") == normalized(actual).replace(" ",""), (name, player, part, actual)
            print(f"{name}: score cards {expected} verified", flush=True)

        def board_frame(name, required, scores, forbidden=(), alternatives=(), exact_body=None):
            numbers = [s for s in required if s.isdecimal() and "answer" in required]
            frame(name, [s for s in required if s not in numbers],
                  forbidden=tuple(forbidden)+("next", "correct p1", "incorrect p1", "open board"), alternatives=alternatives, target=board_window)
            score_cards(name, scores)
            if numbers or exact_body is not None:
                path = output/f"{name}.png"
                w,h = map(int,cmd("identify","-format","%w %h",str(path)).split())
                geom = f"{int(w*.9)}x{int(h*.70)}+{int(w*.05)}+{int(h*.23)}"
                if numbers:
                    actual = crop_ocr(path, geom, True)
                    assert actual == numbers[0], (name, numbers[0], actual)
                    # Numeric-only content must not contain leftover glyphs
                    # from longer previous questions outside the centered answer.
                    glyph_w = int(cmd("convert",str(path),"-crop",geom,"+repage","-colorspace","Gray",
                        "-threshold","55%","-trim","+repage","-format","%w","info:"))
                    assert glyph_w < w * (0.12*len(numbers[0])), (name, "stale text pixels", glyph_w)
                if exact_body is not None:
                    # This directly catches ghost text surrounding a shorter reply.
                    mask = subprocess.check_output(["convert",str(path),"-crop",geom,"+repage","-colorspace","Gray",
                        "-threshold","55%","-trim","+repage","-negate","-bordercolor","white","-border","15","png:-"],timeout=15)
                    actual = subprocess.run(["tesseract","stdin","stdout","-l","eng+pol","--psm","6"],
                        input=mask,stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=True,timeout=15).stdout.decode()
                    (output/f"{name}.body.txt").write_text(actual)
                    assert normalized(actual)==normalized(exact_body),(name, exact_body, actual)

        _, words = frame("01-table", ["choose question", "math", "science", "200", "next"], forbidden=["answer revealed"])
        click(words, "OPEN")
        board_window = find_board()
        park(board_window, 1080, 0, 1280, 720)
        board_frame("board-01-table", ["math", "science", "200", "100"], [0,0])
        _, words = frame("01b-host-open", ["choose question", "close board", "200"])
        click(words, "200")
        _, words = frame("02-question", ["question", "what is 7 times 8", "value 200", "correct", "next", "expected answer", "56"], forbidden=["answer revealed"])
        board_frame("board-02-question", ["math 200", "what is 7 times 8"], [0,0], forbidden=["answer", "56"], exact_body="what is 7 times 8")
        # The audience can never advance the game, even with N focused there.
        cmd("xdotool", "windowfocus", board_window)
        cmd("xdotool", "key", "n")
        board_frame("board-02b-read-only", ["what is 7 times 8"], [0,0], forbidden=["answer", "56"], exact_body="what is 7 times 8")
        _, words = frame("02b-host-unchanged", ["what is 7 times 8", "correct", "expected answer", "56"], forbidden=["answer revealed"])
        click(words, "Correct")
        _, words = frame("03-reveal-positive", ["answer revealed", "correct answer", "56", "player 1 200", "table", "next"])
        board_frame("board-03-answer", ["math 200", "answer", "56"], [200,0], forbidden=["what is 7 times 8"])
        # Closing/reopening only the board must preserve the live game.
        click(words, "CLOSE")
        find_board(False)
        _, words = frame("03b-host-board-closed", ["open board", "answer revealed", "56", "player 1 200"])
        click(words, "OPEN")
        board_window = find_board()
        board_frame("board-03b-reopened", ["math 200", "answer", "56"], [200,0])
        _, words = frame("03c-host-board-reopened", ["close board", "answer revealed", "56", "table"])
        click(words, "TABLE")
        _, words = frame("04-table-played", ["choose question", "played", "player 1 200", "100", "next"], forbidden=["expected answer", "correct answer", "56"])
        board_frame("board-04-played", ["math", "science", "100"], [200,0], forbidden=["played"])
        # The consumed cell is blank on the audience grid, not a clickable label.
        import tempfile
        with tempfile.TemporaryDirectory() as temp:
            crop = Path(temp) / "grid.png"
            cmd("convert", str(output/"board-04-played.png"), "-crop", "1280x590+0+130", "+repage", str(crop))
            grid, _ = ocr(crop)
            assert "200" not in grid.split(), grid
        click(words, "NEXT", -1)
        questions = ["what is 2 plus 2", "which planet is closest to the sun"]
        shown, words = frame("05-random-question", ["value 100", "correct", "next", "expected answer"], forbidden=["answer revealed"], alternatives=questions)
        previous = next(question for question in questions if question in shown)
        expected = "mercury" if "planet" in previous else "4"
        _, words = frame("05b-random-expected-answer", [previous, "expected answer", expected], forbidden=["answer revealed"])
        board_frame("board-05-random", [previous], [200,0], forbidden=["answer", expected] if expected == "mercury" else ["answer"], exact_body=previous)
        # Mouse click the visible negative-score control for P2 (second occurrence).
        click(words, "Incorrect", 1)
        _, words = frame("06-reveal-negative", ["answer revealed", "player 1 200", "player 2 minus 100", "correct answer"], alternatives=["mercury" if "planet" in previous else "4"])
        board_frame("board-06-negative", ["answer", "mercury" if "planet" in previous else "4"], [200,-100], exact_body="mercury" if "planet" in previous else None)
        # One click on NEXT must skip table/animations and show the only remaining cell.
        click(words, "NEXT", -1)
        remaining = next(question for question in questions if question != previous)
        _, words = frame("07-next-question", [remaining, "value 100", "next", "expected answer", "mercury" if "planet" in remaining else "4"], forbidden=["answer revealed", previous])
        board_frame("board-07-next", [remaining], [200,-100], forbidden=["answer", previous], exact_body=remaining)
        click(words, "NEXT", -1)
        _, words = frame("08-reveal-pass", ["answer revealed", "correct answer", "next"])
        board_frame("board-08-pass", ["answer", "mercury" if "planet" in remaining else "4"], [200,-100], exact_body="mercury" if "planet" in remaining else None)
        click(words, "NEXT", -1)
        _, words = frame("09-next-round", ["round 2", "value 300", "next", "expected answer", "dziekuje"], forbidden=["answer revealed"])
        board_frame("board-09-next-round", ["languages 300"], [200,-100], forbidden=["answer", "dziekuje"])
        # Verify the same actual native view after a real window resize.
        park(window, 0, 0, 820, 640)
        _, words = frame("10-resized-question", ["round 2", "value 300", "next", "expected answer", "dziekuje"], forbidden=["answer revealed"])
        park(board_window, 1080, 0, 1024, 576)
        board_frame("board-10-resized", ["languages 300"], [200,-100], forbidden=["answer", "dziekuje"])
        # Key-up shortcut is deliberately tested apart from the mouse path.
        cmd("xdotool", "windowfocus", window)
        cmd("xdotool", "key", "n")
        _, words = frame("11-unicode-answer", ["answer revealed", "dziekuje", "next"])
        board_frame("board-11-unicode-answer", ["languages 300", "answer", "dziekuje"], [200,-100], exact_body="dziekuje")
        click(words, "NEXT", -1)
        _, words = frame("12-finished", ["game finished", "all questions completed", "player 1 200", "player 2 minus 100"], forbidden=["next"])
        board_frame("board-12-finished", ["game finished", "final scores"], [200,-100], forbidden=["dziekuje"], exact_body="final scores")
        click(words, "EXIT")
        assert process.wait(timeout=10) == 0
        print("Native rendering and both synchronized windows passed", flush=True)
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
