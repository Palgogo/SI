"""Neutral end-to-end live workspace contract exercised through the real Rust CLI."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
import zipfile
from xml.etree import ElementTree as ET

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--maker", type=Path, required=True, help="SIGameMaker self-hosted checkout")
parser.add_argument("--cli", type=Path, required=True)
parser.add_argument("--xsd", type=Path, help="Optional official pinned v5 XSD (requires lxml)")
parser.add_argument("--legacy", action="store_true", help="Exercise legacy reference #61 existing operations only")
args = parser.parse_args()
cli = args.cli.resolve()
namespace = {"s": "https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"}
png = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL6WQAAAABJRU5ErkJggg==")
sha = hashlib.sha256(png).hexdigest()


def question(prefix, price=100, captions=False):
    steps = [{"id": prefix+"-text", "type":"text", "value":"Neutral clue", "duration":2, "wait":True}]
    if captions:
        steps.append({"id":prefix+"-image","type":"image","mediaId":"shared","filename":"neutral.png","value":"","caption":"Image caption","duration":8,"wait":True})
    steps.append({"id":prefix+"-answer","type":"answer","duration":5,"wait":True})
    if captions:
        steps.append({"id":prefix+"-reveal","type":"image","mediaId":"shared","filename":"neutral.png","value":"","caption":"Reveal caption","duration":6,"wait":True})
    return {"id":prefix+"-q","type":"simple","price":price,"answer":"Neutral answer","alternatives":"Alternative","wrong":"Wrong","comment":"Presenter note","source":"Question source","info":{"authors":["Question author"],"sources":["Question source"],"showmanComments":"Presenter note"},"steps":steps, **({"revealMode":"custom"} if captions else {})}


def pack(prefix, author, source=False):
    rounds=[{"id":prefix+"-r","name":"Round","type":"standard","priceMultiplier":1,"themes":[{"id":prefix+"-t","name":"Theme","questions":[question(prefix,100,source)]}]}]
    if source:
        rounds.append({"id":"source-break","name":"Interlude","type":"interlude","questionPrice":175,"priceMultiplier":None,"themes":[{"id":"break-t","name":"Break","questions":[question("break",175,True)]}]})
    return {"id":prefix+"-p","name":prefix,"author":author,"description":"","difficulty":5,"language":"en-US","pricing":{"basePrice":100,"priceStep":100,"questions":5,"multiplyPrices":True},"rounds":rounds}


with tempfile.TemporaryDirectory() as td:
    data=Path(td)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0)); port=sock.getsockname()[1]
    origin=f"http://127.0.0.1:{port}"
    env={**os.environ,"DATA_DIR":td,"HOST":"127.0.0.1","PORT":str(port),"WORKSPACE_PREVIEW":"1"}
    server=subprocess.Popen(["node","server.mjs"],cwd=args.maker,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)

    def api(path, method="GET", body=None, raw=None):
        headers={"X-Quiz-Workspace":"1"}
        if body is not None:
            raw=json.dumps(body).encode();headers["Content-Type"]="application/json"
        request=urllib.request.Request(origin+path,data=raw,headers=headers,method=method)
        with urllib.request.urlopen(request,timeout=10) as r:
            return json.loads(r.read())

    def run(*cmd, error=None, payload=None):
        r=subprocess.run([cli,"workspace","--url",origin,*map(str,cmd),"--json"],capture_output=True,timeout=60,input=payload)
        if error is not None:
            assert r.returncode==1 and not r.stdout,(r.returncode,r.stdout,r.stderr)
            e=json.loads(r.stderr)["error"];assert e["code"]==error,e
            return e
        assert r.returncode==0 and not r.stderr,(r.returncode,r.stdout,r.stderr)
        result=json.loads(r.stdout);assert result["ok"] is True
        return result

    def inspect(id):
        return run("inspect",id)

    def apply(target,revision,operations,*flags,error=None):
        path=data/"plan.json"
        path.write_text(json.dumps({"schema_version":1,"draft_id":target,"revision":revision,"operations":operations}))
        return run("apply","--plan",path,*flags,error=error)

    try:
        for _ in range(100):
            try:
                api("/api/state");break
            except (OSError,urllib.error.URLError):time.sleep(.1)
        else: raise RuntimeError("Maker server did not start")
        initial=run("list")
        if args.legacy:
            assert initial["drafts"]==[]
        else:
            assert initial["migrated"] is False and initial["drafts"]==[]
            assert not (data/"workspace.json").exists(), "read-only list cannot implicitly migrate"
            api("/api/workspace/migrate","POST",{"legacyRevision":initial["legacy_revision"]})
        api("/api/blob/"+sha,"PUT",raw=png)
        ref={"__quizBlob":sha,"type":"image/png"}
        src_pack=pack("source","Source author",True)
        if args.legacy:src_pack["rounds"].pop()
        else:
            src_pack["rounds"][0]["themes"].append({"id":"source-extra-t","name":"Кино 🎬","questions":[question("extra",200,True)]})
            src_pack["rounds"].append({"id":"source-other-r","name":"Other round","type":"standard","priceMultiplier":1,"themes":[{"id":"other-t","name":"Theme","questions":[question("other",100,True)]}]})
        source=api("/api/workspace/drafts","POST",{"name":"Source","current":src_pack,"media":[["shared",ref]]})
        target=api("/api/workspace/drafts","POST",{"name":"Target","current":pack("target","Target author"),"media":[]})
        sid,tid=source["id"],target["id"]
        assert {d["id"] for d in run("list")["drafts"]}=={sid,tid}
        assert run("focus",tid,"--session","neutral-editor","--round-id","target-r","--theme-id","target-t","--question-id","target-q")["context"]["questionId"]=="target-q"
        assert run("context","--session","neutral-editor")["context"]["draftId"]==tid
        before=inspect(tid);source_before=inspect(sid)
        ops=[
          {"op":"setPack","packId":"target-p","fields":{"name":"Reviewed Target","difficulty":0}},
          {"op":"setQuestion","questionId":"target-q","fields":{"answer":"Primary\nanswer","alternatives":["Alt line\ncontinued"," other "],"wrong":["Wrong\nline"]}},
          {"op":"copyQuestion","sourceDraftId":sid,"sourceRevision":1,"questionId":"source-q","targetThemeId":"target-t"},
          {"op":"copyTheme","sourceDraftId":sid,"sourceRevision":1,"themeId":"source-t","targetRoundId":"target-r"},
          {"op":"copyRound","sourceDraftId":sid,"sourceRevision":1,"roundId":"source-break"},
        ]
        if args.legacy:
            ops.pop()
            ops[0]["fields"]["difficulty"]=4
            ops[1]["fields"]={"answer":"Neutral edited","alternatives":"Alt1\nAlt2","wrong":"Wrong"}
        preview=apply(tid,1,ops)
        assert preview["dryRun"] is True and preview["revision"]==1 and len(preview["changes"])==len(ops)
        assert inspect(tid)==before and inspect(sid)==source_before
        committed=apply(tid,1,ops,"--execute")
        assert committed["dryRun"] is False and committed["revision"]==2
        after=inspect(tid)
        assert committed["current"]==after["current"] and inspect(sid)==source_before
        assert after["current"]["name"]=="Reviewed Target" and after["current"]["difficulty"]==(4 if args.legacy else 0)
        rounds=after["current"]["rounds"]
        copied_q=rounds[0]["themes"][0]["questions"][1]
        assert copied_q["id"]!="source-q" and "Source author" in copied_q["info"]["authors"]
        assert [s.get("caption") for s in copied_q["steps"] if s["type"]=="image"]==["Image caption","Reveal caption"]
        assert rounds[0]["themes"][1]["id"]!="source-t" and len(rounds[0]["themes"][1]["questions"])==1
        if not args.legacy:assert rounds[1]["type"]=="interlude" and rounds[1]["questionPrice"]==175
        assert all(m[1]["__quizBlob"]==sha for m in after["media"])
        assert len({m[0] for m in after["media"]})==len(after["media"])
        assert list((data/"blobs").iterdir()) and len(list((data/"blobs").iterdir()))==1
        apply(tid,1,ops,"--execute",error="revision_conflict")
        bad=[dict(ops[2],sourceRevision=2)]
        apply(tid,2,bad,"--execute",error="stale_source")
        if not args.legacy:
            unsupported=[{"op":"setQuestion","questionId":"target-q","fields":{"type":"secretNoQuestion"}}]
            apply(tid,2,unsupported,error="invalid_field")
        assert inspect(tid)==after and inspect(sid)==source_before
        assert run("history",tid)["history"][0]["revision"]==1
        if not args.legacy:
            diff=run("diff",tid,"--revision",2,"--from-revision",1)
            assert diff["changeCount"]>0 and any(c["path"]=="/name" for c in diff["changes"])
            assert run("inspect",tid,"--revision",1)==before
            out=data/"exported.siq"
            run("export",tid,"--revision",1,"--output",out,error="revision_conflict")
            assert not out.exists()
            result=run("export",tid,"--revision",2,"--output",out)
            assert result["validated"] is True and result["sha256"]==hashlib.sha256(out.read_bytes()).hexdigest()
            assert inspect(tid)==after
            with zipfile.ZipFile(out) as archive:
                assert archive.testzip() is None
                xml_bytes=archive.read("content.xml")
                if args.xsd:
                    from lxml import etree
                    etree.XMLSchema(etree.parse(str(args.xsd))).assertValid(etree.fromstring(xml_bytes))
                xml=ET.fromstring(xml_bytes)
                questions=xml.findall(".//s:question",namespace)
                assert len(questions)==4
                assert [x.text for x in questions[0].findall("s:right/s:answer",namespace)]==["Primary\nanswer","Alt line\ncontinued"," other "]
                assert [x.text for x in questions[0].findall("s:wrong/s:answer",namespace)]==["Wrong\nline"]
                assert all(hashlib.sha256(archive.read(n)).hexdigest()==sha for n in archive.namelist() if n.startswith("Images/"))
                assert "Source author" in archive.read("content.xml").decode()
                assert json.loads(archive.read("SIGameMaker.json"))["rounds"][1]["type"]=="interlude"
                captions=json.loads(archive.read("SIStudio-captions.json"))["captions"]
                assert sum(map(len,captions))==6
            run("export",tid,"--revision",2,"--output",out,error="output_exists")
        restored_preview=run("undo",tid,"--revision",2,"--restore-revision",1)
        assert restored_preview["dryRun"] is True and inspect(tid)==after
        restored=run("undo",tid,"--revision",2,"--restore-revision",1,"--execute")
        assert restored["revision"]==3 and restored["current"]==before["current"]
        assert inspect(tid)["current"]==before["current"] and inspect(sid)==source_before
        if not args.legacy:
            # One shell invocation resolves all exact selectors and pins both
            # revisions; repeating selectors is one atomic server plan.
            scope=run("scope","--pack","Source","--round","Round","--questions")
            assert scope["draft"]["id"]==sid and len(scope["rounds"][0]["themes"])==2
            assert scope["rounds"][0]["themes"][0]["questions"][0]["id"]=="source-q"
            assert "Neutral answer" not in json.dumps(scope)
            run("copy-theme","--from-pack","Source","--theme","Theme","--to-pack","Target","--to-round","Round",error="ambiguous_selector")
            run("copy-theme","--from-pack","Source","--from-round","Round","--theme","missing","--to-pack","Target","--to-round","Round",error="selector_not_found")
            run("copy-theme","--from-pack","Source","--from-round","Round","--theme","Theme","--theme","id:source-t","--to-pack","Target","--to-round","Round",error="duplicate_selector")
            batch=("copy-theme","--from-pack","Source","--from-round","Round","--theme","Theme","--theme","Кино 🎬","--to-pack","Target","--to-round","Round")
            before_batch=inspect(tid)
            preview=run(*batch)
            assert preview["dryRun"] and preview["operationCount"]==2
            assert preview["target"]["revision"]==3 and inspect(tid)==before_batch and inspect(sid)==source_before
            assert preview["plan"]["revision"]==3 and len(preview["plan"]["operations"])==2
            assert len(preview["changes"])==2 and all(c["questionCount"]==1 and c["mediaCount"]==1 for c in preview["changes"])
            committed=run(*batch,"--expect-source-revision",1,"--expect-target-revision",3,"--execute")
            assert committed["target"]["revision"]==4 and not committed["dryRun"]
            assert committed["changes"]==preview["changes"] and len(inspect(tid)["current"]["rounds"][0]["themes"])==3
            after_batch=inspect(tid)
            run(*batch,"--expect-source-revision",1,"--expect-target-revision",3,"--execute",error="revision_conflict")
            assert inspect(tid)==after_batch
            # Question selector ambiguity must be explicit, price selection
            # requires a narrowed source, and IDs target duplicate names safely.
            run("copy-question","--from-pack","Source","--from-round","Round","--question","Neutral clue","--to-pack","Target","--to-theme","id:target-t",error="ambiguous_selector")
            copied=run("copy-question","--from-pack","id:"+sid,"--from-round","Round","--from-theme","id:source-t","--question","price:100","--to-pack","id:"+tid,"--to-round","Round","--to-theme","id:target-t","--execute")
            assert copied["target"]["revision"]==5
            copied=run("copy-round","--from-pack","Source","--round","Interlude","--round","Other round","--to-pack","Target","--execute")
            assert copied["target"]["revision"]==6 and copied["operationCount"]==2
            # Use explicit session, never implicit global context; replay the
            # exact generated plan through stdin with no temporary plan file.
            run("focus",tid,"--session","neutral-editor","--round-id","target-r","--theme-id","target-t")
            preview=run("copy-theme","--from-pack","Source","--from-round","Round","--theme","id:source-extra-t","--session","neutral-editor")
            assert preview["dryRun"] and preview["target"]["revision"]==6
            assert run("apply","--plan","-",payload=json.dumps(preview["plan"]).encode())["dryRun"]
            assert inspect(tid)["revision"]==6
            executed=run("apply","--plan","-","--execute",payload=json.dumps(preview["plan"]).encode())
            assert executed["revision"]==7 and inspect(sid)==source_before
            # New independent round draft: no mutation on previews, stable
            # IDs across commit, explicit registered focus, final constraints,
            # copy into an empty round, full deletion counts and exact undo.
            rd=api("/api/workspace/drafts","POST",{"name":"Lifecycle","current":pack("roundlife","Author"),"media":[]})
            did=rd["id"];sel="id:"+did
            run("round","select",sel,"--round","Round","--session","not-registered",error="session_not_found")
            run("focus",did,"--session","round-life","--round-id","roundlife-r")
            assert run("round","list",sel)["draft"]["revision"]==1
            rcmd=("round","create",sel,"--revision",1,"--name","Fresh")
            p=run(*rcmd);assert p["dryRun"] and inspect(did)["revision"]==1
            c=run(*rcmd,"--execute")
            assert c["changes"]==p["changes"] and c["revision"]==2
            rid=c["changes"][0]["roundId"]
            assert c["current"]["rounds"][-1]["themes"]==[]
            run("round","select",sel,"--round","Fresh","--session","round-life")
            assert run("context","--session","round-life")["context"]["roundId"]==rid
            run("round","delete",sel,"--round",rid,"--revision",1,"--execute",error="revision_conflict")
            rcmd=("round","rename",sel,"--revision",2,"--round","id:"+rid,"--name","Round")
            assert run(*rcmd)["dryRun"]
            assert run(*rcmd,"--execute")["revision"]==3
            run("round","delete",sel,"--round","Round","--revision",3,error="ambiguous_selector")
            copied_round=run("copy-theme","--from-pack","id:"+sid,"--from-round","Round","--theme","id:source-t","--to-pack",sel,"--to-round","id:"+rid,"--execute")
            assert copied_round["target"]["revision"]==4
            out_round=data/"round-life.siq";run("export",did,"--revision",4,"--output",out_round)
            with zipfile.ZipFile(out_round) as archive:
                assert archive.testzip() is None
                if args.xsd:
                    from lxml import etree
                    etree.XMLSchema(etree.parse(str(args.xsd))).assertValid(etree.fromstring(archive.read("content.xml")))
                assert all(hashlib.sha256(archive.read(n)).hexdigest()==sha for n in archive.namelist() if n.startswith("Images/"))
            filled=inspect(did)
            rcmd=("round","delete",sel,"--revision",4,"--round","id:"+rid)
            p=run(*rcmd);assert p["dryRun"] and inspect(did)==filled
            assert p["changes"][0]["questions"]==1 and p["changes"][0]["themes"]==1 and p["changes"][0]["media"]==1 and p["changes"][0]["blobsDeleted"]==0
            c=run(*rcmd,"--execute");assert c["changes"]==p["changes"] and c["media"]==filled["media"]
            undone=run("undo",did,"--revision",5,"--restore-revision",4,"--execute")
            assert undone["current"]==filled["current"]
            final=run("round","create",sel,"--revision",6,"--name","Final","--final","--execute")
            assert final["current"]["rounds"][-1]["type"]=="final"
            run("round","create",sel,"--revision",7,"--name","Second final","--type","final",error="incompatible_round")
            normal=run("round","create",sel,"--revision",7,"--name","Before final","--execute")
            assert normal["current"]["rounds"][-2]["name"]=="Before final"
            assert inspect(sid)==source_before
            print("PASS exact round list/create/select/rename/delete, empty drafts, final constraint, atomic theme fill/export, delete report/historical undo")
            # Duplicate pack display names are never guessed.
            api("/api/workspace/drafts","POST",{"name":"Source","current":pack("ambiguous","Other"),"media":[]})
            run(*batch,error="ambiguous_selector")
            assert inspect(tid)["revision"]==7
            # Export the convenience result and verify real media and editor
            # sidecars after batch transfers.
            out=data/"convenience.siq";run("export",tid,"--revision",7,"--output",out)
            with zipfile.ZipFile(out) as archive:
                assert archive.testzip() is None
                if args.xsd:
                    from lxml import etree
                    etree.XMLSchema(etree.parse(str(args.xsd))).assertValid(etree.fromstring(archive.read("content.xml")))
                assert all(hashlib.sha256(archive.read(n)).hexdigest()==sha for n in archive.namelist() if n.startswith("Images/"))
                assert "Source author" in archive.read("content.xml").decode()
                assert json.loads(archive.read("SIGameMaker.json"))["rounds"][1]["type"]=="interlude"
                assert sum(map(len,json.loads(archive.read("SIStudio-captions.json"))["captions"]))==12
            print("PASS one-invocation exact-name/ID copy theme batch, question/round copies, explicit session, pinned preview/replay stdin, ambiguity and stale rejection; source unchanged, real export valid")
        print("PASS old reference #61 CLI discovery/focus/inspect, legacy answer strings, copy question/theme/media/credits, conflict, restore" if args.legacy else "PASS real Maker API + CLI discovery/session, exact answer edit, copy question/theme/round/media/credits, conflict and dry-run, diff, revision-pinned export with CRC/SHA, restore")
    finally:
        server.terminate()
        try: server.wait(timeout=5)
        except subprocess.TimeoutExpired:server.kill();server.wait()
