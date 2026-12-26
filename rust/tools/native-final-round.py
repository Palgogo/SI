#!/usr/bin/env python3
"""Drive an actual native two-window final: no state injection, only X11 input/OCR."""
import csv
import io
import os
from pathlib import Path
import re
import subprocess
import sys
import time

binary, pack, output = (Path(arg).resolve() for arg in sys.argv[1:4])
output.mkdir(parents=True, exist_ok=True)


def cmd(*args):
    return subprocess.check_output(args, timeout=15, text=True, stderr=subprocess.PIPE)


def geom(window):
    return dict(line.split("=", 1) for line in cmd("xdotool", "getwindowgeometry", "--shell", window).splitlines() if "=" in line)


def park(window, x, y, w, h):
    cmd("xdotool", "windowsize", window, str(w), str(h))
    until = time.monotonic() + 10
    while time.monotonic() < until:
        cmd("xdotool", "windowmove", window, str(x), str(y))
        g = geom(window)
        if [int(g[k]) for k in ("X", "Y", "WIDTH", "HEIGHT")] == [x, y, w, h]:
            return
        time.sleep(.25)
    raise AssertionError(f"bad window geometry {g}")


def capture(window, path):
    g = geom(window)
    cmd("import", "-window", "root", "-crop", f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}", "+repage", str(path))


def normalize(text):
    text = re.sub(r"-\s*(?=\d)", " minus ", text.lower().replace("−", "-"))
    return " ".join(re.sub(r"[^a-z0-9 ]", " ", text).split())


def ocr(path, crop=None, psm="11"):
    args = ["convert", str(path)]
    if crop:
        args += ["-crop", crop, "+repage"]
    mask = subprocess.check_output(args + ["-colorspace", "Gray", "-threshold", "55%", "-negate", "png:-"], timeout=15)
    data = subprocess.run(["tesseract", "stdin", "stdout", "-l", "eng", "--psm", psm, "tsv"], input=mask, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True, timeout=15).stdout.decode()
    words = [r for r in csv.DictReader(io.StringIO(data), delimiter="\t") if r.get("text", "").strip()]
    return normalize(" ".join(r["text"] for r in words)), words


def find_window(name, process):
    until = time.monotonic() + 25
    while time.monotonic() < until:
        if process.poll() is not None:
            raise AssertionError(f"native process exited {process.returncode}")
        try:
            return cmd("xdotool", "search", "--onlyvisible", "--name", f"^{name}$").split()[0]
        except (IndexError, subprocess.CalledProcessError):
            time.sleep(.25)
    raise AssertionError(f"window not found: {name}")


def frame(window, name, required=(), forbidden=(), board=False, scores=None):
    path = output / f"{name}.png"
    until = time.monotonic() + 25
    rendered = ""
    while time.monotonic() < until:
        if process.poll() is not None:
            raise AssertionError(f"native process exited during {name}")
        cmd("xdotool", "windowraise", window)
        capture(window, path)
        rendered, words = ocr(path)
        g = geom(window)
        w, h = int(g["WIDTH"]), int(g["HEIGHT"])
        valid_render = True
        if board:
            # X11 can report new geometry before Iced redraws; a stale frame
            # occupies only the old top-left rectangle. Require the actual
            # opaque board background near the resized lower-right corner.
            blue=float(cmd("convert",str(path),"-format",f"%[fx:p{{{w-10},{h-10}}}.b]","info:"))
            valid_render = blue > 0.08
            body, _ = ocr(path, f"{int(w*.96)}x{int(h*.84)}+{int(w*.02)}+{int(h*.15)}", "6")
            rendered += " " + body
        card_texts = []
        if scores:
            # OCR the name and numeric score separately. A sparse whole-card
            # OCR reads a single zero as 'oo'; restricting the score row to
            # signed digits is both more accurate and a stricter assertion.
            valid_scores = True
            for i, wanted in enumerate(scores):
                wanted_name, wanted_score = wanted.split(" ",1)
                x, width = int(w*i/4)+10, int(w/4)-20
                card_name, _ = ocr(path, f"{width}x{int(h*.06)}+{x}+0", "7")
                score_data = subprocess.check_output([
                    "convert",str(path),"-crop",f"{width}x{int(h*.056)}+{x}+{int(h*.064)}","+repage",
                    "-colorspace","Gray","-threshold","55%","-negate","-trim","+repage","-bordercolor","white","-border","8","-resize","300%","png:-"
                ],timeout=15)
                def numeric_ocr(psm):
                    return subprocess.run(["tesseract","stdin","stdout","-l","eng","--psm",psm,"-c","tessedit_char_whitelist=-0123456789"],input=score_data,stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=True,timeout=15).stdout.decode().strip()
                score = numeric_ocr("7")
                if not re.fullmatch(r"-?\d+", score):
                    score = numeric_ocr("6")
                expected = wanted_score.replace("minus ","-")
                valid_scores &= (card_name == normalize(wanted_name) and score == expected)
                card_texts.append(f"{card_name} {score}")
        else:
            valid_scores = True
        if (all(normalize(s) in rendered for s in required)
                and not any(normalize(s) in rendered for s in forbidden)
                and valid_scores and valid_render):
            (output / f"{name}.txt").write_text(rendered + "\n" + " | ".join(card_texts) + "\n")
            print(name, rendered, card_texts, flush=True)
            return words
        time.sleep(.25)
    (output / f"{name}.txt").write_text(rendered + "\n" + " | ".join(card_texts) + "\n")
    raise AssertionError(f"{name}: expected={required}, forbidden={forbidden}, scores={scores}, rendered={rendered}, cards={card_texts}")


def click(words, label, occ=0):
    matches = [r for r in words if normalize(r["text"]) == normalize(label)]
    if not matches or not -len(matches) <= occ < len(matches):
        raise AssertionError(f"cannot click {label!r}: {[r['text'] for r in words]}")
    r = matches[occ]
    cmd("xdotool", "windowraise", host)
    cmd("xdotool", "windowfocus", host)
    cmd("xdotool", "mousemove", "--window", host, str(int(r["left"])+int(r["width"])//2), str(int(r["top"])+int(r["height"])//2), "click", "1")
    # EXIT destroys the host immediately. Do not send mouse input to a
    # window that is meant to disappear; process.wait below verifies exit.
    if normalize(label) != "exit":
        cmd("xdotool", "mousemove", "--window", host, "3", "3")
        time.sleep(.15)


def next_button(words):
    # The host help text also contains NEXT. Click the bottom control, not
    # the explanatory prose; OCR reading order is not a UI action contract.
    candidates = [r for r in words if normalize(r["text"]) == "next"]
    target = max(candidates, key=lambda r: int(r["top"]))
    click([target], "NEXT")


def host_frame(name, required=(), forbidden=()):
    return frame(host, name, required, forbidden)


def board_frame(name, required=(), forbidden=(), scores=None):
    return frame(board, name, required, forbidden, board=True, scores=scores)


with (output / "host.log").open("w") as log:
    process = subprocess.Popen([str(binary), "--selection-seconds", "0", str(pack), "Alice", "Bob", "Carol", "Dave"], env=dict(os.environ,WINIT_UNIX_BACKEND="x11"), stdout=log, stderr=subprocess.STDOUT)
    try:
        host = find_window("SIGame Native Host",process)
        park(host,0,0,1100,800)
        words = host_frame("01-table",("choose question","100","200","300"))
        click(words,"OPEN")
        board = find_window("SIGame Player Board",process)
        park(board,1170,0,1280,720)
        for index, price, prompt, answer, verdict, player in [
            (1,100,"triangle","Three","Correct","P1"),
            (2,200,"minutes","Sixty","Correct","P2"),
            (3,300,"week","Seven","Incorrect","P3"),
        ]:
            words=host_frame(f"02-{index}-table",("choose question",str(price)))
            click(words,str(price))
            words=host_frame(f"03-{index}-question",("question",prompt,answer,verdict,player))
            # Player labels occur in both Correct/Incorrect rows, choose the
            # intended verdict by locating its Pn on the same line.
            target=None
            for r in words:
                if normalize(r['text'])==normalize(player):
                    for v in words:
                        if (normalize(v['text'])==normalize(verdict)
                                and abs(int(v['top'])-int(r['top']))<7
                                and 0 <= int(r['left'])-(int(v['left'])+int(v['width'])) <= 20):
                            target=r; break
                    if target: break
            if target is None:
                raise AssertionError(f"missing {verdict} {player}")
            click([target],player)
            name = ["Alice", "Bob", "Carol"][index-1]
            expected_score = f"{name} {'minus ' if verdict == 'Incorrect' else ''}{price}"
            words=host_frame(f"04-{index}-reveal",("answer revealed",answer,expected_score))
            click(words,"TABLE")
        words=host_frame("05-final-themes-host",("final theme elimination","History","Nature","Astronomy"))
        for w,h in [(1920,1080),(820,640),(1280,720)]:
            park(board,1170,0,w,h)
            board_frame(f"05-themes-{w}",("final themes","History","Nature","Astronomy"),("Saturn","planet"),scores=("Alice 100","Bob 200","Carol minus 300","Dave 0"))
        click(words,"History")
        words=host_frame("06-theme-removed-host",("removed History","Nature","Astronomy"))
        board_frame("06-theme-removed-board",("Nature","Astronomy"),("History","Saturn"))
        click(words,"Nature")
        words=host_frame("07-wagers-host",("final wagers","Alice","Bob","not eligible","Astronomy"),("Saturn","planet"))
        board_frame("07-wagers-board",("Astronomy","place your wagers"),("Saturn","planet","maximum","125"),scores=("Alice 100","Bob 200","Carol minus 300","Dave 0"))
        # Alice goes all-in; Bob's distinct wager is keyed through the actual
        # numeric text field (located from the rendered maximum label).
        first_zero = next(r for r in words if normalize(r['text']) == "zero")
        all_in = next(r for r in words if normalize(r['text']).startswith("all") and abs(int(r['top'])-int(first_zero['top']))<10 and int(r['left'])>int(first_zero['left']))
        click([all_in],all_in['text'])
        words=host_frame("08-first-wager",("final wagers","Alice","Bob","maximum 100","maximum 200"))
        labels=[r for r in words if normalize(r['text'])=="maximum"]
        if len(labels)<2:
            raise AssertionError(f"two visible wager input labels required: {words}")
        y=int(labels[1]["top"])+int(labels[1]["height"])+25
        cmd("xdotool","windowraise",host)
        cmd("xdotool","windowfocus",host)
        cmd("xdotool","mousemove","--window",host,"100",str(y),"click","1")
        cmd("xdotool","key","ctrl+a")
        cmd("xdotool","type","--delay","180","125")
        words=host_frame("09-both-wagers",("125","maximum 200","final wagers"),("Saturn",))
        board_frame("09-hidden-wagers",("place your wagers",),("125","Saturn"),scores=("Alice 100","Bob 200","Carol minus 300","Dave 0"))
        next_button(words)
        words=host_frame("10-final-question-host",("final question","Saturn","rings","wager 100","wager 125"))
        for w,h in [(1920,1080),(820,640),(1280,720)]:
            park(board,1170,0,w,h)
            board_frame(f"10-question-{w}",("Astronomy","rings"),("Saturn","125","wager"),scores=("Alice 100","Bob 200","Carol minus 300","Dave 0"))
        # With one player's verdict recorded the audience has neither the
        # correct answer nor changed scores. The host can correct a verdict.
        cmd("xdotool","windowraise",host)
        cmd("xdotool","windowfocus",host)
        cmd("xdotool","key","n")
        words=host_frame("10-incomplete-final-next",("final question","record a verdict"))
        click(words,"Correct",0)
        words=host_frame("11-one-verdict",("Correct P1 set","final question"))
        board_frame("11-one-verdict-board",("rings",),("Saturn","125"),scores=("Alice 100","Bob 200","Carol minus 300","Dave 0"))
        click(words,"Incorrect",1)
        words=host_frame("12-all-verdicts",("Correct P1 set","Incorrect P2 set","final question"))
        next_button(words)
        words=host_frame("13-final-reveal-host",("answer revealed","Saturn","Alice 200","Bob 75"))
        for w,h in [(1920,1080),(820,640),(1280,720)]:
            park(board,1170,0,w,h)
            board_frame(f"13-reveal-{w}",("right answer","Saturn"),("rings","125"),scores=("Alice 200","Bob 75","Carol minus 300","Dave 0"))
        next_button(words)
        words=host_frame("14-finished-host",("game finished","Alice 200","Bob 75"),("Saturn",))
        board_frame("14-finished-board",("final scores",),("Saturn","rings"),scores=("Alice 200","Bob 75","Carol minus 300","Dave 0"))
        click(words,"EXIT")
        assert process.wait(timeout=10)==0,"native host did not shut down cleanly"
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=5)
