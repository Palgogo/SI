#!/usr/bin/env python3
"""Real native 9-column table at compact and large window widths."""
import csv
import io
import os
import re
from pathlib import Path
import subprocess as sp
import sys
import time
from zipfile import ZipFile, ZIP_DEFLATED

binary, output = (Path(arg).resolve() for arg in sys.argv[1:3])
output.mkdir(parents=True, exist_ok=True)
pack = output / "wide-table.siq"
wide_prices = [1111,222,333,444,555,666,777,888,999]
normal_prices = [125,375,625]
def question(price, prompt):
    return f'<question price="{price}"><params><param name="question" type="content"><item>{prompt}</item></param></params><right><answer>Approved answer</answer></right></question>'
xml = ('<package name="Wide table test" version="5" xmlns="https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd">'
       '<rounds><round name="Round"><themes><theme name="Wide theme"><questions>'
       + ''.join(question(p, "Ninth prompt" if p==999 else f"Prompt {i+1}") for i,p in enumerate(wide_prices))
       + '</questions></theme><theme name="Normal theme"><questions>'
       + ''.join(question(p,f"Normal prompt {i+1}") for i,p in enumerate(normal_prices))
       + '</questions></theme></themes></round></rounds></package>')
with ZipFile(pack, "w", compression=ZIP_DEFLATED) as z:
    z.writestr("content.xml",xml)
    z.writestr("[Content_Types].xml",'<?xml version="1.0" encoding="utf-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>')

def cmd(*args):
    return sp.check_output(args,stderr=sp.PIPE,text=True,timeout=15)

def geometry(window):
    return {k:int(v) for k,v in (line.split("=",1) for line in cmd("xdotool","getwindowgeometry","--shell",window).splitlines() if "=" in line) if k in {"WIDTH","HEIGHT","X","Y"}}

def resize(window,w,h):
    cmd("xdotool","windowsize",window,str(w),str(h))
    cmd("xdotool","windowmove",window,"0","0")
    deadline=time.monotonic()+10
    while time.monotonic()<deadline:
        g=geometry(window)
        if (g["WIDTH"],g["HEIGHT"],g["X"],g["Y"])==(w,h,0,0): return
        time.sleep(.2)
    raise AssertionError(f"window geometry not confirmed {g}")

def norm(v):
    return ''.join(c for c in v.casefold() if c.isalnum())

def frame(window,name,required=(),prices=(),forbidden=(),forbidden_prices=()):
    path=output/f"{name}.png"
    deadline=time.monotonic()+25
    while time.monotonic()<deadline:
        g=geometry(window)
        cmd("xdotool","windowraise",window)
        cmd("import","-window","root","-crop",f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}","+repage",str(path))
        mask=sp.check_output(["convert",str(path),"-colorspace","Gray","-threshold","55%","-negate","png:-"],timeout=15)
        result=sp.run(["tesseract","stdin","stdout","-l","eng","--psm","11","tsv"],input=mask,stdout=sp.PIPE,stderr=sp.PIPE,check=True,timeout=15)
        words=[r for r in csv.DictReader(io.StringIO(result.stdout.decode()),delimiter="\t") if r.get("text","").strip()]
        seen=norm(" ".join(r["text"] for r in words))
        # OCR occasionally attaches border specks (e.g. =888 or 777°)
        # to a complete numeric token. Strip only non-alphanumeric edges;
        # never concatenate split digits or accept a substring.
        tokens={re.sub(r"^[^\w+\-]+|[^\w+\-]+$","",r["text"]) for r in words}
        if (all(norm(x) in seen for x in required)
            and all(str(p) in tokens for p in prices)
            and not any(norm(x) in seen for x in forbidden)
            and not any(str(p) in tokens for p in forbidden_prices)):
            path.with_suffix(".txt").write_text(" ".join(r["text"] for r in words)+"\n")
            print(name,seen,flush=True)
            return words
        time.sleep(.25)
    raise AssertionError((name, required, prices, forbidden, forbidden_prices, seen, sorted(tokens)))

def click(window,words,label):
    candidates=[r for r in words if norm(r["text"])==norm(label)]
    if label.upper() in {"NEXT","TABLE"}:
        g=geometry(window)
        candidates=[r for r in candidates if int(r["top"])+int(r["height"])//2 >= g["HEIGHT"]*.80 and int(r["left"])+int(r["width"])//2 >= g["WIDTH"]*.50]
    assert candidates, f"no actual OCR control {label}"
    word=max(candidates,key=lambda r:int(r["top"])) if label.upper() in {"NEXT","TABLE"} else candidates[0]
    x=int(word["left"])+int(word["width"])//2
    y=int(word["top"])+int(word["height"])//2
    cmd("xdotool","windowfocus",window,"mousemove","--window",window,str(x),str(y),"click","1")
    if label.upper() != "EXIT":
        cmd("xdotool","mousemove","--window",window,"3","3")

with (output/"host.log").open("w") as log:
    process=sp.Popen([str(binary),"--selection-seconds","0",str(pack),"Alice","Bob"],env=dict(os.environ,WINIT_UNIX_BACKEND="x11"),stdout=log,stderr=sp.STDOUT)
    try:
        for _ in range(150):
            try:
                ids=cmd("xdotool","search","--onlyvisible","--name","^SIGame Native Host$").split()
                if len(ids)==1:
                    host=ids[0]
                    break
            except sp.CalledProcessError:
                pass
            if process.poll() is not None: raise RuntimeError(f"native host terminated {process.returncode}")
            time.sleep(.2)
        else:
            raise AssertionError("no native host window")
        all_prices=wide_prices+normal_prices
        resize(host,1920,1080)
        frame(host,"01-wide-1920",("choose question","wide theme","normal theme"),all_prices,("continue on the next row",))
        resize(host,1100,720)
        frame(host,"02-wide-1100",("choose question","wide theme","normal theme","continue on the next row"),all_prices)
        resize(host,820,640)
        rows=frame(host,"03-wide-820",("choose question","wide theme","normal theme","continue on the next row"),all_prices)
        click(host,rows,"999")
        rows=frame(host,"04-selected-ninth",("ninth prompt","expected answer","approved answer"),(999,),("prompt 8",))
        click(host,rows,"NEXT")
        rows=frame(host,"05-revealed-ninth",("answer revealed","approved answer","table"),(999,))
        click(host,rows,"TABLE")
        rows=frame(host,"06-return-played",("choose question","played","wide theme","normal theme"),wide_prices[:-1]+normal_prices,forbidden_prices=(999,))
        click(host,rows,"EXIT")
        assert process.wait(timeout=10)==0
        print("PASS 12 whole numeric cells at 1920x1080, 1100x720, 820x640; actual ninth-cell selection/reveal and played state",flush=True)
    finally:
        if process.poll() is None:
            process.terminate()
            try: process.wait(timeout=8)
            except sp.TimeoutExpired: process.kill(); process.wait()
