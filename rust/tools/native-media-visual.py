#!/usr/bin/env python3
"""Real native X11 media question/reveal regression, using synthetic SIQ assets.

Usage under Xvfb:
  SI_MEDIA_PLAYER=/absolute/path/si-media-play python3 tools/native-media-visual.py \
    target/release/si-host /tmp/fixtures /tmp/evidence
Requires xdotool, ImageMagick, tesseract, OpenCV, ffmpeg and actual GStreamer
video output. No fake player, test-only injection or screenshots from assets.
"""
import csv
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

import cv2

assert len(sys.argv) in (4, 5), "expected host binary, fixture directory, evidence directory, optional --captions, --sequence or --multi"
binary, fixtures, output = (Path(arg).resolve() for arg in sys.argv[1:4])
mode = sys.argv[4] if len(sys.argv) == 5 else ""
assert mode in ("", "--captions", "--sequence", "--multi")
output.mkdir(parents=True, exist_ok=True)
helper = Path(os.environ["SI_MEDIA_PLAYER"]).resolve()
assert helper.is_file(), helper
manifest = json.loads((fixtures / "manifest.json").read_text())
assert len(manifest["multi_asset_questions" if mode == "--multi" else "questions"]) == (4 if mode == "--multi" else 15)
env = dict(os.environ, WINIT_UNIX_BACKEND="x11")
env.pop("SI_MEDIA_TEST_SINKS", None)  # real visible sink, never fakesink
env["SI_MEDIA_TEST_XIMAGE"] = "1"  # real ximagesink video; headless synchronized audio sink
cv2.setNumThreads(1)
# Headless CI has no speakers; actual audio decoding is verified separately.
# If the helper supports a deliberate audio sink override, use its real decoded
# buffers in its own lifecycle test, not synthetic metadata in this one.

def cmd(*args, **kwargs):
    return subprocess.check_output(args, timeout=15, stderr=subprocess.PIPE, **kwargs)

def geometry(window):
    return {k: int(v) for k, v in (line.split("=", 1) for line in
        cmd("xdotool", "getwindowgeometry", "--shell", window, text=True).splitlines()
        if "=" in line) if k in {"X", "Y", "WIDTH", "HEIGHT"}}

def windows(pattern):
    try:
        return cmd("xdotool", "search", "--onlyvisible", "--name", pattern, text=True).split()
    except subprocess.CalledProcessError:
        return []

def capture(window, path, focus=True):
    if focus:
        cmd("xdotool", "windowraise", window)
    g = geometry(window)
    assert min(g["X"], g["Y"]) >= 0, g
    cmd("import", "-window", "root", "-crop",
        f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}", "+repage", str(path))

def park(window, x, y, w, h):
    cmd("xdotool", "windowsize", window, str(w), str(h))
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        cmd("xdotool", "windowmove", window, str(x), str(y))
        g = geometry(window)
        if abs(g["X"]-x) <= 2 and abs(g["Y"]-y) <= 2 and (g["WIDTH"], g["HEIGHT"]) == (w, h):
            return
        time.sleep(.15)
    raise AssertionError(f"window geometry not confirmed: {g}")

def norm(s):
    return " ".join(re.sub(r"[^a-z0-9 ]", " ", s.lower()).split())

def ocr(path):
    mask = cmd("convert", str(path), "-colorspace", "Gray", "-threshold", "55%",
        "-negate", "png:-")
    data = subprocess.run(["tesseract", "stdin", "stdout", "-l", "eng", "--psm", "11", "tsv"],
        input=mask, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=15, check=True).stdout.decode()
    rows = [r for r in csv.DictReader(io.StringIO(data), delimiter="\t") if r.get("text", "").strip()]
    return norm(" ".join(r["text"] for r in rows)), rows

def click(window, rows, word):
    matches = [r for r in rows if norm(r["text"]) == norm(word)]
    assert len(matches) == 1, (word, matches)
    r = matches[0]
    cmd("xdotool", "windowraise", window)
    cmd("xdotool", "windowfocus", window)
    cmd("xdotool", "mousemove", "--window", window,
        str(int(r["left"])+int(r["width"])//2), str(int(r["top"])+int(r["height"])//2), "click", "1")
    if word != "EXIT":
        cmd("xdotool", "mousemove", "--window", window, "3", "3")

references = {}
def templates(asset):
    if asset not in references:
        path = fixtures / "assets" / asset
        if path.suffix in (".png", ".jpg"):
            references[asset] = [cv2.imread(str(path))]
        else:
            video = cv2.VideoCapture(str(path))
            images = []
            for t in (0, 0.5, 1, 1.5, 2, 2.5, 3):
                video.set(cv2.CAP_PROP_POS_MSEC, t*1000)
                ok, frame = video.read()
                if ok:
                    images.append(frame)
            video.release()
            references[asset] = images
        assert references[asset] and all(i is not None for i in references[asset]), asset
    return references[asset]

def similarity(path, asset):
    """Match substantial, aspect-ratio-preserving color patterns at real display scales.

    Uses recorded pixels; the reference asset is never rendered in place of output.
    Search is spatial over the frame, independent of host or board layout.
    """
    frame = cv2.imread(str(path))
    assert frame is not None, path
    frame = cv2.resize(frame, None, fx=.5, fy=.5, interpolation=cv2.INTER_AREA)
    h, w = frame.shape[:2]
    best = -1.0
    for template in templates(asset):
        th, tw = template.shape[:2]
        max_scale = min(w/tw, h/th)
        min_scale = min(60/max(tw, th), max_scale)
        # 6% spacing ensures near-native match even when aspect-ratio scaling
        # differs between the two native windows.
        scale = max_scale
        while scale >= min_scale and scale > 0:
            width, height = round(tw*scale), round(th*scale)
            if min(width, height) >= 24 and width <= w and height <= h:
                candidate = cv2.resize(template, (width, height), interpolation=cv2.INTER_AREA)
                result = cv2.matchTemplate(frame, candidate, cv2.TM_CCOEFF_NORMED)
                score = cv2.minMaxLoc(result)[1]
                best = max(best, float(score))
                if best >= .96:
                    return best
            scale *= .94
    return best

def image_visible(path, asset, threshold=.86):
    score = similarity(path, asset)
    return score >= threshold, score

def wait_frame(window, name, require=(), forbidden=(), image=None, hidden_image=None):
    path = output / f"{name}.png"
    deadline = time.monotonic() + 25
    report = {}
    while time.monotonic() < deadline:
        assert process.poll() is None, "native host exited"
        capture(window, path)
        seen, rows = ocr(path)
        # For long text on the board, also OCR the central content at PSM 6.
        if window == board:
            g = geometry(window)
            mask = cmd("convert", str(path), "-crop",
                f"{int(g['WIDTH']*.9)}x{int(g['HEIGHT']*.7)}+{int(g['WIDTH']*.05)}+{int(g['HEIGHT']*.23)}",
                "+repage", "-colorspace", "Gray", "-threshold", "55%", "-trim",
                "+repage", "-negate", "-bordercolor", "white", "-border", "15", "png:-")
            body = subprocess.run(["tesseract", "stdin", "stdout", "-l", "eng", "--psm", "6"],
                input=mask, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=15, check=True).stdout.decode()
            seen += " " + norm(body)
        score = similarity(path, image) if image else None
        hidden_score = similarity(path, hidden_image) if hidden_image else None
        report = {"ocr": seen, "image": image, "score": score, "hidden_image": hidden_image,
                  "hidden_score": hidden_score}
        if (all(norm(word) in seen for word in require)
            and not any(norm(word) in seen for word in forbidden)
            and (score is None or score >= .86)
            and (hidden_score is None or hidden_score < .80)):
            (output / f"{name}.json").write_text(json.dumps(report, indent=2))
            print(name, report, flush=True)
            return rows
        time.sleep(.2)
    (output / f"{name}.json").write_text(json.dumps(report, indent=2))
    raise AssertionError((name, require, forbidden, report))

def video_frame(name, asset, forbidden_asset=None):
    """Find a visible actual helper video window and match a decoded frame."""
    deadline = time.monotonic() + 10
    last = []
    while time.monotonic() < deadline:
        for window in windows(".*"):
            if window in (host, board):
                continue
            try:
                g = geometry(window)
                # Omit root, input-only and irrelevant windows.
                if not (80 <= g["WIDTH"] < 1920 and 80 <= g["HEIGHT"] < 1100):
                    continue
                path = output / f"{name}.png"
                capture(window, path)
                score = similarity(path, asset)
                other = similarity(path, forbidden_asset) if forbidden_asset else None
                last.append((window, score, other))
                if score >= .76 and (other is None or other < .76):
                    evidence = {"window": window, "geometry": g, "asset": asset,
                                "decoded_frame_match": score, "forbidden_asset_match": other}
                    (output/f"{name}.json").write_text(json.dumps(evidence, indent=2))
                    print(name, evidence, flush=True)
                    return window
            except subprocess.CalledProcessError:
                continue  # transient/closed native helper window
        time.sleep(.1)
    raise AssertionError(f"no actual video window matched {asset}: {last[-10:]}")

def wait_window(title):
    deadline = time.monotonic()+25
    while time.monotonic() < deadline:
        ids = windows(title)
        if len(ids) == 1:
            return ids[0]
        if process.poll() is not None:
            raise RuntimeError(f"native host exited: {process.returncode}")
        time.sleep(.15)
    raise AssertionError(f"window not found: {title}")

def live_helper_windows():
    """Exclude the two owned UI windows and the virtual desktop root."""
    result = []
    for window in windows(".*"):
        if window in (host, board):
            continue
        try:
            g = geometry(window)
            if 80 <= g["WIDTH"] < 1920 and 80 <= g["HEIGHT"] < 1100:
                result.append(window)
        except subprocess.CalledProcessError:
            continue
    return result

def require_no_stale_video(name, old_window=None):
    """Observe actual X11 lifecycle, not merely a presenter string."""
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        live = live_helper_windows()
        if not live and (old_window is None or old_window not in windows(".*")):
            evidence = {"retired_video_window": old_window, "visible_helper_windows": live}
            (output/f"{name}.json").write_text(json.dumps(evidence, indent=2))
            print(name, evidence, flush=True)
            return
        time.sleep(.15)
    raise AssertionError(f"{name}: stale video window {old_window}; visible={live}")

def caption_visual():
    """Two representative mixed batches in the real generated caption pack."""
    global process, host, board
    cases = manifest["caption_questions"]
    assert len(cases) == 6, cases
    assert cases[0] == [
        [["text", "Caption with PNG"], ["image", "question.png"]],
        [["text", "Caption with MP4 answer"], ["video", "answer.mp4"]],
    ]
    assert cases[1] == [
        [["video", "question clip.mp4"], ["text", "Caption after video"]],
        [["image", "answer.jpg"], ["text", "Caption after JPEG answer"]],
    ]
    with (output/"host.log").open("w") as log:
        process = subprocess.Popen([str(binary), "--selection-seconds", "0", str(fixtures/"caption-matrix.siq"), "Alice", "Bob"],
            env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            host = wait_window("^SIGame Native Host$")
            board = ""
            park(host, 0, 0, 1000, 720)
            rows = wait_frame(host, "00-host-table", ("choose question", "formats", "next"))
            click(host, rows, "OPEN")
            board = wait_window("^SIGame Player Board$")
            park(board, 1080, 0, 1280, 720)
            wait_frame(board, "00-board-table", ("formats", "100", "200"),
                forbidden=("correct answer", "next", "caption with mp4 answer"))
            rows = wait_frame(host, "01-table", ("choose question", "100"))
            click(host, rows, "100")
            wait_frame(host, "01-caption-png-question-host", ("question", "value 100", "caption with png", "expected answer", "synthetic answer 1"),
                forbidden=("answer revealed", "caption with mp4 answer"),
                image="question.png")
            wait_frame(board, "01-caption-png-question-board", ("100", "caption with png"),
                forbidden=("caption with mp4 answer", "synthetic answer 1", "next"), image="question.png")
            require_no_stale_video("01-answer-video-not-open-before-reveal")
            cmd("xdotool", "windowfocus", host)
            cmd("xdotool", "key", "n")
            first_video = video_frame("01-caption-mp4-answer-video", "answer.mp4")
            wait_frame(host, "01-caption-mp4-answer-host", ("answer revealed", "caption with mp4 answer", "video"),
                forbidden=("caption with png",), hidden_image="question.png")
            wait_frame(board, "01-caption-mp4-answer-board", ("answer", "caption with mp4 answer", "video"),
                forbidden=("caption with png", "next"), hidden_image="question.png")
            rows = wait_frame(host, "01-return", ("answer revealed", "table"))
            click(host, rows, "TABLE")
            require_no_stale_video("01-answer-video-retired-on-table", first_video)
            wait_frame(board, "01-returned-board", ("formats", "200"),
                forbidden=("caption with mp4 answer", "caption with png", "next"), hidden_image="question.png")

            rows = wait_frame(host, "02-table", ("choose question", "200"))
            click(host, rows, "200")
            second_video = video_frame("02-video-caption-question-video", "question clip.mp4", "answer.mp4")
            wait_frame(host, "02-video-caption-question-host", ("question", "value 200", "caption after video", "video", "expected answer", "synthetic answer 2"),
                forbidden=("answer revealed", "caption after jpeg answer"), hidden_image="answer.jpg")
            wait_frame(board, "02-video-caption-question-board", ("200", "caption after video", "video"),
                forbidden=("caption after jpeg answer", "synthetic answer 2", "next"), hidden_image="answer.jpg")
            cmd("xdotool", "windowfocus", host)
            cmd("xdotool", "key", "n")
            require_no_stale_video("02-question-video-retired-on-reveal", second_video)
            wait_frame(host, "02-jpeg-caption-answer-host", ("answer revealed", "caption after jpeg answer"),
                forbidden=("caption after video",), image="answer.jpg")
            wait_frame(board, "02-jpeg-caption-answer-board", ("answer", "caption after jpeg answer"),
                forbidden=("caption after video", "next"), image="answer.jpg")
            # NEXT advances to an unplayed question. None of the four remaining
            # questions opens a video, so observe full old-window retirement
            # and both projections removing the previous JPEG/caption.
            cmd("xdotool", "windowfocus", host)
            cmd("xdotool", "key", "n")
            require_no_stale_video("03-no-video-window-after-next", second_video)
            rows = wait_frame(host, "03-next-host", ("question", "exit"),
                forbidden=("answer revealed", "caption after jpeg answer", "synthetic answer 2"),
                hidden_image="answer.jpg")
            wait_frame(board, "03-next-board", (),
                forbidden=("caption after jpeg answer", "caption after video", "next"), hidden_image="answer.jpg")
            click(host, rows, "EXIT")
            assert process.wait(timeout=10) == 0
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
    print("Native caption + PNG/MP4 and MP4/JPEG + caption visual regressions passed.")

def sequence_visual():
    """Exercise each actual question/reveal batch; EOS never substitutes for NEXT."""
    global process, host, board

    previous_next_end = None

    def next_batch():
        # This is a deliberate user action, not the trailing key/click event
        # of the preceding NEXT. Respect the 250ms stale-input guard without
        # waiting for animation, playback completion, or an arbitrary delay.
        nonlocal previous_next_end
        cmd("xdotool", "windowfocus", host)
        if previous_next_end is not None:
            delay = .350 - (time.monotonic() - previous_next_end)
            if delay > 0:
                time.sleep(delay)
        started = time.monotonic()
        cmd("xdotool", "key", "n")
        previous_next_end = time.monotonic()
        return started, previous_next_end

    def video_helper_pid(asset):
        # The actual host's worker can spawn from any of its Linux threads.
        # Require the exact real helper and its selected SIQ video reference.
        children = set()
        for task in Path(f"/proc/{process.pid}/task").glob("*/children"):
            try:
                children.update(task.read_text().split())
            except FileNotFoundError:
                pass
        matches = []
        for pid in children:
            try:
                args = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
            except FileNotFoundError:
                continue
            args = [os.fsdecode(arg) for arg in args if arg]
            if (len(args) >= 5 and Path(args[0]).name == helper.name
                and args[1:3] == ["siq", "video"] and args[4] == asset):
                matches.append(pid)
        assert len(matches) == 1, (asset, matches)
        return matches[0]

    def assert_early_retirement(name, window, pid, opened_at, first_next_end, second_next_at, duration):
        # Playback cannot have started before the first key was sent. The
        # earliest possible natural EOS is therefore opened_at + duration.
        # Requiring both the real process reaped and X11 window retired
        # before that bound excludes a false pass via natural EOS.
        earliest_eos = opened_at + duration
        spacing = second_next_at - first_next_end
        assert spacing >= .300, (name, "stale/duplicate NEXT", spacing)
        assert second_next_at < earliest_eos, (name, "NEXT already too late", second_next_at-opened_at)
        last_windows = []
        while time.monotonic() < earliest_eos:
            last_windows = live_helper_windows()
            retired = (not Path(f"/proc/{pid}").exists()
                       and not last_windows and window not in windows(".*"))
            retired_at = time.monotonic()
            if retired and retired_at < earliest_eos:
                evidence = {
                    "retired_video_window": window,
                    "retired_helper_pid": pid,
                    "visible_helper_windows": last_windows,
                    "clip_duration_seconds": duration,
                    "deliberate_next_spacing_seconds": spacing,
                    "next_since_video_open_key_seconds": second_next_at-opened_at,
                    "retired_since_video_open_key_seconds": retired_at-opened_at,
                    "retired_before_earliest_natural_eos": True,
                }
                (output/f"{name}.json").write_text(json.dumps(evidence, indent=2))
                print(name, evidence, flush=True)
                return
            time.sleep(.035)
        raise AssertionError((name, "helper not retired before earliest natural EOS", pid, last_windows, duration))

    def both(name, shown, position, answer, reveal=False, judge=False, image=None,
             hidden_image=None, other=()):
        host_only = "correct answer" if reveal else "expected answer"
        host_forbidden = tuple(other) + (() if judge else ("correct p1",))
        if not reveal:
            host_forbidden += ("answer revealed",)
        rows = wait_frame(host, name+"-host",
            tuple(shown) + (position, host_only, answer) + (("correct p1",) if judge else ()),
            forbidden=host_forbidden, image=image, hidden_image=hidden_image)
        wait_frame(board, name+"-board", tuple(shown),
            forbidden=tuple(other) + ("next", "expected answer", answer),
            image=image, hidden_image=hidden_image)
        return rows

    def audio_eos(name, position):
        # The real X11 test sink counts raw decoded buffers; the host status
        # can report that positive count only after the actual backend EOS.
        wait_frame(host, name, (position, "end of clip", "raw audio buffers"))
        seen = json.loads((output / (name+".json")).read_text())["ocr"]
        assert re.search(r"raw audio buffers [1-9][0-9]*", seen), seen

    with (output/"host.log").open("w") as log:
        process = subprocess.Popen([str(binary), "--selection-seconds", "0", str(fixtures/"sequence-matrix.siq"), "Alice", "Bob"],
            env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            host = wait_window("^SIGame Native Host$")
            board = ""
            park(host, 0, 0, 1100, 720)
            rows = wait_frame(host, "00-host-table", ("choose question", "formats", "next"))
            click(host, rows, "OPEN")
            board = wait_window("^SIGame Player Board$")
            park(board, 1200, 0, 1280, 720)
            wait_frame(board, "00-board-table", ("formats", "100", "200", "300"))
            rows = wait_frame(host, "01-table", ("choose question", "100"))
            click(host, rows, "100")
            answer = "synthetic answer 1"
            both("01-text", ("first clue alpha",), "content 1 of 5", answer,
                 other=("last prompt omega", "answer introduction"))
            next_batch()
            old_video = video_frame("02-question-video", "question clip.mp4", "answer.webm")
            both("02-video", ("video question",), "content 2 of 5", answer,
                 other=("answer introduction", "first clue alpha"))
            wait_frame(host, "02-eos", ("end of clip", "content 2 of 5"), forbidden=("answer revealed",))
            wait_frame(board, "02-eos-board", ("video",), forbidden=(answer, "question image clue"))
            next_batch()
            require_no_stale_video("03-retired-question-video", old_video)
            both("03-image", ("question image clue",), "content 3 of 5", answer,
                 image="question.jpg", hidden_image="answer.png", other=("answer introduction",))
            next_batch()
            both("04-audio", ("audio question",), "content 4 of 5", answer,
                 other=("question image clue",), hidden_image="question.jpg")
            audio_eos("04-audio-eos", "content 4 of 5")
            wait_frame(board, "04-eos-board", ("audio",), forbidden=(answer, "last prompt omega"))
            next_batch()
            both("05-last", ("last prompt omega",), "content 5 of 5", answer, judge=True,
                 other=("answer introduction",), hidden_image="question.jpg")
            next_batch()
            both("06-answer-text", ("answer introduction",), "content 1 of 4", answer, reveal=True,
                 other=("last prompt omega", "answer picture caption"))
            next_batch()
            both("07-answer-audio", ("audio answer",), "content 2 of 4", answer, reveal=True,
                 other=("answer introduction",))
            audio_eos("07-answer-audio-eos", "content 2 of 4")
            next_batch()
            both("08-answer-image", ("answer picture caption",), "content 3 of 4", answer, reveal=True,
                 image="answer.png", hidden_image="question.jpg", other=("answer introduction",))
            next_batch()
            answer_video = video_frame("09-answer-video", "answer.webm", "question clip.mp4")
            both("09-answer-video-view", ("video answer",), "content 4 of 4", answer, reveal=True,
                 hidden_image="answer.png", other=("answer picture caption",))
            rows = wait_frame(host, "09-answer-eos", ("end of clip", "content 4 of 4", "table"))
            click(host, rows, "TABLE")
            require_no_stale_video("09-retired-answer-video", answer_video)
            rows = wait_frame(host, "10-table", ("choose question", "200"))
            click(host, rows, "200")
            answer = "synthetic answer 2"
            both("10-audio-caption", ("question tone caption",), "content 1 of 2", answer,
                 other=("second final clue", "answer movie caption"))
            next_batch()
            both("11-text", ("second final clue",), "content 2 of 2", answer,
                 judge=True, other=("question tone caption",))
            opened_at, first_next_end = next_batch()
            early_video = video_frame("12-answer-caption-video", "answer.mp4")
            early_pid = video_helper_pid("answer.mp4")
            duration = float(cmd("ffprobe", "-v", "error", "-show_entries", "format=duration",
                                 "-of", "default=noprint_wrappers=1:nokey=1",
                                 str(fixtures/"assets"/"answer.mp4"), text=True).strip())
            # This still interrupts actual playback, but it is a separate
            # deliberate NEXT outside the stale-double-input guard.
            second_next_at, _ = next_batch()
            assert_early_retirement("13-retired-early-answer-video", early_video, early_pid,
                                    opened_at, first_next_end, second_next_at, duration)
            rows = both("13-answer-summary", ("answer summary",), "content 2 of 2", answer,
                        reveal=True, other=("answer movie caption",))
            click(host, rows, "TABLE")
            rows = wait_frame(host, "14-table", ("choose question", "300"))
            click(host, rows, "300")
            answer = "synthetic answer 3"
            both("14-tail-question", ("tail question clue",), "content 1 of 2", answer,
                 other=("trailing no wait question",))
            next_batch()
            both("15-tail-question", ("trailing no wait question",), "content 2 of 2", answer, judge=True,
                 other=("tail question clue",))
            next_batch()
            both("16-tail-answer", ("waiting answer explanation",), "content 1 of 2", answer,
                 reveal=True, other=("trailing no wait answer",))
            next_batch()
            rows = wait_frame(host, "17-finished", ("game finished", "all questions completed"),
                forbidden=("waiting answer explanation", "trailing no wait answer"))
            wait_frame(board, "17-board-finished", ("game finished",),
                forbidden=(answer, "trailing no wait answer"))
            require_no_stale_video("17-no-stale-video")
            click(host, rows, "EXIT")
            assert process.wait(timeout=10) == 0
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
    print("Native sequential question/answer and real EOS gating passed.")


def asset_box(path, asset):
    """Match actual captured pixels and their geometry, not only one image."""
    original = cv2.imread(str(path))
    frame = cv2.resize(original, None, fx=.5, fy=.5, interpolation=cv2.INTER_AREA)
    h, w = frame.shape[:2]
    template = templates(asset)[0]
    th, tw = template.shape[:2]
    scale = min(w/tw, h/th)
    best = (-1., None)
    while scale * max(th, tw) >= 38:
        width, height = round(tw*scale), round(th*scale)
        if min(width, height) >= 18 and width <= w and height <= h:
            resized = cv2.resize(template, (width, height), interpolation=cv2.INTER_AREA)
            _, score, _, (x, y) = cv2.minMaxLoc(cv2.matchTemplate(frame, resized, cv2.TM_CCOEFF_NORMED))
            crop = frame[y:y+height, x:x+width]
            color_error = float(cv2.absdiff(crop, resized).mean())
            if score > best[0] and color_error < 25:
                best = (float(score), [x*2, y*2, width*2, height*2])
                if score > .98:
                    break
        scale *= .94
    return {"score": best[0], "box": best[1]}


def multi_asset_visual():
    """Observe two separate real images and exact background helper lifecycle."""
    global process, host, board

    def next_batch():
        cmd("xdotool", "windowfocus", host)
        cmd("xdotool", "key", "n")

    def audio_helper(asset=None, old=None):
        # Linux process children belong only to the actual test-host process.
        # Read all its thread child lists: playback spawns on a worker.
        deadline = time.monotonic() + 8
        seen = {}
        while time.monotonic() < deadline:
            seen = {}
            children = set()
            for task in Path(f"/proc/{process.pid}/task").glob("*/children"):
                try:
                    children.update(task.read_text().split())
                except FileNotFoundError:
                    pass
            for pid in children:
                try:
                    args = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
                except FileNotFoundError:
                    continue
                args = [os.fsdecode(arg) for arg in args if arg]
                if len(args) >= 5 and Path(args[0]).name == helper.name:
                    seen[pid] = args[1:5]
            retired = old is None or old not in seen
            if asset is None and not seen and retired:
                return None
            if asset is not None and len(seen) == 1 and retired:
                (pid, args), = seen.items()
                if args[0:2] == ["siq", "audio"] and args[-1] == asset:
                    return pid
            time.sleep(.07)
        raise AssertionError((asset, old, seen))

    def capture_group(window, name, images, *, caption=None, order=None, hidden=(),
                      require=(), forbidden=(), audio=False):
        rows = wait_frame(window, name, tuple(require) + ((caption,) if caption else ())
            + (("audio",) if audio else ()), forbidden=tuple(forbidden), image=images[0])
        path = output / f"{name}.png"
        detected = {asset: asset_box(path, asset) for asset in images}
        absent = {asset: asset_box(path, asset) for asset in hidden}
        assert all(item["score"] >= .84 and item["box"] is not None for item in detected.values()), (name, detected)
        assert all(item["score"] < .80 for item in absent.values()), (name, absent)
        boxes = [detected[asset]["box"] for asset in images]
        centers = [(x+w/2, y+h/2) for x,y,w,h in boxes]
        if len(boxes) == 2:
            x,y,w,h = boxes[0]; a,b,c,d = boxes[1]
            overlap = max(0, min(x+w,a+c)-max(x,a)) * max(0,min(y+h,b+d)-max(y,b))
            assert overlap < .06 * min(w*h, c*d), (name, boxes)
            if order in ("horizontal", "before"):
                assert centers[0][0] < centers[1][0] and abs(centers[0][1]-centers[1][1]) < 160, (name, boxes)
            elif order == "vertical":
                assert centers[0][1] < centers[1][1], (name, boxes)
        if caption:
            # Find a distinctive word from the actual rendered caption. Its
            # y-coordinate is sufficient to check authored visual order.
            words_found = [r for r in rows if norm(r["text"]) == "caption"]
            assert words_found, (name, caption, rows)
            # "Caption" label may also appear nowhere else in this corpus.
            caption_y = min(int(r["top"])+int(r["height"])/2 for r in words_found)
            if order == "before":
                assert caption_y < min(c[1] for c in centers), (name, caption_y, centers)
            elif order == "after":
                assert caption_y > max(c[1] for c in centers), (name, caption_y, centers)
            elif order == "between":
                assert centers[0][1] < caption_y < centers[1][1], (name, caption_y, centers)
        evidence = json.loads((output/f"{name}.json").read_text())
        evidence.update({"detected_images": detected, "hidden_assets": absent, "authored_order": order})
        (output/f"{name}.json").write_text(json.dumps(evidence, indent=2))
        print("GEOMETRY", name, detected, absent, flush=True)
        return rows

    q_images = ("left question.png", "right question.jpg")
    a_images = ("left answer.jpg", "right answer.png")

    def both(name, images, answer, reveal=False, **kwargs):
        hidden = a_images if not reveal else q_images
        capture_group(host, name+"-host", images, hidden=hidden,
            require=("correct answer" if reveal else "expected answer", answer),
            forbidden=() if reveal else ("answer revealed",), **kwargs)
        return capture_group(board, name+"-board", images, hidden=hidden,
            require=(), forbidden=(answer, "expected answer", "next"), **kwargs)

    def eos(name):
        wait_frame(host, name, ("end of clip", "raw audio buffers"))
        ocr_text = json.loads((output/f"{name}.json").read_text())["ocr"]
        assert re.search(r"raw audio buffers [1-9][0-9]*", ocr_text), ocr_text

    with (output/"host.log").open("w") as log:
        process = subprocess.Popen([str(binary), "--selection-seconds", "0", str(fixtures/"multi-asset-matrix.siq"), "Alice", "Bob"],
            env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            host = wait_window("^SIGame Native Host$")
            board = ""
            park(host, 0, 0, 1100, 720)
            rows = wait_frame(host, "00-host", ("choose question", "100", "200", "300", "400"))
            click(host, rows, "OPEN")
            board = wait_window("^SIGame Player Board$")
            park(board, 1200, 0, 1280, 720)
            rows = wait_frame(host, "00-table", ("choose question", "100"))
            click(host, rows, "100")
            both("01-question-two", q_images, "synthetic answer 1", order="horizontal")
            # Verify same active pair on a tall actual window, responsive stack.
            park(board, 1200, 0, 600, 960)
            capture_group(board, "01-question-tall", q_images, hidden=a_images, order="vertical",
                          forbidden=("synthetic answer 1", "next"))
            park(board, 1200, 0, 1280, 720)
            next_batch()
            both("02-answer-two", a_images, "synthetic answer 1", reveal=True, order="horizontal")
            rows = wait_frame(host, "02-return", ("answer revealed", "table"))
            click(host, rows, "TABLE")
            assert audio_helper() is None

            rows = wait_frame(host, "03-table", ("choose question", "200"))
            click(host, rows, "200")
            question_pid = audio_helper("question tone.wav")
            both("03-image-tone", q_images[:1], "synthetic answer 2", audio=True)
            eos("03-question-eos")
            both("03-image-after-eos", q_images[:1], "synthetic answer 2", audio=True)
            next_batch()
            answer_pid = audio_helper("answer tone.ogg", old=question_pid)
            both("04-tone-image", a_images[1:], "synthetic answer 2", reveal=True, audio=True)
            eos("04-answer-eos")
            rows = wait_frame(host, "04-return", ("answer revealed", "table"))
            click(host, rows, "TABLE")
            assert audio_helper(old=answer_pid) is None

            rows = wait_frame(host, "05-table", ("choose question", "300"))
            click(host, rows, "300")
            question_pid = audio_helper("question tone.wav")
            both("05-caption-tone-image", q_images[1:], "synthetic answer 3", caption="Caption with question image and tone",
                 order="before", audio=True)
            next_batch()
            answer_pid = audio_helper("answer tone.ogg", old=question_pid)
            both("06-image-tone-caption", a_images[:1], "synthetic answer 3", reveal=True,
                 caption="Caption after answer image and tone", order="after", audio=True)
            rows = wait_frame(host, "06-return", ("answer revealed", "table"))
            click(host, rows, "TABLE")
            assert audio_helper(old=answer_pid) is None

            rows = wait_frame(host, "07-table", ("choose question", "400"))
            click(host, rows, "400")
            question_pid = audio_helper("question tone.wav")
            both("07-caption-between", q_images, "synthetic answer 4",
                 caption="Caption between two pictures", order="between", audio=True)
            next_batch()
            answer_pid = audio_helper("answer tone.ogg", old=question_pid)
            both("08-caption-before-pair", a_images, "synthetic answer 4", reveal=True,
                 caption="Caption before two answer pictures", order="before", audio=True)
            next_batch()
            assert audio_helper(old=answer_pid) is None
            require_no_stale_video("09-no-stale-video")
            rows = wait_frame(host, "09-finished", ("game finished", "all questions completed"))
            wait_frame(board, "09-board-finished", ("game finished",),
                forbidden=("synthetic answer 4", "caption", "audio"))
            click(host, rows, "EXIT")
            assert process.wait(timeout=10) == 0
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
    print("Native simultaneous-image geometry, background audio and phase lifecycle passed.")


if mode == "--multi":
    multi_asset_visual()
    raise SystemExit(0)

if mode == "--sequence":
    sequence_visual()
    raise SystemExit(0)

if mode == "--captions":
    caption_visual()
    raise SystemExit(0)

with (output/"host.log").open("w") as log:
    process = subprocess.Popen([str(binary), "--selection-seconds", "0", str(fixtures/"media-matrix.siq"), "Alice", "Bob"],
        env=env, stdout=log, stderr=subprocess.STDOUT)
    try:
        host = wait_window("^SIGame Native Host$")
        board = ""  # wait_frame uses this after board is opened
        park(host, 0, 0, 1000, 720)
        rows = wait_frame(host, "00-host-table", ("choose question", "formats", "next"))
        click(host, rows, "OPEN")
        board = wait_window("^SIGame Player Board$")
        park(board, 1080, 0, 1280, 720)
        wait_frame(board, "00-board-table", ("formats", "100", "1500"),
            forbidden=("correct answer", "next"))
        # Ordered picks, not random. Every question and answer in the manifest
        # is opened using the actual host's clickable cells.
        for number, (question, answer) in enumerate(manifest["questions"], 1):
            price = str(number*100)
            prefix = f"{number:02d}-{question[0]}-to-{answer[0] if answer else 'text'}"
            rows = wait_frame(host, prefix+"-table", ("choose question", price))
            click(host, rows, price)
            if question[0] == "video":
                video_frame(prefix+"-question-video", question[1],
                    answer[1] if answer and answer[0] == "video" else None)
            qtext = question[1] if question[0]=="text" else None
            canonical = f"Synthetic answer {number}"
            atext = answer[1] if answer and answer[0]=="text" else canonical
            qimage = question[1] if question[0]=="image" else None
            aimage = answer[1] if answer and answer[0]=="image" else None
            qrequire = (qtext,) if qtext else ((question[0],) if question[0] != "image" else ())
            explicit_text = (atext,) if atext != canonical else ()
            wait_frame(host, prefix+"-question-host", ("question", "value "+price, *qrequire,
                "expected answer", canonical), forbidden=("answer revealed", "correct answer", *explicit_text),
                image=qimage, hidden_image=aimage)
            wait_frame(board, prefix+"-question-board", (price, *qrequire),
                forbidden=("correct answer", "expected answer", canonical, atext, "next"),
                image=qimage, hidden_image=aimage)
            if answer and answer[0] == "video" and question[0] != "video":
                require_no_stale_video(prefix+"-answer-video-not-open-before-reveal")
            # Keyboard NEXT uses the existing real host input, just like mouse NEXT.
            cmd("xdotool", "windowfocus", host)
            cmd("xdotool", "key", "n")
            if answer and answer[0] == "video":
                video_frame(prefix+"-answer-video", answer[1],
                    question[1] if question[0] == "video" else None)
            # Media reveals must show the correct asset/type; the independent
            # textual judgement answer may additionally be visible.
            arequire = (atext,) if not answer or answer[0] == "text" else ((answer[0],) if answer[0] != "image" else ())
            wait_frame(host, prefix+"-answer-host", ("answer revealed", "correct answer", canonical, *arequire),
                image=aimage, hidden_image=qimage)
            wait_frame(board, prefix+"-answer-board", ("answer", *arequire),
                forbidden=("next",), image=aimage, hidden_image=qimage)
            if number < len(manifest["questions"]):
                rows = wait_frame(host, prefix+"-return", ("answer revealed", "table"))
                click(host, rows, "TABLE")
        cmd("xdotool", "windowfocus", host)
        cmd("xdotool", "key", "n")
        wait_frame(host, "99-finished-host", ("game finished",))
        wait_frame(board, "99-finished-board", ("game finished",))
        rows = wait_frame(host, "99-exit", ("game finished", "exit"))
        click(host, rows, "EXIT")
        assert process.wait(timeout=10) == 0
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
print("Native media question/reveal screenshot and real video frame matrix passed.")
