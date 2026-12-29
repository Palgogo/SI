"""Neutral actual CLI uploaded media transaction against the reviewed Maker API."""
import argparse, base64, hashlib, json, os, socket, subprocess, tempfile, time
from pathlib import Path
import urllib.request
from zipfile import ZipFile
from xml.etree import ElementTree as ET

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("--maker",type=Path,required=True)
parser.add_argument("--cli",type=Path,required=True)
parser.add_argument("--xsd",type=Path,required=True)
args=parser.parse_args()
cli=args.cli.resolve()
namespace={"s":"https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"}
sha=lambda b:hashlib.sha256(b).hexdigest()
png=base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL6WQAAAABJRU5ErkJggg==")
with tempfile.TemporaryDirectory() as td:
    data=Path(td)/"data"; fixtures=Path(td)/"fixtures"
    data.mkdir();fixtures.mkdir()
    def ff(name,*params):
        f=fixtures/name
        subprocess.run(["ffmpeg","-v","error","-y",*params,f],check=True,capture_output=True,timeout=30)
        return f
    p=fixtures/"clue.PNG";p.write_bytes(png)
    media=[
      ("question","image",p),
      ("answer","image",ff("answer.avif","-f","lavfi","-i","color=c=red:s=64x64:d=0.1","-frames:v","1","-c:v","libaom-av1","-still-picture","1","-threads","1")),
      ("question","audio",ff("clue.wav","-f","lavfi","-i","anullsrc=r=8000:cl=mono","-t","0.3","-c:a","pcm_s16le")),
      ("answer","audio",ff("answer.opus","-f","lavfi","-i","anullsrc=r=48000:cl=mono","-t","0.3","-c:a","libopus")),
      ("question","video",ff("clue.mp4","-f","lavfi","-i","color=c=blue:s=64x64:d=0.3:r=10","-an","-c:v","libx264","-pix_fmt","yuv420p","-threads","1")),
      ("answer","video",ff("answer.webm","-f","lavfi","-i","color=c=green:s=64x64:d=0.3:r=10","-an","-c:v","libvpx-vp9","-threads","1")),
    ]
    baseline={p:sha(p.read_bytes()) for _,_,p in media}
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0));port=sock.getsockname()[1]
    origin=f"http://127.0.0.1:{port}"
    server=subprocess.Popen(["node","server.mjs"],cwd=args.maker,env={**os.environ,"DATA_DIR":str(data),"HOST":"127.0.0.1","PORT":str(port),"WORKSPACE_PREVIEW":"1"},stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    def api(path,method="GET",body=None):
        headers={"X-Quiz-Workspace":"1"};raw=None
        if body is not None:raw=json.dumps(body).encode();headers["Content-Type"]="application/json"
        with urllib.request.urlopen(urllib.request.Request(origin+path,data=raw,headers=headers,method=method),timeout=10) as r:return json.loads(r.read())
    def run(*cmd,error=None):
        r=subprocess.run([cli,"workspace","--url",origin,*map(str,cmd),"--json"],capture_output=True,timeout=180,env={**os.environ,"XDG_CONFIG_HOME":str(data/"config")})
        if error:
            assert r.returncode==1 and not r.stdout,(r.returncode,r.stdout,r.stderr)
            e=json.loads(r.stderr)["error"];assert e["code"]==error,e;return e
        assert r.returncode==0 and not r.stderr,(r.returncode,r.stdout,r.stderr)
        v=json.loads(r.stdout);assert v["ok"];return v
    def blobs():return sorted(p.name for p in (data/"blobs").iterdir())
    try:
        for _ in range(100):
            try:api("/api/state");break
            except OSError:time.sleep(.1)
        else:raise RuntimeError("Maker not ready")
        api("/api/workspace/migrate","POST",{"legacyRevision":0})
        q={"id":"q","type":"simple","price":100,"answer":"Neutral answer","alternatives":"","wrong":"","comment":"","source":"","steps":[{"id":"text","type":"text","value":"Neutral clue","duration":0,"wait":True},{"id":"timer","type":"answer","duration":0,"wait":True}]}
        p={"id":"p","name":"Neutral media","author":"","description":"","difficulty":0,"language":"ru-RU","rounds":[{"id":"r","name":"Round","type":"standard","themes":[{"id":"t","name":"Theme","questions":[q]}]}]}
        d=api("/api/workspace/drafts","POST",{"name":"Neutral media","current":p,"media":[],"merge":None})
        id=d["id"];rev=1;steps={}
        for role,kind,f in media:
            before=run("inspect",id);count=blobs()
            cmd=["media","insert",id,"--revision",rev,"--question-id","q","--role",role,"--file",f,"--duration",2]
            preview=run(*cmd);assert preview["dryRun"] and not preview["uploadedBlob"] and not preview["mediaUploads"][0]["present"]
            assert run("inspect",id)==before and blobs()==count
            result=run(*cmd,"--execute")
            assert result["revision"]==rev+1 and not result["dryRun"] and result["uploadedBlob"]
            assert result["changes"]==preview["changes"]
            step=result["changes"][0]["stepId"];steps[(role,kind)]=step
            assert sha((data/"blobs"/baseline[f]).read_bytes())==baseline[f]
            rev+=1
        inserted=run("inspect",id)
        assert inserted["revision"]==7
        out=data/"media-export.siq";run("export",id,"--revision",rev,"--output",out)
        with ZipFile(out) as z:
            assert z.testzip() is None
            from lxml import etree
            xml_bytes=z.read("content.xml")
            etree.XMLSchema(etree.parse(str(args.xsd))).assertValid(etree.fromstring(xml_bytes))
            xml=ET.fromstring(xml_bytes)
            media_refs={(role,item.get("type"),sha(z.read({"image":"Images","audio":"Audio","video":"Video"}[item.get("type")]+"/"+item.text))) for role in ["question","answer"] for item in xml.findall(f".//s:param[@name='{role}']/s:item[@isRef='True']",namespace)}
            assert media_refs=={(role,kind,baseline[f]) for role,kind,f in media}
        # Replace answer media with corresponding already uploaded question
        # files: dedup requires no extra blob and preserves stable step ID.
        for role,kind,f in media[::2]:
            assert role=="question"
            before=run("inspect",id);count=blobs()
            cmd=["media","replace",id,"--revision",rev,"--question-id","q","--step-id",steps[("answer",kind)],"--role","answer","--file",f]
            preview=run(*cmd);assert preview["mediaUploads"][0]["present"] and run("inspect",id)==before and blobs()==count
            result=run(*cmd,"--execute");assert not result["uploadedBlob"] and blobs()==count
            ch=result["changes"][0];assert ch["before"]["id"]==ch["after"]["id"]==steps[("answer",kind)] and ch["before"]["duration"]==ch["after"]["duration"]
            rev+=1
        bad=fixtures/"bad.png";bad.write_bytes(b"not an image")
        before=run("inspect",id);count=blobs()
        run("media","insert",id,"--revision",rev,"--question-id","q","--role","question","--file",bad,"--execute",error="media_format_mismatch")
        run("media","insert",id,"--revision",rev-1,"--question-id","q","--role","question","--file",media[0][2],"--execute",error="revision_conflict")
        assert run("inspect",id)==before and blobs()==count
        restored=run("undo",id,"--revision",rev,"--restore-revision",7,"--execute")
        assert restored["current"]==inserted["current"] and restored["media"]==inserted["media"]
        # No local file needed; reuse existing active Q media in its A role.
        rev=restored["revision"]
        before=run("inspect",id);count=blobs()
        for role,kind,f in media[::2]:
            source=steps[(role,kind)]
            cmd=["media","reuse",id,"--revision",rev,"--question-id","q","--from-step",source,"--role","answer","--duration",3,"--wait","false"]
            if kind=="image":cmd+=["--caption","Shared image"]
            pre=run(*cmd);assert pre["dryRun"] and not pre["uploadedBlob"] and "mediaUploads" not in pre
            assert run("inspect",id)["revision"]==rev and blobs()==count
            result=run(*cmd,"--execute")
            assert result["changes"]==pre["changes"] and result["mediaReuses"]==pre["mediaReuses"]
            ch=result["changes"][0]
            assert ch["sourceStepId"]==source and ch["stepId"]!=source and ch["after"]["mediaId"]==ch["media"]["id"]
            assert ch["after"]["duration"]==3 and ch["after"]["wait"] is False
            assert result["media"]==before["media"] and blobs()==count
            rev+=1
        after=run("inspect",id)
        qbefore=before["current"]["rounds"][0]["themes"][0]["questions"][0]
        qafter=after["current"]["rounds"][0]["themes"][0]["questions"][0]
        assert all(next(s for s in qafter["steps"] if s["id"]==o["id"])==o for o in qbefore["steps"])
        out=data/"reuse.siq";run("export",id,"--revision",rev,"--output",out)
        with ZipFile(out) as z:
            xml_bytes=z.read("content.xml")
            etree.XMLSchema(etree.parse(str(args.xsd))).assertValid(etree.fromstring(xml_bytes))
            assert len([n for n in z.namelist() if n.startswith(("Images/","Audio/","Video/"))])==6
            root=ET.fromstring(xml_bytes)
            for _,kind,f in media[::2]:
                path={"image":"Images","audio":"Audio","video":"Video"}[kind]
                question_refs=[i.text for i in root.findall(".//s:param[@name='question']/s:item[@isRef='True']",namespace) if i.get("type")==kind]
                answer_refs=[i.text for i in root.findall(".//s:param[@name='answer']/s:item[@isRef='True']",namespace) if i.get("type")==kind]
                assert len(question_refs)==1 and question_refs[0] in answer_refs
                assert z.namelist().count(path+"/"+question_refs[0])==1
                assert sha(z.read(path+"/"+question_refs[0]))==baseline[f]
        run("media","reuse",id,"--revision",rev-1,"--question-id","q","--from-step",steps[("question","image")],"--role","answer","--execute",error="revision_conflict")
        run("media","reuse",id,"--revision",rev,"--question-id","q","--from-step","missing","--role","answer",error="not_found")
        blob=data/"blobs"/baseline[media[0][2]];original=blob.read_bytes()
        blob.write_bytes(bytes([original[0]^255])+original[1:])
        run("media","reuse",id,"--revision",rev,"--question-id","q","--from-step",steps[("question","image")],"--role","answer",error="media_corrupt")
        blob.write_bytes(original)
        # Profile-selected question: no draft, revision, or question arguments.
        run("--profile","reuse-test","profile","set","--pack","id:"+id,"--round","id:r","--theme","id:t","--question","id:q")
        short=run("--profile","reuse-test","m","reuse","--from-step",steps[("question","image")],"--role","answer")
        assert short["dryRun"] and short["revision"]==rev and not short["uploadedBlob"]
        assert run("inspect",id)==after and blobs()==count
        undo=run("undo",id,"--revision",rev,"--restore-revision",restored["revision"],"--execute")
        assert undo["current"]==before["current"] and undo["media"]==before["media"]
        print("PASS existing image/audio/video reuse (explicit and profile), no new blob/index, single shared ZIP entries and exactly preserved source, corruption/stale/undo")
        assert {f:sha(f.read_bytes()) for f in baseline}==baseline
        print("PASS: actual CLI six PNG/AVIF WAV/Opus MP4/WebM insert previews no writes, execution exact bytes and role SIQ export + XSD, three dedup replacements stable IDs, bad/stale no upload, undo and originals unchanged")
    finally:
        server.terminate()
        try:server.wait(timeout=5)
        except subprocess.TimeoutExpired:server.kill();server.wait()
