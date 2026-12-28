#!/usr/bin/env python3
"""Exercise real native special-question setup, scoring and public secrecy."""
import csv
import io
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time
from zipfile import ZipFile, ZIP_DEFLATED

from xvfb_startup import mark_host_window, record_pre_window_exit

binary, output = (Path(arg).resolve() for arg in sys.argv[1:3])
source = Path(__file__).resolve().parents[1] / "fixtures/special-rules"
output.mkdir(parents=True, exist_ok=True)
pack = output / "special-rules.siq"
with ZipFile(pack, "w", compression=ZIP_DEFLATED) as z:
    for name in ("content.xml", "[Content_Types].xml"):
        z.write(source/name,name)

def cmd(*args):
    return sp.check_output(args,stderr=sp.PIPE,text=True,timeout=15)

def geom(window):
    return {k:int(v) for k,v in (line.split("=",1) for line in cmd("xdotool", "getwindowgeometry", "--shell", window).splitlines() if "=" in line) if k in {"WIDTH","HEIGHT","X","Y"}}

def park(window,x,y,w,h):
    cmd("xdotool","windowsize",window,str(w),str(h))
    deadline=time.monotonic()+10
    while time.monotonic()<deadline:
        cmd("xdotool","windowmove",window,str(x),str(y))
        g=geom(window)
        if abs(g["X"]-x)<=2 and abs(g["Y"]-y)<=2 and (g["WIDTH"],g["HEIGHT"])==(w,h):
            return
        time.sleep(.25)
    raise AssertionError(f"window geometry not confirmed {g}")

def capture(window,path):
    cmd("xdotool","windowraise",window)
    g=geom(window)
    cmd("import","-window","root","-crop",f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}","+repage",str(path))

def find(title, *, initial_host=False):
    for _ in range(150):
        try:
            ids=cmd("xdotool","search","--onlyvisible","--name",title).split()
            if initial_host and ids:
                mark_host_window(output, ids)
            if len(ids)==1: return ids[0]
        except sp.CalledProcessError:
            pass
        if process.poll() is not None:
            if initial_host:
                record_pre_window_exit(output, process.returncode)
            raise RuntimeError(f"native host terminated {process.returncode}")
        time.sleep(.2)
    raise AssertionError(f"no window {title}")

def norm(value):
    return re.sub(r"[^a-z0-9+\-]+","",value.casefold().replace("−","-"))

def ocr(path):
    mask=sp.check_output(["convert",str(path),"-colorspace","Gray","-threshold","55%","-negate","png:-"],timeout=15)
    p=sp.run(["tesseract","stdin","stdout","-l","eng","--psm","11","tsv"],input=mask,stdout=sp.PIPE,stderr=sp.PIPE,timeout=15,check=True)
    words=[r for r in csv.DictReader(io.StringIO(p.stdout.decode()),delimiter="\t") if r.get("text","").strip()]
    return norm(" ".join(r["text"] for r in words)),words

def frame(window,name,required,forbidden=()):
    path=output/f"{name}.png"
    deadline=time.monotonic()+25
    while time.monotonic()<deadline:
        capture(window,path)
        seen,rows=ocr(path)
        if all(norm(v) in seen for v in required) and not any(norm(v) in seen for v in forbidden):
            path.with_suffix(".txt").write_text(seen+"\n")
            print(name,seen,flush=True)
            return rows
        time.sleep(.25)
    raise AssertionError((name,required,forbidden,seen))

def click(words,label):
    # Multi-word host controls are laid out on the same row. Find the first
    # word then verify the adjacent words of the same line before clicking.
    wanted=label.split()
    matches=[]
    for i,word in enumerate(words):
        if norm(word["text"])!=norm(wanted[0]): continue
        if not all(i+j<len(words) and norm(words[i+j]["text"])==norm(v) and words[i+j]["line_num"]==word["line_num"] and words[i+j]["block_num"]==word["block_num"] for j,v in enumerate(wanted)):
            continue
        x=int(word["left"])+int(word["width"])//2
        y=int(word["top"])+int(word["height"])//2
        # NEXT occurs in the instructional text too. The actual controls are
        # located in the bottom-right footer; never click the instruction.
        if label.upper() in {"NEXT","TABLE"}:
            g=geom(host)
            if y < g["HEIGHT"] * .80 or x < g["WIDTH"] * .50:
                continue
        matches.append((x,y))
    if not matches:
        raise AssertionError(f"no visible host control {label}: {words}")
    x,y=max(matches,key=lambda point:point[1]) if label.upper() in {"NEXT","TABLE"} else matches[0]
    cmd("xdotool","windowfocus",host)
    cmd("xdotool","mousemove","--window",host,str(x),str(y),"click","1")
    if label!="EXIT":cmd("xdotool","mousemove","--window",host,"3","3")

with (output/"host.log").open("w") as log:
    process=sp.Popen([str(binary),"--selection-seconds","0",str(pack),"Alice","Bob"],env=dict(os.environ,WINIT_UNIX_BACKEND="x11"),stdout=log,stderr=sp.STDOUT)
    try:
        host=find("^SIGame Native Host$", initial_host=True)
        park(host,0,0,1100,720)
        click(frame(host,"00-table-host",("choose question","200","300","open")),"OPEN")
        board=find("^SIGame Player Board$")
        park(board,1200,0,1280,720)
        click(frame(host,"01-chooser-host",("choose question","chooser alice","set p2")),"Set P2")
        click(frame(host,"02-bob-chooser-host",("chooser bob","200")),"200")
        frame(board,"03-norisk-setup-board",("no risk","bob answers","400 points","no penalty"),("capital of italy","rome"))
        click(frame(host,"03-norisk-setup-host",("special question","no risk","bob answers","400"),("rome",)),"NEXT")
        frame(board,"04-norisk-question-board",("400","capital of italy"),("rome",))
        rows=frame(host,"04-norisk-question-host",("expected answer","rome","correct p2","incorrect p2"),("correct p1","open buttons"))
        click(rows,"Incorrect P2")
        frame(board,"05-norisk-reveal-board",("right answer","rome"),("capital of italy",))
        click(frame(host,"05-norisk-reveal-host",("answer revealed","bob0","table")),"TABLE")
        click(frame(host,"06-all-table-host",("choose question","300")),"300")
        frame(board,"07-all-setup-board",("for all","all players answer","300 points"),("everest","highest mountain"))
        click(frame(host,"07-all-setup-host",("special question","all players answer"),("everest",)),"NEXT")
        frame(board,"08-all-question-board",("highest mountain",),("everest",))
        click(frame(host,"08-all-question-host",("expected answer","everest","correct p1","incorrect p2")),"Correct P1")
        frame(board,"09-all-first-verdict-board",("highest mountain",),("everest",))
        click(frame(host,"09-all-first-verdict-host",("question","alice300","incorrect p2"),("correct p1","answer revealed")),"Incorrect P2")
        frame(board,"10-all-reveal-board",("right answer","everest"),("highest mountain",))
        click(frame(host,"10-all-reveal-host",("answer revealed","alice300","bob-300","table")),"TABLE")
        click(frame(host,"11-warmup-table-host",("choose question","700")),"700")
        click(frame(host,"11-warmup-question-host",("expected answer","four","correct p2")),"Correct P2")
        click(frame(host,"11-warmup-reveal-host",("answer revealed","bob400","table")),"TABLE")
        click(frame(host,"12-auction-table-host",("chooser bob","250")),"250")
        frame(board,"12-auction-setup-board",("auction stake","bob bids","current stake 250"),("seine","river flows"))
        click(frame(host,"13-auction-initial-host",("bob","250 to 400","wager250","confirm stake"),("pass stake",)),"CONFIRM STAKE")
        click(frame(host,"14-auction-raise-host",("alice","300 to 300","wager300","confirm stake","pass stake")),"CONFIRM STAKE")
        click(frame(host,"15-auction-allin-host",("bob","400 to 400","wager400","confirm stake")),"CONFIRM STAKE")
        click(frame(host,"16-auction-winner-host",("bob answers","stake400","press next")),"NEXT")
        frame(board,"17-auction-question-board",("river flows through paris","400"),("seine",))
        click(frame(host,"17-auction-question-host",("expected answer","seine","correct p2"),("correct p1",)),"Correct P2")
        frame(board,"18-auction-reveal-board",("right answer","seine"),("river flows",))
        click(frame(host,"18-auction-reveal-host",("answer revealed","bob800","table")),"TABLE")
        click(frame(host,"19-hidden-table-host",("choose question","500")),"500")
        frame(board,"19-hidden-setup-board",("hidden stakes","players enter private stakes"),("wager","saturn","planet"))
        click(frame(host,"20-hidden-alice-zero-host",("alice","0 to 300","wager0","max")),"MAX")
        click(frame(host,"20-hidden-alice-max-host",("alice","wager300","confirm stake")),"CONFIRM STAKE")
        frame(board,"20-hidden-board-no-leak",("hidden stakes","players enter private stakes"),("wager","stake300","saturn"))
        click(frame(host,"21-hidden-bob-confirm-host",("bob","wager0","confirm stake")),"CONFIRM STAKE")
        click(frame(host,"22-hidden-ready-host",("all hidden stakes are ready","alice300","bob0","press next")),"NEXT")
        frame(board,"23-hidden-question-board",("hidden stakes","planet has rings"),("wager","saturn","stake300"))
        click(frame(host,"23-hidden-question-host",("expected answer","saturn","stake300","incorrect p1")),"Incorrect P1")
        frame(board,"24-hidden-pending-board",("planet has rings",),("saturn",))
        click(frame(host,"24-hidden-pending-host",("alice0","stake0","correct p2")),"Correct P2")
        frame(board,"25-hidden-reveal-board",("right answer","saturn"),("planet has rings",))
        click(frame(host,"25-hidden-reveal-host",("answer revealed","alice0","bob800","table")),"TABLE")
        click(frame(host,"26-secret-table-host",("choose question","350")),"350")
        frame(board,"26-secret-setup-board",("secret question","alice answers","geography","125","225"),("pacific","ocean is largest"))
        click(frame(host,"27-secret-price-host",("alice","125 to 225","confirm stake")), "MAX")
        click(frame(host,"27-secret-max-host",("225","confirm stake")), "CONFIRM STAKE")
        click(frame(host,"28-secret-ready-host",("alice answers","225","press next")), "NEXT")
        frame(board,"29-secret-question-board",("geography","225","ocean is largest"),("pacific",))
        click(frame(host,"29-secret-question-host",("expected answer","pacific","correct p1")), "Correct P1")
        frame(board,"30-secret-reveal-board",("right answer","pacific"),("ocean is largest",))
        click(frame(host,"30-secret-reveal-host",("answer revealed","alice225","table")),"TABLE")
        click(frame(host,"31-public-table-host",("choose question","450")),"450")
        frame(board,"31-public-price-board",("public price","125","choose recipient"),("smallest prime",))
        click(frame(host,"31-public-price-host",("select p2","choose recipient")), "SELECT P2")
        click(frame(host,"32-public-recipient-host",("bob answers","125","press next")), "NEXT")
        frame(board,"33-public-question-board",("125","smallest prime"),("two",))
        click(frame(host,"33-public-question-host",("expected answer","two","correct p2")), "Correct P2")
        frame(board,"34-public-reveal-board",("right answer","two"),("smallest prime",))
        click(frame(host,"34-public-reveal-host",("answer revealed","bob925","exit")), "EXIT")
        assert process.wait(timeout=10)==0
        print("PASS actual special rule flows, scoring, all-in bidding and hidden stakes secrecy",flush=True)
    finally:
        if process.poll() is None:
            process.terminate()
            try:process.wait(timeout=8)
            except sp.TimeoutExpired:process.kill();process.wait()
