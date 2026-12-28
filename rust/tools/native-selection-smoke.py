#!/usr/bin/env python3
"""Exercise the default selection countdown, input gates, pause and manual flag
through the real X11 release host. Fake-clock unit tests establish the exact
3s boundary; this test measures observed window transitions with OCR overhead.
"""
import argparse
import contextlib
import csv
import io
import os
from pathlib import Path
import re
import subprocess as sp
import time
from zipfile import ZipFile, ZIP_DEFLATED

from xvfb_startup import mark_host_window, record_pre_window_exit

SCENARIOS = ("default-auto", "manual-zero", "pause-resume", "manual-override")
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("binary", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("--scenario", choices=SCENARIOS,
                    help="Run one independent launch for startup-only CI retry")
options = parser.parse_args()
binary, output = (arg.resolve() for arg in (options.binary, options.output))
selected_scenario = options.scenario
output.mkdir(parents=True, exist_ok=True)
fixture = Path(__file__).resolve().parents[1] / "fixtures" / "host-text"
pack = output / "host-text.siq"
with ZipFile(pack, "w", ZIP_DEFLATED) as z:
    for name in ("content.xml", "[Content_Types].xml"):
        z.write(fixture / name, name)


def command(*args):
    return sp.check_output(args, stderr=sp.PIPE, timeout=15, text=True)


def geom(window):
    return dict(line.split("=", 1) for line in command(
        "xdotool", "getwindowgeometry", "--shell", window
    ).splitlines() if "=" in line)


def normalize(value):
    return " ".join(re.sub(r"[^a-z0-9 ]", " ", value.casefold()).split())


def screenshot(window, path):
    command("xdotool", "windowraise", window)
    g = geom(window)
    command("import", "-window", "root", "-crop",
            f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}", "+repage", str(path))
    mask = sp.check_output(["convert", str(path), "-colorspace", "Gray", "-threshold", "55%", "-negate", "png:-"], timeout=15)
    tsv = sp.run(["tesseract", "stdin", "stdout", "-l", "eng", "--psm", "11", "tsv"],
                 input=mask, stdout=sp.PIPE, stderr=sp.PIPE, check=True, timeout=15).stdout.decode()
    words = [r for r in csv.DictReader(io.StringIO(tsv), delimiter="\t") if r.get("text", "").strip()]
    return normalize(" ".join(r["text"] for r in words)), words


PROMPTS = ("what is 2 plus 2", "what is 7 times 8", "which planet is closest to the sun")


class Session:
    def __init__(self, process, window, directory):
        self.process, self.window, self.directory = process, window, directory

    def frame(self, name, require, *, forbidden=(), prompt=None, timeout=8):
        path = self.directory / f"{name}.png"
        deadline = time.monotonic() + timeout
        seen = ""
        while time.monotonic() < deadline:
            assert self.process.poll() is None, "native host exited"
            seen, words = screenshot(self.window, path)
            if (all(normalize(s) in seen for s in require)
                and not any(normalize(s) in seen for s in forbidden)
                and (prompt is None or any(normalize(s) in seen for s in prompt))):
                path.with_suffix(".txt").write_text(seen + "\n")
                print(f"{self.directory.name}/{name}: {seen}", flush=True)
                return seen, words
            time.sleep(.12)
        path.with_suffix(".txt").write_text(seen + "\n")
        raise AssertionError(f"{self.directory.name}/{name}: expected {require}, forbidden {forbidden}, prompt {prompt}; saw {seen!r}")

    def table(self, name, *, paused=False, timer=False, timeout=8):
        require = ["choose question"]
        if paused:
            require += ["random paused", "resume clocks"]
        elif timer:
            require += ["random in"]
        return self.frame(name, require, forbidden=("expected answer", "answer revealed"), timeout=timeout)

    def question(self, name, *, prompt=PROMPTS, timeout=8):
        return self.frame(name, ("expected answer", "host only"), forbidden=("answer revealed", "choose question"), prompt=prompt, timeout=timeout)

    def target(self, words, label):
        matches = [r for r in words if normalize(r["text"]) == normalize(label)]
        if not matches:
            raise AssertionError(f"could not locate {label!r} in actual frame")
        # NEXT may also appear in the instructional text. Target its actual
        # bottom button, never the first word of the table instruction.
        r = max(matches, key=lambda x: int(x["top"]))
        x = int(r["left"]) + int(r["width"]) // 2
        y = int(r["top"]) + int(r["height"]) // 2
        command("xdotool", "windowfocus", self.window)
        command("xdotool", "mousemove", "--window", self.window, str(x), str(y))
        time.sleep(.08)

    def click(self, words, label, *, repeat=1):
        self.target(words, label)
        before = time.monotonic()
        command("xdotool", "click", "--repeat", str(repeat), "--delay", "70", "1")
        return before

    def exit(self, words):
        self.click(words, "EXIT")
        assert self.process.wait(timeout=8) == 0


@contextlib.contextmanager
def launch(name, args):
    # Each CI invocation owns a separate evidence root. A startup panic in a
    # later scenario can never re-run a completed or failed functional test.
    assert selected_scenario in (None, name)
    directory = output if selected_scenario else output / name
    directory.mkdir(exist_ok=True)
    with (directory / "host.log").open("w") as log:
        process = sp.Popen([str(binary), *args, str(pack), "Alice", "Bob"],
                           env=dict(os.environ, WINIT_UNIX_BACKEND="x11"),
                           stdout=log, stderr=sp.STDOUT)
        window_seen = False
        try:
            deadline = time.monotonic() + 25
            while time.monotonic() < deadline:
                try:
                    ids = command("xdotool", "search", "--onlyvisible", "--name", "^SIGame Native Host$").split()
                except sp.CalledProcessError:
                    ids = []
                if ids:
                    mark_host_window(directory, ids)
                    window_seen = True
                    window = ids[0]
                    visible_at = time.monotonic()
                    break
                if process.poll() is not None:
                    record_pre_window_exit(directory, process.returncode)
                    raise RuntimeError(f"host exited before opening: {process.returncode}")
                time.sleep(.08)
            else:
                raise AssertionError("host window did not appear")
            command("xdotool", "windowmove", window, "0", "0")
            command("xdotool", "windowfocus", window)
            yield Session(process, window, directory), visible_at
        finally:
            # No input could have been held before the first window. Avoid
            # contacting a broken display during verified startup-fail cleanup.
            if window_seen:
                sp.run(["xdotool", "keyup", "n", "mouseup", "1"], stdout=sp.DEVNULL, stderr=sp.DEVNULL, timeout=5)
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except sp.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)


# Default launch: the table is visibly offered, then selected around 3s.
# Holding N across that transition must not reveal on release.
if selected_scenario in (None, "default-auto"):
    with launch("default-auto", []) as (session, visible_at):
        _, words = session.table("01-counting", timer=True, timeout=2)
        command("xdotool", "windowfocus", session.window)
        command("xdotool", "keydown", "n")
        seen, words = session.question("02-auto-question", timeout=6)
        elapsed = time.monotonic() - visible_at
        assert 1.0 <= elapsed <= 6.0, f"default selection observed after {elapsed:.3f}s"
        identity = next(prompt for prompt in PROMPTS if prompt in seen)
        # Wait longer than the debounce; the held key's older revision,
        # rather than only the short click gate, must reject release.
        time.sleep(.4)
        command("xdotool", "keyup", "n")
        time.sleep(.5)
        _, words = session.question("03-old-input-released", prompt=(identity,), timeout=2)
        session.exit(words)
        print(f"default auto question observed at {elapsed:.3f}s (window/OCR measurement)", flush=True)


# Manual mode doesn't choose on its own; rapid NEXT in a redraw cannot reveal.
# A later intentional NEXT reveals, and NEXT from reveal jumps straight to a
# new question without a table-wait or additional click.
if selected_scenario in (None, "manual-zero"):
    with launch("manual-zero", ["--selection-seconds", "0"]) as (session, _):
        session.table("01-manual-table")
        time.sleep(3.5)
        _, words = session.table("02-still-table", timeout=2)
        # First NEXT acts on press-down. Hold for longer than the debounce,
        # then release over the fresh question; release must not reveal.
        session.target(words, "NEXT")
        before = time.monotonic()
        command("xdotool", "mousedown", "1")
        seen, words = session.question("03-next-pressed", timeout=3)
        first_elapsed = time.monotonic() - before
        assert first_elapsed < 3.0, f"manual NEXT observed after {first_elapsed:.3f}s"
        identity = next(prompt for prompt in PROMPTS if prompt in seen)
        time.sleep(.4)
        command("xdotool", "mouseup", "1")
        time.sleep(.35)
        _, words = session.question("04-held-next-released", prompt=(identity,), timeout=2)
        # Double-press NEXT at a live question; only the first press reveals.
        session.click(words, "NEXT", repeat=2)
        _, words = session.frame("05-revealed-once", ("answer revealed", "correct answer"), forbidden=("expected answer",), timeout=3)
        time.sleep(.35)
        before = session.click(words, "NEXT", repeat=2)
        _, words = session.question("06-next-question-immediate", prompt=tuple(p for p in PROMPTS if p != identity), timeout=3)
        elapsed = time.monotonic() - before
        assert elapsed < 3.0, f"reveal-to-question NEXT observed after {elapsed:.3f}s"
        session.exit(words)
        print(f"manual NEXT {first_elapsed:.3f}s; reveal-to-question NEXT {elapsed:.3f}s (observed window/OCR)", flush=True)


# Pause the selection clock longer than the configured duration, then resume
# and let the remaining countdown finish on its own.
if selected_scenario in (None, "pause-resume"):
    with launch("pause-resume", ["--selection-seconds", "6"]) as (session, _):
        _, words = session.table("01-custom-counting", timer=True)
        session.click(words, "Pause")
        session.table("02-paused", paused=True)
        time.sleep(6.5)
        _, words = session.table("03-still-paused", paused=True, timeout=2)
        before = session.click(words, "Resume")
        _, words = session.question("04-resumed-auto-question", timeout=8)
        elapsed = time.monotonic() - before
        assert .5 <= elapsed <= 8.0, f"resume selection observed after {elapsed:.3f}s"
        session.exit(words)
        print(f"resume auto question observed at {elapsed:.3f}s", flush=True)


# A deliberate manual cell wins the active timer and remains the selected
# question even after that old table would have expired.
if selected_scenario in (None, "manual-override"):
    with launch("manual-override", ["--selection-seconds", "6"]) as (session, _):
        _, words = session.table("01-custom-counting", timer=True)
        session.click(words, "200")
        session.question("02-explicit-math-200", prompt=(PROMPTS[1],))
        time.sleep(6.5)
        _, words = session.question("03-no-stale-timer", prompt=(PROMPTS[1],), timeout=2)
        session.exit(words)


if selected_scenario is None:
    print("Native default/manual/paused selection, immediate NEXT and held/rapid input guards passed.", flush=True)
else:
    print(f"Native selection scenario {selected_scenario} passed.", flush=True)
