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

assert len(sys.argv) in (4, 5), "expected host binary, fixture directory, evidence directory, optional --captions or --sequence"
binary, fixtures, output = (Path(arg).resolve() for arg in sys.argv[1:4])
mode = sys.argv[4] if len(sys.argv) == 5 else ""
assert mode in ("", "--captions", "--sequence")
output.mkdir(parents=True, exist_ok=True)
helper = Path(os.environ["SI_MEDIA_PLAYER"]).resolve()
assert helper.is_file(), helper
manifest = json.loads((fixtures / "manifest.json").read_text())
assert len(manifest["questions"]) == 15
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
        process = subprocess.Popen([str(binary), str(fixtures/"caption-matrix.siq"), "Alice", "Bob"],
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

    def next_batch():
        cmd("xdotool", "windowfocus", host)
        cmd("xdotool", "key", "n")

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
        process = subprocess.Popen([str(binary), str(fixtures/"sequence-matrix.siq"), "Alice", "Bob"],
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
            next_batch()
            early_video = video_frame("12-answer-caption-video", "answer.mp4")
            # Early explicit NEXT must retire the previous helper; no waiting
            # for automatic playback completion or hidden engine steps.
            next_batch()
            require_no_stale_video("13-retired-early-answer-video", early_video)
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


if mode == "--sequence":
    sequence_visual()
    raise SystemExit(0)

if mode == "--captions":
    caption_visual()
    raise SystemExit(0)

with (output/"host.log").open("w") as log:
    process = subprocess.Popen([str(binary), str(fixtures/"media-matrix.siq"), "Alice", "Bob"],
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
