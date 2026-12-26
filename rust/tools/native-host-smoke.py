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


def normalized(value):
    value = unicodedata.normalize("NFKD", value.casefold()).replace("−", "-")
    value = re.sub(r"-\s*(?=\d)", " minus ", value)
    return " ".join(re.sub(r"[^a-z0-9 ]", " ", "".join(
        c for c in value if not unicodedata.combining(c)
    )).split())


def ocr(path):
    # Preserve the original PNG. OCR gets a black-on-white mask of the
    # same pixels; colored button backgrounds confuse sparse text detection.
    mask = subprocess.check_output(
        ["convert", str(path), "-colorspace", "Gray", "-threshold", "55%", "-negate", "png:-"],
        timeout=15,
    )
    data = subprocess.run(
        ["tesseract", "stdin", "stdout", "-l", "eng+pol", "--psm", "11", "tsv"],
        input=mask, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=15, check=True,
    ).stdout.decode("utf-8")
    words = [r for r in csv.DictReader(io.StringIO(data), delimiter="\t") if r.get("text", "").strip()]
    return normalized(" ".join(r["text"] for r in words)), words


env = dict(os.environ, WINIT_UNIX_BACKEND="x11")
with (output / "host.log").open("w") as log:
    process = subprocess.Popen([str(binary), str(pack)], env=env, stdout=log, stderr=subprocess.STDOUT)
    try:
        deadline = time.monotonic() + 25
        window = None
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError(f"Native host exited before opening: {process.returncode}")
            try:
                window = cmd("xdotool", "search", "--onlyvisible", "--name", "^SIGame Native Host$").split()[0]
                break
            except (subprocess.CalledProcessError, IndexError):
                time.sleep(0.2)
        if window is None:
            raise RuntimeError("Native host window not found")
        cmd("xdotool", "windowfocus", window)
        cmd("xdotool", "windowsize", window, "1000", "720")

        def frame(name, required, *, forbidden=(), alternatives=()):
            path = output / f"{name}.png"
            deadline = time.monotonic() + 25
            rendered = ""
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise RuntimeError(f"host exited during {name}")
                cmd("import", "-window", window, str(path))
                rendered, words = ocr(path)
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
            cmd("xdotool", "mousemove", "--window", window, str(x), str(y), "click", "1")
            # Move the cursor off the control so hover doesn't affect screenshots.
            cmd("xdotool", "mousemove", "--window", window, "3", "3")

        _, words = frame("01-table", ["choose question", "math", "science", "200", "next"], forbidden=["answer revealed"])
        click(words, "200")
        _, words = frame("02-question", ["question", "what is 7 times 8", "value 200", "correct", "next"], forbidden=["answer revealed", "correct answer"])
        click(words, "Correct")
        _, words = frame("03-reveal-positive", ["answer revealed", "correct answer", "56", "player 1 200", "table", "next"])
        click(words, "TABLE")
        _, words = frame("04-table-played", ["choose question", "played", "player 1 200", "100", "next"])
        click(words, "NEXT", -1)
        questions = ["what is 2 plus 2", "which planet is closest to the sun"]
        shown, words = frame("05-random-question", ["value 100", "correct", "next"], forbidden=["correct answer"], alternatives=questions)
        previous = next(question for question in questions if question in shown)
        # Mouse click the visible negative-score control for P2 (second occurrence).
        click(words, "Incorrect", 1)
        _, words = frame("06-reveal-negative", ["answer revealed", "player 1 200", "player 2 minus 100", "correct answer"], alternatives=["mercury" if "planet" in previous else "4"])
        # One click on NEXT must skip table/animations and show the only remaining cell.
        click(words, "NEXT", -1)
        remaining = next(question for question in questions if question != previous)
        _, words = frame("07-next-question", [remaining, "value 100", "next"], forbidden=["correct answer", previous])
        click(words, "NEXT", -1)
        _, words = frame("08-reveal-pass", ["answer revealed", "correct answer", "next"])
        click(words, "NEXT", -1)
        _, words = frame("09-next-round", ["round 2", "value 300", "next"], forbidden=["answer revealed"])
        # Verify the same actual native view after a real window resize.
        cmd("xdotool", "windowsize", window, "820", "640")
        _, words = frame("10-resized-question", ["round 2", "value 300", "next"], forbidden=["answer revealed"])
        # Key-up shortcut is deliberately tested apart from the mouse path.
        cmd("xdotool", "windowfocus", window)
        cmd("xdotool", "key", "n")
        _, words = frame("11-unicode-answer", ["answer revealed", "dziekuje", "next"])
        click(words, "NEXT", -1)
        frame("12-finished", ["game finished", "all questions completed", "player 1 200", "player 2 minus 100"], forbidden=["next"])
        print("Native rendering and interactive gameplay smoke passed", flush=True)
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
