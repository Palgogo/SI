#!/usr/bin/env python3
"""Independent real-X11 full game: special + sequential AV + private final."""
import csv
import io
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time
import cv2

binary,fixtures,output=map(lambda arg:Path(arg).resolve(),sys.argv[1:4])
repo=Path(__file__).resolve().parents[2]
output.mkdir(parents=True,exist_ok=True)
helper=Path(os.environ["SI_MEDIA_PLAYER"]).resolve()
assert helper.is_file()
env=dict(os.environ,WINIT_UNIX_BACKEND="x11",SI_MEDIA_TEST_XIMAGE="1")
env.pop("SI_MEDIA_TEST_SINKS",None)
cv2.setNumThreads(1)
host=board=""
process=None

def cmd(*args,**kwargs):
    return sp.check_output(args,stderr=sp.PIPE,timeout=15,**kwargs)

def norm(s):
    return re.sub(r"[^a-z0-9]+","",s.casefold())

def windows(pattern):
    try:return cmd("xdotool","search","--onlyvisible","--name",pattern,text=True).split()
    except sp.CalledProcessError:return []

def geometry(window):
    return {k:int(v) for k,v in (line.split("=",1) for line in cmd("xdotool","getwindowgeometry","--shell",window,text=True).splitlines() if "=" in line) if k in {"WIDTH","HEIGHT","X","Y"}}

def park(window,x,y,w=None,h=None):
    if w is not None:cmd("xdotool","windowsize",window,str(w),str(h))
    deadline=time.monotonic()+8
    while time.monotonic()<deadline:
        cmd("xdotool","windowmove",window,str(x),str(y))
        g=geometry(window)
        if abs(g["X"]-x)<=2 and abs(g["Y"]-y)<=2 and (w is None or (g["WIDTH"],g["HEIGHT"])==(w,h)):return
        time.sleep(.15)
    raise AssertionError(f"window geometry not confirmed: {g}")

def capture(window,path):
    cmd("xdotool","windowraise",window)
    g=geometry(window)
    cmd("import","-window","root","-crop",f"{g['WIDTH']}x{g['HEIGHT']}+{g['X']}+{g['Y']}","+repage",str(path))

def wait_window(name):
    until=time.monotonic()+25
    while time.monotonic()<until:
        ids=windows(name)
        if len(ids)==1:return ids[0]
        assert process.poll() is None,"native host terminated"
        time.sleep(.15)
    raise AssertionError(f"missing window {name}")

def ocr(path,crop=None,psm="11",numeric=False):
    args=["convert",str(path)]
    if crop:args+=["-crop",crop,"+repage"]
    args+=["-colorspace","Gray","-threshold","55%","-negate"]
    if numeric:args+=["-trim","+repage","-bordercolor","white","-border","10","-resize","300%"]
    mask=cmd(*args,"png:-")
    t=["tesseract","stdin","stdout","-l","eng","--psm",psm]
    if numeric:t+=["-c","tessedit_char_whitelist=-0123456789"]
    if numeric:return sp.run(t,input=mask,stdout=sp.PIPE,stderr=sp.PIPE,timeout=15,check=True).stdout.decode().strip()
    raw=sp.run(t+["tsv"],input=mask,stdout=sp.PIPE,stderr=sp.PIPE,timeout=15,check=True).stdout.decode()
    rows=[r for r in csv.DictReader(io.StringIO(raw),delimiter="\t") if r.get("text","").strip()]
    return norm(" ".join(r["text"] for r in rows)),rows

def score_cards(path,scores):
    h,w=cv2.imread(str(path)).shape[:2]
    actual=[]
    for index,name,expected in [(i,n,score) for i,(n,score) in enumerate(zip(("Alice","Bob"),scores))]:
        width=w//2-20
        x=index*w//2+10
        card_name,_=ocr(path,f"{width}x{int(h*.06)}+{x}+0","7")
        crop=f"{width}x{int(h*.057)}+{x}+{int(h*.064)}"
        score=ocr(path,crop,"7",True)
        if not re.fullmatch(r"-?\d+",score):score=ocr(path,crop,"6",True)
        actual.append((card_name,score))
    return actual==[(norm(n),str(s)) for n,s in zip(("Alice","Bob"),scores)],actual

templates={}
def template(asset):
    if asset not in templates:
        p=fixtures/"assets"/asset
        if p.suffix==".mp4":
            video=cv2.VideoCapture(str(p)); ok,t=video.read();video.release()
            assert ok
        else:t=cv2.imread(str(p))
        assert t is not None
        templates[asset]=t
    return templates[asset]

def similarity(path,asset):
    frame=cv2.imread(str(path)); assert frame is not None
    t=template(asset)
    frame=cv2.resize(frame,None,fx=.5,fy=.5,interpolation=cv2.INTER_AREA)
    h,w=frame.shape[:2];th,tw=t.shape[:2]
    scale=min(w/tw,h/th);best=0.
    while scale*max(tw,th)>=min(60,max(w,h)) and scale>0:
        size=round(tw*scale),round(th*scale)
        if min(size)>=24 and size[0]<=w and size[1]<=h:
            probe=cv2.resize(t,size,interpolation=cv2.INTER_AREA)
            _,score,_,(x,y)=cv2.minMaxLoc(cv2.matchTemplate(frame,probe,cv2.TM_CCOEFF_NORMED))
            segment=frame[y:y+size[1],x:x+size[0]]
            if cv2.absdiff(segment,probe).mean()<24:
                best=max(best,float(score))
                if best>.96:break
        scale*=.94
    return best

def frame(window,name,required=(),forbidden=(),image=None,hidden=None,scores=None):
    path=output/(name+".png")
    deadline=time.monotonic()+30
    last={}
    while time.monotonic()<deadline:
        assert process.poll() is None,"native host exited"
        capture(window,path)
        seen,rows=ocr(path)
        if window==board:
            h,w=cv2.imread(str(path)).shape[:2]
            central,_=ocr(path,f"{int(w*.96)}x{int(h*.84)}+{int(w*.02)}+{int(h*.15)}","6")
            seen+=" "+central
        visible=similarity(path,image) if image else None
        invisible=similarity(path,hidden) if hidden else None
        valid_scores,actual=score_cards(path,scores) if scores is not None else (True,[])
        last={"ocr":seen,"visible_image":image,"match":visible,"hidden_image":hidden,
              "hidden_match":invisible,"scores":actual}
        if (all(norm(x) in seen for x in required) and not any(norm(x) in seen for x in forbidden)
                and (visible is None or visible>=.8) and (invisible is None or invisible<.74) and valid_scores):
            (output/(name+".json")).write_text(json.dumps(last,indent=2))
            print(name,last,flush=True)
            return rows
        time.sleep(.15)
    (output/(name+".json")).write_text(json.dumps(last,indent=2))
    raise AssertionError((name,required,forbidden,scores,last))

def host_frame(name,*args,**kwargs):return frame(host,name+"-host",*args,**kwargs)
def board_frame(name,*args,**kwargs):return frame(board,name+"-board",*args,**kwargs)

def click(rows,label):
    # Tesseract may split a real button label into separate words ("ALL",
    # "IN", "P1") or fuse it ("ALLINP1"). Accept the exact normalized
    # contiguous label on the same OCR line, never a partial label or
    # a different player's control.
    target=norm(label)
    for i,r in enumerate(rows):
        matched=[]
        actual=""
        for token in rows[i:]:
            if token["line_num"]!=r["line_num"] or token["block_num"]!=r["block_num"]:
                break
            matched.append(token)
            actual+=norm(token["text"])
            if not target.startswith(actual):
                break
            if actual==target:
                x=(int(matched[0]["left"])+int(matched[-1]["left"])+int(matched[-1]["width"]))//2
                y=int(r["top"])+int(r["height"])//2
                cmd("xdotool","windowfocus",host)
                cmd("xdotool","mousemove","--window",host,str(x),str(y),"click","1")
                if label!="EXIT":cmd("xdotool","mousemove","--window",host,"3","3")
                return
    raise AssertionError(f"control {label!r} absent: {[r['text'] for r in rows]}")

def next_key():
    cmd("xdotool","windowfocus",host)
    cmd("xdotool","key","n")

def next_button(rows):
    choices=[r for r in rows if norm(r["text"])=="next"]
    assert choices
    click([max(choices,key=lambda r:int(r["top"]))],"NEXT")

def helper_ids():
    # The worker may spawn from a non-main thread. Read all thread child
    # lists; PID plus procfs starttime distinguishes a restarted process.
    children=set()
    for t in (Path("/proc")/str(process.pid)/"task").glob("*/children"):
        try:children.update(t.read_text().split())
        except OSError:pass
    found=[]
    for child in children:
        p=Path("/proc")/child
        try:
            executable=(p/"cmdline").read_bytes().split(b"\0")[0].decode()
            fields=(p/"stat").read_text().rsplit(")",1)[1].split()
            if Path(executable).resolve()==helper:
                found.append((int(child),int(fields[19])))
        except (OSError,ValueError,IndexError):pass
    return sorted(found)

def video_identity(name):
    deadline=time.monotonic()+12
    while time.monotonic()<deadline:
        ids=helper_ids()
        for window in windows(".*"):
            if window in (host,board):continue
            try:
                g=geometry(window)
                if not (80<=g["WIDTH"]<1920 and 80<=g["HEIGHT"]<1100):continue
                park(window,2600,0)
                path=output/(name+".png");capture(window,path)
                score=similarity(path,"test-bars.mp4")
                if len(ids)==1 and score>=.8:
                    data={"window":window,"helper_identity":ids[0],"decoded_frame_match":score}
                    (output/(name+".json")).write_text(json.dumps(data,indent=2))
                    print(name,data,flush=True)
                    return window,ids[0]
            except sp.CalledProcessError:continue
        time.sleep(.15)
    raise AssertionError(f"no actual decoded helper window, processes {helper_ids()}")

def no_helper(name,old_window=None):
    deadline=time.monotonic()+8
    while time.monotonic()<deadline:
        if not helper_ids() and (old_window is None or old_window not in windows(".*")):
            (output/(name+".json")).write_text(json.dumps({"helper_ids":[],"retired_window":old_window}))
            return
        time.sleep(.15)
    raise AssertionError(f"helper still active: {helper_ids()}, windows {windows('.*')}")

args=[str(binary)]
if "--selection-seconds" in (repo/"rust/crates/si-host/src/buzzer_ui.rs").read_text():
    args+=["--selection-seconds","0"]
args += [str(fixtures/"integrated-night.siq"),"Alice","Bob"]
with (output/"host.log").open("w") as log:
    process=sp.Popen(args,env=env,stdout=log,stderr=sp.STDOUT)
    try:
        host=wait_window("^SIGame Native Host$")
        park(host,0,0,1100,800)
        click(host_frame("00-table",("choose question","pattern","100","200","open")),"OPEN")
        board=wait_window("^SIGame Player Board$")
        park(board,1200,0,1280,720)
        click(host_frame("01-table",("choose question","100")),"100")
        host_frame("02-special-setup",("special question","all players answer"),("color bars","expected answer"))
        board_frame("02-special-setup",("for all","all players answer"),("color bars","watch the pattern"),scores=(0,0))
        next_key()
        host_frame("03-first-batch",("question","content 1 of 2","watch the pattern","expected answer","color bars"),
                   ("correct p1","incorrect p2","answer revealed"))
        board_frame("03-first-batch",("watch the pattern",),("color bars","identify the test pattern","expected answer"),
                    hidden="answer-bars.png",scores=(0,0))
        no_helper("03-no-future-video")
        next_key()
        before=video_identity("04-actual-decoded-video")
        rows=host_frame("04-last-batch",("question","content 2 of 2","video question","identify the test pattern",
                        "expected answer","color bars","correct p1","correct p2"),("watch the pattern","answer revealed"))
        board_frame("04-last-batch",("identify the test pattern",),("color bars","expected answer","watch the pattern"),
                    scores=(0,0))
        click(rows,"Correct P1")
        rows=host_frame("05-partial-verdict",("question","content 2 of 2","alice100","correct p2","expected answer","color bars"),
                        ("correct p1","answer revealed"))
        board_frame("05-partial-verdict",("identify the test pattern",),("color bars","right answer"),scores=(100,0))
        after=video_identity("05-video-after-partial-verdict")
        assert after==before,(before,after)
        (output/"05-same-helper-identity.json").write_text(json.dumps({"before":before,"after":after,"same":True}))
        click(rows,"Correct P2")
        no_helper("06-retired-question-video",before[0])
        host_frame("06-first-answer",("answer revealed","content 1 of 2","color bars","alice100","bob100"),
                   ("table","identify the test pattern"),hidden="answer-bars.png")
        board_frame("06-first-answer",("right answer","color bars"),("identify the test pattern","pattern illustration"),
                    hidden="answer-bars.png",scores=(100,100))
        next_key()
        rows=host_frame("07-last-answer",("answer revealed","content 2 of 2","pattern illustration","table"),image="answer-bars.png")
        board_frame("07-last-answer",("right answer","pattern illustration"),("identify the test pattern",),image="answer-bars.png",scores=(100,100))
        click(rows,"TABLE")
        click(host_frame("08-table",("choose question","200")),"200")
        rows=host_frame("09-warmup",("question","minutes","expected answer","sixty","correct p2"))
        board_frame("09-warmup",("minutes",),("sixty","expected answer"),scores=(100,100))
        click(rows,"Correct P2")
        rows=host_frame("10-warmup-reveal",("answer revealed","sixty","bob300","table"))
        board_frame("10-warmup-reveal",("right answer","sixty"),scores=(100,300))
        click(rows,"TABLE")
        rows=host_frame("11-final-themes",("final theme elimination","remove history","astronomy"),("buzz aldrin",))
        board_frame("11-final-themes",("final themes","history","astronomy"),("buzz aldrin",),hidden="moon.jpg",scores=(100,300))
        click(rows,"REMOVE History")
        rows=host_frame("12-final-wagers",("final wagers","astronomy","alice","maximum100","bob","maximum300"),("buzz aldrin",))
        board_frame("12-final-wagers",("astronomy","place your wagers"),("buzz aldrin","maximum","125"),hidden="moon.jpg",scores=(100,300))
        click(rows,"ALL IN P1")
        rows=host_frame("13-alice-wager",("final wagers","maximum100","maximum300"),("buzz aldrin",))
        labels=[r for r in rows if norm(r["text"])=="maximum"]
        assert len(labels)>=2,rows
        y=int(labels[1]["top"])+int(labels[1]["height"])+25
        cmd("xdotool","windowfocus",host)
        cmd("xdotool","mousemove","--window",host,"100",str(y),"click","1")
        cmd("xdotool","key","ctrl+a")
        cmd("xdotool","type","--delay","180","125")
        rows=host_frame("14-both-wagers",("final wagers","125","maximum300"),("buzz aldrin",))
        board_frame("14-hidden-wagers",("place your wagers",),("125","buzz aldrin","maximum"),hidden="moon.jpg",scores=(100,300))
        next_button(rows)
        host_frame("15-first-final-batch",("final question","content 1 of 2","name the pictured astronaut","expected answer","buzz aldrin"),
                   ("correct p1","incorrect p2","wager125"))
        board_frame("15-first-final-batch",("name the pictured astronaut",),("buzz aldrin","expected answer","125"),hidden="moon.jpg",scores=(100,300))
        # NEXT here must reveal the next question batch, not settle wagers.
        next_key()
        host_frame("16-last-final-batch",("final question","content 2 of 2","expected answer","buzz aldrin","wager100","wager125","correct p1","incorrect p2"),image="moon.jpg")
        board_frame("16-last-final-batch",("astronomy",),("buzz aldrin","125","expected answer","name the pictured astronaut"),image="moon.jpg",scores=(100,300))
        # Missing verdicts must block final settlement on the last prompt.
        next_key()
        rows=host_frame("17-missing-verdict",("final question","record a verdict","content 2 of 2","correct p1"))
        board_frame("17-missing-verdict",("astronomy",),("buzz aldrin","125"),image="moon.jpg",scores=(100,300))
        click(rows,"Correct P1")
        rows=host_frame("18-one-final-verdict",("final question","correct p1 set","incorrect p2","wager125"))
        board_frame("18-one-final-verdict",("astronomy",),("buzz aldrin","125"),image="moon.jpg",scores=(100,300))
        click(rows,"Incorrect P2")
        rows=host_frame("19-all-final-verdicts",("final question","correct p1 set","incorrect p2 set","alice100","bob300"))
        board_frame("19-all-final-verdicts",("astronomy",),("buzz aldrin","125"),image="moon.jpg",scores=(100,300))
        next_button(rows)
        host_frame("20-final-answer-first",("answer revealed","content 1 of 2","buzz aldrin","alice200","bob175"),hidden="moon.jpg")
        board_frame("20-final-answer-first",("right answer","buzz aldrin"),("125","name the pictured astronaut"),hidden="moon.jpg",scores=(200,175))
        next_key()
        host_frame("21-final-answer-last",("answer revealed","content 2 of 2","apollo eleven lunar portrait"),image="moon.jpg")
        board_frame("21-final-answer-last",("right answer","apollo eleven lunar portrait"),("125","name the pictured astronaut"),image="moon.jpg",scores=(200,175))
        next_key()
        rows=host_frame("22-finished",("game finished","alice200","bob175","exit"),("buzz aldrin","lunar portrait"))
        board_frame("22-finished",("final scores",),("buzz aldrin","lunar portrait","125"),hidden="moon.jpg",scores=(200,175))
        no_helper("22-no-helper")
        click(rows,"EXIT")
        assert process.wait(timeout=10)==0,"native host exits cleanly"
        prior_pid,prior_start=before[1]
        try:
            now_start=int((Path("/proc")/str(prior_pid)/"stat").read_text().rsplit(")",1)[1].split()[19])
        except OSError:
            now_start=None
        assert now_start!=prior_start,"retired helper identity must not survive"
        print("PASS actual combined special, sequential decoded media, atomic private final and clean exit",flush=True)
    finally:
        if process.poll() is None:
            process.terminate()
            try:process.wait(timeout=8)
            except sp.TimeoutExpired:process.kill();process.wait()
