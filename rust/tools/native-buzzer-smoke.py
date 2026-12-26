#!/usr/bin/env python3
"""Real native window + real local HTTP player button regression; no state injection."""
import csv
import io
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit
from urllib.request import Request, urlopen
from urllib.error import HTTPError, URLError
from zipfile import ZipFile, ZIP_DEFLATED
from xvfb_startup import mark_host_window, record_pre_window_exit

binary, evidence = (Path(a).resolve() for a in sys.argv[1:])
evidence.mkdir(parents=True, exist_ok=True)
fixture = Path(__file__).resolve().parents[1]/"fixtures"/"host-text"
pack = evidence/"host-text.siq"
with ZipFile(pack, "w", ZIP_DEFLATED) as z:
    for name in ("content.xml", "[Content_Types].xml"):
        z.write(fixture/name, name)

def cmd(*argv, **kwargs):
    return subprocess.check_output(argv, stderr=subprocess.PIPE, timeout=15, **kwargs)

def search(title):
    try:
        return cmd("xdotool", "search", "--onlyvisible", "--name", title, text=True).split()
    except subprocess.CalledProcessError:
        return []

def capture(window, path):
    cmd("xdotool", "windowraise", window)
    g = dict(line.split("=", 1) for line in cmd("xdotool", "getwindowgeometry", "--shell", window, text=True).splitlines() if "=" in line)
    cmd("import", "-window", "root", "-crop", f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}", "+repage", str(path))

def ocr(path):
    mask = cmd("convert", str(path), "-colorspace", "Gray", "-threshold", "55%", "-negate", "png:-")
    data = subprocess.run(["tesseract", "stdin", "stdout", "-l", "eng", "--psm", "11", "tsv"], input=mask,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True, timeout=15).stdout.decode()
    words = [r for r in csv.DictReader(io.StringIO(data), delimiter="\t") if r.get("text", "").strip()]
    return " ".join(r["text"] for r in words).casefold(), words

def wait(window, require, *, forbidden=(), output=None, timeout=25):
    # Invite screenshots may include capabilities. Keep them in a temporary
    # directory only, never in uploaded artifacts. Other frames are retained.
    deadline = time.monotonic()+timeout
    with tempfile.TemporaryDirectory() as temp:
        path = output or Path(temp)/"frame.png"
        while time.monotonic()<deadline:
            assert process.poll() is None, "host exited"
            capture(window, path)
            seen, words = ocr(path)
            if all(word.casefold() in seen for word in require) and not any(word.casefold() in seen for word in forbidden):
                if output:
                    output.with_suffix(".txt").write_text(seen)
                return seen, words
            time.sleep(.2)
        raise AssertionError((require, forbidden, seen if output else "private invite screen OCR failed"))

def click(window, words, label, occurrence=0):
    matches = [r for r in words if r["text"].casefold() == label.casefold()]
    if not matches:
        raise AssertionError(f"control {label} not visible")
    r = matches[occurrence]
    cmd("xdotool", "windowraise", window)
    cmd("xdotool", "windowfocus", window)
    cmd("xdotool", "mousemove", "--window", window, str(int(r["left"])+int(r["width"])//2),
        str(int(r["top"])+int(r["height"])//2))
    # Wait for the native event loop to process pointer movement before click.
    time.sleep(.15)
    cmd("xdotool", "click", "1")
    time.sleep(.15)
    if label != "EXIT":
        cmd("xdotool", "mousemove", "--window", window, "3", "3")

def request(link, endpoint, epoch=None):
    parsed = urlsplit(link)
    headers = {"Authorization": "Bearer "+parsed.fragment}
    if epoch is not None:
        headers["X-Buzzer-Epoch"] = epoch
    req = Request(f"http://{parsed.netloc}/{endpoint}", headers=headers,
        method="GET" if epoch is None else "POST")
    try:
        with urlopen(req, timeout=3) as response:
            return response.status, response.read().decode()
    except HTTPError as e:
        return e.code, e.read().decode()

def state(link):
    code, body = request(link, "state")
    assert code == 200
    parts = body.split("\n")
    assert len(parts) == 6, "invalid state response"
    return parts

def phase(link, expected):
    until = time.monotonic()+8
    while time.monotonic()<until:
        current = state(link)
        if current[1]==expected:
            return current
        time.sleep(.15)
    raise AssertionError(f"expected player state {expected}; got {current[:2]}")

def seconds(text):
    # OCR may put whitespace around the colon. Do not compare screenshot
    # bytes: use the displayed answer clock value on the actual native host.
    match = re.search(r"answer\s+(\d{1,2})\s*[:.]\s*(\d{2})", text)
    assert match, f"answer clock not recognized: {text}"
    return int(match[1])*60+int(match[2])

env=dict(os.environ, WINIT_UNIX_BACKEND="x11")
with (evidence/"host.log").open("w") as log:
    process=subprocess.Popen([str(binary),"--selection-seconds","0","--buzzer",str(pack),"Alice","Bob"],env=env,stdout=log,stderr=subprocess.STDOUT)
    try:
        until=time.monotonic()+25
        while time.monotonic()<until:
            ids=search("^SIGame Native Host$")
            if ids:
                mark_host_window(evidence, ids)
            if len(ids)==1:
                host=ids[0];break
            if process.poll() is not None:
                record_pre_window_exit(evidence, process.returncode)
                raise AssertionError(f"host failed to start: {process.returncode}")
            time.sleep(.2)
        else: raise AssertionError("host window not found")
        cmd("xdotool","windowsize",host,"1366","850")
        deadline=time.monotonic()+8
        while time.monotonic()<deadline:
            cmd("xdotool","windowmove",host,"0","0")
            geom=dict(line.split("=",1) for line in cmd("xdotool","getwindowgeometry","--shell",host,text=True).splitlines() if "=" in line)
            if abs(int(geom["X"]))<=2 and abs(int(geom["Y"]))<=2 and (int(geom["WIDTH"]),int(geom["HEIGHT"]))==(1366,850):
                break
            time.sleep(.15)
        else: raise AssertionError(f"unconfirmed native host geometry: {geom}")
        _, words=wait(host,("choose question","player links","next"),output=evidence/"01-table.png")
        # A click can be delivered before the initial resize/focus event settles.
        # Retry once only after the actual closed panel is still visible; never
        # toggle an already-open panel or substitute an injected invite.
        for attempt in range(2):
            click(host,words,"LINKS")
            try:
                _,words=wait(host,("hide player links","Alice","Bob"),output=evidence/"01b-invites-open.png",timeout=8)
                break
            except AssertionError:
                if attempt: raise
                _,words=wait(host,("player links","choose question"),forbidden=("hide player links",),timeout=5)
        links=[]
        for name in ("Alice","Bob"):
            _, words=wait(host,("hide player links",name))
            click(host,words,name)
            _, words=wait(host,("copy link",))
            click(host,words,"COPY")
            # clipboard comes from actual Iced COPY LINK, not test-only state.
            deadline=time.monotonic()+5
            while time.monotonic()<deadline:
                try:
                    link=cmd("xclip","-selection","clipboard","-o",text=True).strip()
                except subprocess.CalledProcessError:
                    time.sleep(.1); continue
                parsed=urlsplit(link)
                if link not in links and parsed.hostname=="127.0.0.1" and re.fullmatch(r"[a-f0-9]{64}",parsed.fragment):
                    break
                time.sleep(.1)
            else: raise AssertionError("private clipboard link was not copied")
            links.append(link)
        _, words=wait(host,("hide player links",))
        click(host,words,"HIDE")
        assert links[0]!=links[1]
        a,b=links
        assert state(a)[4]=="Alice" and state(b)[4]=="Bob"
        assert state(a)[1]=="closed"
        assert request(a,"press",state(a)[0])[0]==409
        code,page=request(a,"")
        assert code==200 and "BUZZ" in page and "/player.js" in page
        _, words=wait(host,("choose question","200"),output=evidence/"02-ready.png")
        click(host,words,"200")
        _, words=wait(host,("question","what is 7 times 8","open buttons","pause clocks"),output=evidence/"03-question.png")
        # Paused clocks must not stop GUI winner polling.
        click(host,words,"Pause")
        paused,words=wait(host,("resume clocks","paused","open buttons"),output=evidence/"04-paused.png")
        time.sleep(2)
        paused_later,words=wait(host,("resume clocks","paused","open buttons"),output=evidence/"05-still-paused.png")
        assert seconds(paused)==seconds(paused_later)
        old_epoch=state(a)[0]
        click(host,words,"OPEN",occurrence=-1) # OPEN BUTTONS, not top OPEN BOARD
        opened=phase(a,"armed")[0]
        assert opened!=old_epoch and phase(b,"armed")[0]==opened
        assert request(a,"press",old_epoch)[0]==409
        assert request(a,"press",opened)==(200,"accepted")
        assert request(b,"press",opened)[0]==409
        assert request(a,"press",opened)[0]==409
        _,words=wait(host,("first buzz: alice","what is 7 times 8","reopen buttons"),output=evidence/"06-first-winner.png")
        assert state(b)[3]=="Alice"
        # Verify no automatic answer/scoring and normal NEXT still works.
        cmd("xdotool","windowfocus",host)
        cmd("xdotool","key","n")
        _,words=wait(host,("answer revealed","56","player links"),output=evidence/"07-reveal.png")
        assert state(a)[2]=="0"
        click(host,words,"TABLE")
        _,words=wait(host,("choose question","next"),output=evidence/"08-table-reset.png")
        assert state(a)[1]=="closed" and state(a)[2]==""
        assert request(a,"press",opened)[0]==409
        click(host,words,"EXIT")
        assert process.wait(timeout=10)==0
        try:
            state(a)
        except (URLError, ConnectionError):
            pass
        else:
            raise AssertionError("listener still accepts after host exit")
        print("Native timer pause and authenticated first-press-wins host/HTTP regression passed.")
    finally:
        if process.poll() is None:
            process.terminate()
            try: process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill();process.wait()
