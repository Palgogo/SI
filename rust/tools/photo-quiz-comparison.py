#!/usr/bin/env python3
"""Exercise the same playable quiz in actual C# and Rust host windows.
Run each mode in independent Xvfb sessions. Screenshots are actual X11 pixels.
"""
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

mode, binary, pack, out = sys.argv[1:]
assert mode in ("original", "rust")
binary, pack, out = map(lambda p: Path(p).resolve(), (binary, pack, out))
out.mkdir(parents=True, exist_ok=True)
repo = Path(__file__).resolve().parents[2]
benchmark = None
if os.getenv("SI_BENCHMARK") == "1":
    from bench_metrics import Metrics
    benchmark = Metrics(out, mode)
board_size = tuple(map(int, os.getenv("SI_BENCH_BOARD_SIZE", "1280x720").split("x")))
assert len(board_size) == 2 and min(board_size) > 0
assets = repo/"rust/fixtures/photo-quiz"
ui = repo/"tools/linux/vscreen/ui.py"
cv2.setNumThreads(1)
def cmd(*args):
    return sp.check_output(args, stderr=sp.PIPE, timeout=15, text=True)
def windows(pattern):
    try: return cmd("xdotool","search","--onlyvisible","--name",pattern).split()
    except sp.CalledProcessError: return []
def geom(win):
    return {k:int(v) for k,v in (line.split("=",1) for line in cmd("xdotool","getwindowgeometry","--shell",win).splitlines() if "=" in line) if k in {"WIDTH","HEIGHT","X","Y"}}
def park(win,x,y,w,h):
    cmd("xdotool","windowsize",win,str(w),str(h))
    deadline=time.monotonic()+10
    while time.monotonic()<deadline:
        cmd("xdotool","windowmove",win,str(x),str(y))
        g=geom(win)
        if abs(g["X"]-x)<=2 and abs(g["Y"]-y)<=2 and g["WIDTH"]==w and g["HEIGHT"]==h: return
        time.sleep(.25)
    raise RuntimeError(f"window geometry not confirmed {g}")
def capture(win,path):
    cmd("xdotool","windowraise",win)
    g=geom(win)
    cmd("import","-window","root","-crop",f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}","+repage",str(path))
def wait_window(name):
    deadline=time.monotonic()+30
    while time.monotonic()<deadline:
        found=windows(name)
        if found: return found[0]
        if process.poll() is not None: raise RuntimeError(f"early process exit {process.returncode}")
        time.sleep(.05 if benchmark else .2)
    raise RuntimeError(f"missing window {name}")
def words(path):
    mask=sp.check_output(["convert",str(path),"-colorspace","Gray","-threshold","55%","-negate","png:-"],timeout=15)
    p=sp.run(["tesseract","stdin","stdout","-l","eng+rus","--psm","11","tsv"],input=mask,stdout=sp.PIPE,stderr=sp.PIPE,timeout=15,check=True)
    rows=[r for r in csv.DictReader(io.StringIO(p.stdout.decode()),delimiter="\t") if r.get("text","").strip()]
    return " ".join(r["text"] for r in rows),rows
def norm(s):
    # Tesseract's mixed English/Russian recognition can use visually
    # identical Latin letters in Cyrillic words.
    return re.sub(r"[^a-zа-яё0-9]+","",s.casefold()).translate(str.maketrans("асекмортухвн","acekmoptyxbh"))

def read_board_text(path):
    raw,_=words(path)
    # The answer is large, centered, and sometimes classified as Latin.
    # A Russian-only pass and central crop avoid that ambiguity.
    h,w=cv2.imread(str(path)).shape[:2]
    mask=sp.check_output(["convert",str(path),"-gravity","center","-crop",f"{int(w*.90)}x{int(h*.65)}+0+0","+repage",
        "-colorspace","Gray","-threshold","55%","-negate","-trim","+repage",
        "-bordercolor","white","-border","12","png:-"],timeout=15)
    p=sp.run(["tesseract","stdin","stdout","-l","rus","--psm","6"],input=mask,
        stdout=sp.PIPE,stderr=sp.PIPE,timeout=15,check=True)
    return raw + " " + p.stdout.decode()
def match(path,name,fast=False):
    screen=cv2.imread(str(path))
    image=cv2.imread(str(assets/name))
    assert screen is not None and image is not None
    ratio=min(.5,640/max(screen.shape[:2])) if fast else .5
    screen=cv2.resize(screen,None,fx=ratio,fy=ratio,interpolation=cv2.INTER_AREA)
    h,w=screen.shape[:2]; ih,iw=image.shape[:2]
    scale=min(w/iw,h/ih); best=0.
    # A game photograph must cover a meaningful region, not match a
    # tiny table-cell fragment. Also compare absolute RGB values, since
    # a mostly black photograph can otherwise correlate with dark UI.
    while scale*max(ih,iw)>=(max(40,220*ratio) if fast else 110):
        size=(max(1,round(iw*scale)),max(1,round(ih*scale)))
        if min(size)>=18 and size[0]<=w and size[1]<=h:
            template=cv2.resize(image,size,interpolation=cv2.INTER_AREA)
            _,score,_,location=cv2.minMaxLoc(cv2.matchTemplate(screen,template,cv2.TM_CCOEFF_NORMED))
            x,y=location
            crop=screen[y:y+size[1],x:x+size[0]]
            error=float(cv2.absdiff(crop,template).mean())
            if error<22:
                best=max(best,float(score))
                if best>.96: break
        scale*=.94
    return best
def observe(name, image=None, text=None, hide=None, require=True, attempts=8, expected=None, deadline_seconds=None):
    boardpath=out/(name+"-board.png"); hostpath=out/(name+"-host.png")
    last={}
    deadline=time.monotonic()+deadline_seconds if deadline_seconds is not None else None
    for _ in range(attempts):
        if deadline is not None and time.monotonic()>=deadline:
            break
        capture(board,boardpath); capture(host,hostpath)
        raw,_=words(boardpath)
        if text is not None and norm(text) not in norm(raw):
            raw=read_board_text(boardpath)
        score=match(boardpath,image) if image else None
        hidden=match(boardpath,hide) if hide else None
        host_raw=""
        expected_ok=True
        if expected is not None and mode=="rust":
            # Both windows are captured from actual X11 pixels before any
            # NEXT click. Check the visible canonical answer on the moderator
            # window, and ensure the identical text and label are absent from
            # the audience window until the ordinary reveal.
            host_raw,_=words(hostpath)
            expected_ok=(
                norm("Expected answer") in norm(host_raw)
                and norm(expected) in norm(host_raw)
                and norm(expected) not in norm(read_board_text(boardpath))
                and norm("Expected answer") not in norm(raw)
            )
        last={"text":raw,"host_text":host_raw,"expected_host_answer":expected if mode=="rust" else None,
              "image":image,"match":score,"hidden":hide,"hidden_match":hidden}
        ok=(text is None or norm(text) in norm(raw)) and (score is None or score>=.80) and (hidden is None or hidden<.74) and expected_ok
        if ok:
            (out/(name+".json")).write_text(json.dumps(last,ensure_ascii=False,indent=2))
            print(name,last,flush=True)
            return True
        time.sleep(.4)
    (out/(name+".json")).write_text(json.dumps(last,ensure_ascii=False,indent=2))
    if require: raise AssertionError((name,last,text))
    return False
def region_ocr(path, bounds, *, languages, psm, dark_background, scale=2,
               whitelist=None, tsv=False):
    """OCR the actual, narrowly scoped host region, not global text order."""
    screen=cv2.imread(str(path))
    assert screen is not None
    x,y,w,h=bounds
    crop=screen[y:y+h,x:x+w]
    assert crop.size
    gray=cv2.cvtColor(crop,cv2.COLOR_BGR2GRAY)
    threshold=cv2.THRESH_BINARY_INV if dark_background else cv2.THRESH_BINARY
    mask=cv2.threshold(gray,140,255,threshold)[1]
    mask=cv2.resize(mask,None,fx=scale,fy=scale,interpolation=cv2.INTER_CUBIC)
    args=["tesseract","stdin","stdout","-l",languages,"--psm",str(psm)]
    if whitelist: args+=["-c","tessedit_char_whitelist="+whitelist]
    if tsv: args.append("tsv")
    ok,png=cv2.imencode(".png",mask)
    assert ok
    result=sp.run(args,input=png.tobytes(),stdout=sp.PIPE,stderr=sp.PIPE,
                  timeout=15,check=True).stdout.decode()
    if not tsv: return result.strip()
    return [r for r in csv.DictReader(io.StringIO(result),delimiter="\t") if r.get("text","").strip()]

def first_theme_price(path,price,client):
    """Find the *Космос* row and verify the exact requested column.

    Numeric OCR must agree inside that cell. Repeated prices in lower
    theme rows cannot be selected, even after an unintended consumption
    of the target cell. The host is parked at 1100×720 by this driver.
    """
    assert price in {"100","200","300","400","500"}
    h,w=cv2.imread(str(path)).shape[:2]
    if client=="original":
        label_bounds=(0,round(h*.055),round(w*.284),round(h*.35))
        left,right=.29,.995
    else:
        label_bounds=(0,round(h*.20),round(w*.207),round(h*.64))
        left,right=.211,.69
    dark=client=="rust"
    rows=region_ocr(path,label_bounds,languages="rus",psm=11,dark_background=dark,tsv=True)
    label=next((r for r in rows if norm(r["text"])==norm("Космос")),None)
    if label is None:
        return None,{"row_text":" ".join(r["text"] for r in rows),"price_text":None}
    cy=label_bounds[1]+(int(label["top"])+int(label["height"])/2)/2
    cell=(right-left)*w/5
    cx=left*w+(int(price)//100-.5)*cell
    hw=round(cell*.42); hh=round(h*.047)
    bounds=(round(cx)-hw,round(cy)-hh,2*hw,2*hh)
    text=region_ocr(path,bounds,languages="eng",psm=7,dark_background=dark,
                    whitelist="0123456789",scale=3)
    if text!=price:
        text=region_ocr(path,bounds,languages="eng",psm=8,dark_background=dark,
                        whitelist="0123456789",scale=3)
    detail={"row_text":" ".join(r["text"] for r in rows),"price_text":text,"cell_bounds":bounds}
    return ((round(cx),round(cy)) if text==price else None),detail

def original_next_hint(path):
    h,w=cv2.imread(str(path)).shape[:2]
    # The original NEXT text block has distinct "Space or →" and
    # "random question" states. Only the former permits an intro/reveal
    # transition. A missing/ambiguous OCR result never triggers NEXT.
    return region_ocr(path,(round(w*.43),round(h*.925),round(w*.24),round(h*.056)),
                      languages="eng",psm=7,dark_background=True,scale=3)

def click_price(price):
    path=out/("choose-price-"+price+".png")
    for _ in range(10):
        capture(host,path)
        point,detail=first_theme_price(path,price,mode)
        (out/("choose-price-"+price+".json")).write_text(json.dumps(detail,ensure_ascii=False))
        if point:
            x,y=point
            cmd("xdotool","windowfocus",host)
            if benchmark and price=="100": benchmark.mark("photo_action_start")
            cmd("xdotool","mousemove","--window",host,str(x),str(y),"click","1")
            if benchmark and price=="100": benchmark.mark("photo_action_end")
            cmd("xdotool","mousemove","--window",host,"3","3")
            return
        time.sleep(.25)
    raise AssertionError(f"unavailable or unrecognized Космос first-row {price}: {detail}")

def benchmark_photo_latency():
    """Capture rapid probes without repeating OCR between missed frames.

    A rough match only decides whether to perform the full independent
    matcher on the SAME captured pixels. Only a fully verified capture
    establishes visibility; coarse negatives do not establish a lower bound.
    The existing complete visual assertion runs afterwards unchanged.
    """
    probe_path=out/"photo-latency-probe.png"
    deadline=time.monotonic()+30
    while time.monotonic()<deadline:
        started=benchmark.now()
        capture(board,probe_path)
        ended=benchmark.now()
        rough=match(probe_path,"moon.jpg",fast=True)
        fully_checked=rough>=.65
        score=match(probe_path,"moon.jpg") if fully_checked else rough
        benchmark.probe(started,ended,score,fully_checked)
        if fully_checked and score>=.8:
            return
        time.sleep(.05)
    raise AssertionError("no fully verified benchmark photo frame")

def rust_click(label):
    path=out/"current-control.png"
    for _ in range(12):
        capture(host,path); _,rows=words(path)
        matches=[r for r in rows if norm(r["text"])==norm(label)]
        if matches:
            r=min(matches,key=lambda r:(int(r["top"]),int(r["left"])))
            x=int(r["left"])+int(r["width"])//2; y=int(r["top"])+int(r["height"])//2
            cmd("xdotool","windowfocus",host)
            cmd("xdotool","mousemove","--window",host,str(x),str(y),"click","1")
            if label != "EXIT":
                cmd("xdotool","mousemove","--window",host,"3","3")
            return
        time.sleep(.4)
    raise AssertionError(f"no visible Rust control {label}")
def original_click(label):
    for _ in range(30):
        p=sp.run([str(ui),str(process.pid),label],text=True,stdout=sp.PIPE,stderr=sp.PIPE,timeout=15)
        if p.returncode==0 and p.stdout.strip()=="ok": return
        time.sleep(.4)
    raise AssertionError(f"original control {label}: {p.stdout} {p.stderr}")
def controls():
    return cmd(str(ui),str(process.pid),"list")
def original_table(price):
    deadline=time.monotonic()+60
    boardpath=out/"original-table-probe.png"
    hostpath=out/"original-table-host-probe.png"
    last={}
    while time.monotonic()<deadline:
        capture(board,boardpath); capture(host,hostpath)
        seen,_=words(boardpath)
        hint=original_next_hint(hostpath)
        point,detail=first_theme_price(hostpath,price,"original")
        host_ready="randomquestion" in norm(hint)
        # Require the actual table, not a transient list of round themes.
        themes_visible=all(norm(t) in norm(seen) for t in ("Космос","Города","Литература"))
        # The preceding round-theme introduction can also show all theme
        # names. Only treat it as a grid if actual price labels are visible.
        table_like=themes_visible and sum(str(p) in seen for p in (100,200,300,400,500))>=2
        table_ready=themes_visible and "400" in seen and "500" in seen
        last={"board_text":seen,"next_hint":hint,"first_theme":detail}
        (out/"original-table-probe.json").write_text(json.dumps(last,ensure_ascii=False))
        if host_ready and table_ready and point: return
        if host_ready or table_like:
            # NEVER press NEXT once the host is selecting a random question,
            # even if OCR is missing a price on the board. It would consume
            # a cell and make the next same-price AT-SPI match another row.
            time.sleep(.4)
            continue
        if "spaceor" in norm(hint):
            original_click("NEXT"); time.sleep(1.5)
        else:
            time.sleep(.4)
    raise AssertionError(f"no verified first-theme original cell {price}: {last}; {controls()}")
def original_reveal_started(stage,image,text):
    snapshot=json.loads((out/(stage+".json")).read_text())
    if norm("Right answer") in norm(snapshot["text"]):
        return True
    path=out/(stage+"-host.png")
    h,w=cv2.imread(str(path)).shape[:2]
    # The original host always shows the canonical grading answer in a
    # lower Answer block. Its upper Question block instead reflects the
    # currently presented content, including the actual answer filename.
    # Restrict the crop to that block for this fixture's short preview.
    preview=region_ocr(path,(0,round(h*.105),round(w*.95),round(h*.08)),
                       languages="eng+rus",psm=6,dark_background=False,scale=2)
    if image:
        return norm(image) in norm(preview)
    return bool(text and norm(text) in norm(preview))

def original_reveal(name, image=None, text=None):
    def promote(stage):
        if stage!=name:
            for suffix in ("-board.png","-host.png",".json"):
                (out/(name+suffix)).write_bytes((out/(stage+suffix)).read_bytes())

    def hold_if_revealing(stage):
        if not original_reveal_started(stage,image,text):
            return False
        # The correct-answer title or the host's current answer asset means
        # NEXT would discard this content. In a real prior run Earthrise was
        # still loading (visible spinner) despite the correct answer caption.
        # Wait for the unchanged exact visual assertion, never skip loading.
        loading=f"{stage}-loading"
        observe(loading,image,text,attempts=25,deadline_seconds=30)
        promote(loading)
        return True

    if observe(name,image,text,require=False,attempts=2): return
    if hold_if_revealing(name): return
    for step in range(7):
        original_click("NEXT"); time.sleep(.8)
        stage=f"{name}-step-{step+1}"
        if observe(stage,image,text,require=False,attempts=3):
            promote(stage)
            return
        if hold_if_revealing(stage): return
        # Do not keep pressing NEXT once the round table is visible.
        snapshot=json.loads((out/(stage+".json")).read_text())
        if ("randomquestion" in norm(original_next_hint(out/(stage+"-host.png")))
                or all(label in norm(snapshot["text"]) for label in map(norm,("Города Европы","Литература")))):
            raise AssertionError(f"original returned to the table before confirmed reveal {name}: {snapshot}")
    raise AssertionError(f"original did not reveal {name}")
def rust_next():
    cmd("xdotool","windowfocus",host); cmd("xdotool","key","n"); time.sleep(.5)

with tempfile.TemporaryDirectory(prefix="photo-quiz-") as tmp,(out/"app.log").open("w") as log:
    env=dict(os.environ,WINIT_UNIX_BACKEND="x11")
    if mode=="original":
        data=Path(tmp)/"data"; settings=data/"Khil-soft/SImulator/Settings"; settings.mkdir(parents=True)
        config={"ScreenNumber":1,"PlayerCount":2,"SelectionTime":0}
        if benchmark:
            # Keep the manually selected photo on screen for the idle
            # sample; baseline C# defaults are 5/15 seconds, Rust is 30.
            config.update(SelectionTime=0,ThinkingTime=30,ThinkingTime2=30)
        (settings/"user.config").write_text(json.dumps(config))
        env.update(XDG_DATA_HOME=str(data),XDG_CACHE_HOME=str(Path(tmp)/"cache"),TMPDIR=tmp,SIMULATOR_BOARD_PORT="8094")
    args=[str(binary)]
    if mode=="rust" and "--selection-seconds" in (repo/"rust/crates/si-host/src/buzzer_ui.rs").read_text():
        # This QA branch is also runnable on the earlier #25 baseline, before
        # the configurable selection timer existed. On the combined head
        # disable it explicitly so manual visual/benchmark actions are stable.
        args+=["--selection-seconds","0"]
    args+=[str(pack)]+(["Player 1","Player 2"] if mode=="rust" else [])
    if benchmark: benchmark.mark("launch")
    process=sp.Popen(args,env=env,stdout=log,stderr=sp.STDOUT)
    success=False
    if benchmark: benchmark.start(process.pid)
    try:
        if mode=="original":
            host=wait_window(r"^SImulator 0\.")
            if benchmark: benchmark.mark("host_window_visible")
            original_click("START GAME")
            board=wait_window("^Game table$")
        else:
            host=wait_window("^SIGame Native Host$")
            if benchmark: benchmark.mark("host_window_visible")
            park(host,0,0,1100,720)
            rust_click("OPEN")
            board=wait_window("^SIGame Player Board$")
        if benchmark: benchmark.mark("board_window_visible")
        park(host,0,0,1100,720); park(board,1200,0,*board_size)
        if mode=="original": original_table("100")
        observe("00-table",text="Космос",attempts=20)
        if benchmark:
            benchmark.mark("table_verified")
            benchmark.settle("table_idle")
        click_price("100")
        if benchmark:
            benchmark_photo_latency()
        else:
            time.sleep(2)
        observe("01-photo-question",image="moon.jpg",attempts=20,expected="Базз Олдрин")
        if benchmark:
            benchmark.mark("photo_verified")
            benchmark.settle("question_idle")
            after=out/"02-photo-after-sampling.png"
            capture(board,after)
            assert match(after,"moon.jpg")>=.8, "photo disappeared during the idle measurement"
            # This benchmark measures startup, a verified table and first
            # photo resolution. The full ordinary visual test separately
            # verifies reveal, later photos, hidden answers and exit.
            success=True
            print("PASS benchmark photo checkpoint",mode,flush=True)
            sys.exit(0)
        if mode=="original":
            original_reveal("02-photo-reveal",text="Олдрин")
            original_table("200")
        else:
            rust_next(); observe("02-photo-reveal",text="Олдрин",hide="moon.jpg")
            rust_click("TABLE")
        observe("03-table-after-answer",text="Космос",hide="moon.jpg")
        # Direct regression for repeated prices: 100 is now absent only
        # from Космос, while other theme rows still contain 100.
        consumed,detail=first_theme_price(out/"03-table-after-answer-host.png","100",mode)
        assert consumed is None and norm("Космос") in norm(detail["row_text"]), detail
        (out/"consumed-first-row-100.json").write_text(json.dumps(detail,ensure_ascii=False))
        click_price("200")
        time.sleep(2)
        observe("04-text-question",text="снимок",hide="earthrise.jpg",attempts=20,expected="Восход Земли")
        if mode=="original":
            original_reveal("05-photo-answer",image="earthrise.jpg",text="Восход")
            original_table("300")
        else:
            rust_next(); observe("05-photo-answer",image="earthrise.jpg",text="Восход")
            rust_click("TABLE")
        observe("06-table-after-photo",text="Космос",hide="earthrise.jpg")
        click_price("300")
        time.sleep(2)
        observe("07-caption-photo-question",image="saturn.jpg",text="планета",attempts=20,expected="Сатурн")
        if mode=="original":
            original_reveal("08-caption-photo-reveal",text="Сатурн")
        else:
            rust_next(); observe("08-caption-photo-reveal",text="Сатурн")
            rust_click("EXIT")
            assert process.wait(timeout=10)==0
        success=True
        print("PASS real-window photo quiz",mode,flush=True)
    finally:
        if benchmark: benchmark.finish(success)
        if process.poll() is None:
            process.terminate()
            try: process.wait(timeout=8)
            except sp.TimeoutExpired: process.kill(); process.wait()
