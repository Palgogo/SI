"""Neutral actual Maker API acceptance for explicit local profiles and shorthand."""
import argparse, hashlib, json, os, socket, stat, struct, subprocess, tempfile, time, urllib.request, urllib.error, zipfile, zlib
from pathlib import Path
from xml.etree import ElementTree as ET

p=argparse.ArgumentParser(description=__doc__)
p.add_argument("--maker",type=Path,required=True)
p.add_argument("--cli",type=Path,required=True)
p.add_argument("--xsd",type=Path)
args=p.parse_args()
cli=args.cli.resolve()
namespace={"s":"https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd"}

def png(rgb):
    def chunk(t,data):return struct.pack(">I",len(data))+t+data+struct.pack(">I",zlib.crc32(t+data))
    return b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",1,1,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(bytes([0,*rgb])))+chunk(b"IEND",b"")

def pack(prefix,author):
    return {"id":prefix+"-p","name":prefix,"author":author,"description":"","difficulty":5,"language":"en-US","rounds":[
        {"id":prefix+"-r","name":"Round","type":"standard","themes":[{"id":prefix+"-t","name":"Theme","questions":[
            {"id":prefix+"-q","type":"simple","price":100,"answer":"Neutral answer","alternatives":"","wrong":"","comment":"","source":"","steps":[{"id":prefix+"-text","type":"text","value":"Neutral clue","duration":0,"wait":True},{"id":prefix+"-answer","type":"answer","duration":5,"wait":True}]}]}]}
    ]}

with tempfile.TemporaryDirectory() as td:
    data=Path(td)/"server";data.mkdir()
    profiles=Path(td)/"profiles"
    with socket.socket() as sock:sock.bind(("127.0.0.1",0));port=sock.getsockname()[1]
    origin=f"http://127.0.0.1:{port}"
    env={**os.environ,"DATA_DIR":str(data),"HOST":"127.0.0.1","PORT":str(port),"WORKSPACE_PREVIEW":"1"}
    cli_env={**os.environ,"SIQ_WORKSPACE_PROFILE_DIR":str(profiles)}
    cli_env.pop("SIQ_WORKSPACE_PROFILE",None)
    server=subprocess.Popen(["node","server.mjs"],cwd=args.maker,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)

    def api(path,method="GET",body=None):
        headers={"X-Quiz-Workspace":"1"};raw=None
        if body is not None:raw=json.dumps(body).encode();headers["Content-Type"]="application/json"
        request=urllib.request.Request(origin+path,data=raw,headers=headers,method=method)
        with urllib.request.urlopen(request,timeout=10) as r:return json.loads(r.read())

    def run(*cmd,profile=None,url=False,error=None,env_profile=None):
        flags=["ws"]
        if profile:flags+=["--profile",profile]
        if url:flags+=["--url",origin if url is True else url]
        env=dict(cli_env)
        if env_profile:env["SIQ_WORKSPACE_PROFILE"]=env_profile
        result=subprocess.run([cli,*flags,*map(str,cmd),"--json"],env=env,capture_output=True,timeout=60)
        if error:
            assert result.returncode==1 and not result.stdout,(result.returncode,result.stdout,result.stderr)
            e=json.loads(result.stderr)["error"];assert e["code"]==error,e;return e
        assert result.returncode==0 and not result.stderr,(result.returncode,result.stdout,result.stderr)
        value=json.loads(result.stdout);assert value["ok"];return value

    def inspect(id):return run("inspect",id,url=True)
    def ctx(profile="agent-a",stored=False):return run("profile","show",*(["--stored"] if stored else []),profile=profile)["context"]

    try:
        for _ in range(100):
            try: api("/api/state");break
            except (OSError,urllib.error.URLError):time.sleep(.1)
        else:raise RuntimeError("Maker did not start")
        api("/api/workspace/migrate","POST",{"legacyRevision":0})
        source=api("/api/workspace/drafts","POST",{"name":"Source","current":pack("source","Source author"),"media":[]})
        target=api("/api/workspace/drafts","POST",{"name":"Target","current":pack("target","Target author"),"media":[]})
        sid,tid=source["id"],target["id"]
        original_source=inspect(sid);original_target=inspect(tid)
        run("p","set","--pack","Target","--round","Round","--theme","Theme","--question","price:100",profile="agent-a",url=True)
        run("profile","set","--pack","Source","--round","Round",profile="agent-b",url=True)
        a=ctx();b=ctx("agent-b")
        assert a["pack"]["id"]==tid and a["question"]["id"]=="target-q"
        assert b["pack"]["id"]==sid and b["theme"] is None
        assert stat.S_IMODE((profiles/"agent-a.json").stat().st_mode)&0o077==0
        assert stat.S_IMODE(profiles.stat().st_mode)&0o077==0
        assert "allow_remote" not in (profiles/"agent-a.json").read_text()
        assert inspect(tid)==original_target and inspect(sid)==original_source
        # Explicit environment selection and explicit argument override.
        assert run("r","list",env_profile="agent-a")["draft"]["id"]==tid
        assert run("round","list",profile="agent-b",env_profile="agent-a")["draft"]["id"]==sid
        assert run("scope",profile="agent-a")["draft"]["id"]==tid
        # No profile or mismatched origin must never silently use old saved IDs.
        run("profile","show",profile="agent-a",url="http://127.0.0.1:1",error="profile_origin_mismatch")
        run("copy-theme","--from-pack","Source","--theme","Theme",profile="agent-a",url="http://127.0.0.1:1",error="invalid_workspace_plan")
        run("round","delete",sid,"--execute",profile="agent-a",error="profile_parent_mismatch")
        assert inspect(sid)==original_source and inspect(tid)==original_target
        # Profile commands do not persist a remote bypass or credentials.
        run("profile","set",profile="unsafe",url="http://192.0.2.1",error="invalid_workspace_url")
        run("profile","set",profile="../unsafe",url=True,error="invalid_workspace_plan")
        r=subprocess.run([cli,"workspace","--profile","remote","--url","https://example.invalid","--allow-remote","profile","set","--json"],env=cli_env,capture_output=True)
        assert r.returncode==0,r.stderr
        assert ctx("remote",True)["origin"]=="https://example.invalid"
        run("profile","show",profile="remote",error="invalid_workspace_url")
        # Profile uses live revision, not the old saved r1.
        preview=run("round","rename","--name","Renamed",profile="agent-a")
        assert preview["dryRun"] and inspect(tid)==original_target
        changed=run("round","rename","--name","Renamed","--execute",profile="agent-a")
        assert changed["revision"]==2
        assert ctx()["round"]["name"]=="Renamed"
        assert ctx(stored=True)["last_observed_revision"]==1
        # Existing profile selection survives rename; copy and direct edits are shorter.
        copied=run("copy-theme","--from-pack","Source","--theme","Theme","--execute",profile="agent-a")
        assert copied["target"]["revision"]==3 and inspect(sid)==original_source
        run("question","edit","--answer","Edited\nanswer","--text","Edited clue","--alternative","Alt\nline",profile="agent-a")
        assert inspect(tid)["revision"]==3
        edited=run("q","edit","--answer","Edited\nanswer","--text","Edited clue","--alternative","Alt\nline","--execute",profile="agent-a")
        assert edited["revision"]==4
        q=inspect(tid)["current"]["rounds"][0]["themes"][0]["questions"][0]
        assert q["answer"]=="Edited\nanswer" and q["steps"][0]["value"]=="Edited clue"
        # Media commands derive selected question/revision live, preflight is still read-only.
        first=Path(td)/"first.png";first.write_bytes(png([255,0,0]))
        second=Path(td)/"second.png";second.write_bytes(png([0,255,0]))
        pre=run("media","insert","--role","question","--file",first,profile="agent-a")
        assert pre["dryRun"] and not pre["uploadedBlob"] and inspect(tid)["revision"]==4
        inserted=run("media","insert","--role","question","--file",first,"--execute",profile="agent-a")
        assert inserted["revision"]==5
        step=inserted["changes"][0]["stepId"]
        replaced=run("m","replace","--step-id",step,"--file",second,"--execute",profile="agent-a")
        assert replaced["revision"]==6
        out=Path(td)/"profile-export.siq";run("export",tid,"--revision",6,"--output",out,url=True)
        with zipfile.ZipFile(out) as z:
            assert z.testzip() is None
            xml=z.read("content.xml")
            if args.xsd:
                from lxml import etree
                etree.XMLSchema(etree.parse(str(args.xsd))).assertValid(etree.fromstring(xml))
            q=ET.fromstring(xml).find(".//s:question",namespace)
            assert q.find("s:right/s:answer",namespace).text=="Edited\nanswer"
            images=[z.read(n) for n in z.namelist() if n.startswith("Images/")]
            assert images==[second.read_bytes()]
        # Explicit source/target ambiguity and stale preview guard.
        run("round","rename","--name","Old","--revision",1,"--execute",profile="agent-a",error="revision_conflict")
        # Create/select/delete a neutral empty round. Profile local context has no implicit browser focus.
        spare=run("round","create","--name","Spare","--execute",profile="agent-a")
        assert spare["revision"]==7
        run("profile","set","--round","Spare",profile="agent-a")
        saved=ctx();assert saved["round"]["name"]=="Spare" and saved["theme"] is None and saved["question"] is None
        run("media","insert","--role","question","--file",first,profile="agent-a",error="profile_selection_missing")
        run("round","delete",profile="agent-a")
        assert inspect(tid)["revision"]==7
        removed=run("round","delete","--execute",profile="agent-a")
        assert removed["revision"]==8
        run("profile","show",profile="agent-a",error="selector_not_found")
        run("round","rename","--name","Ghost","--execute",profile="agent-a",error="selector_not_found")
        run("profile","set","--round","Renamed","--theme","id:target-t","--question","id:target-q",profile="agent-a")
        assert ctx()["question"]["id"]=="target-q"
        run("profile","clear","--level","round",profile="agent-a")
        assert ctx()["pack"]["id"]==tid and ctx()["round"] is None
        run("profile","set","--pack","Source",profile="agent-a")
        assert ctx()["pack"]["id"]==sid and ctx()["round"] is None
        assert ctx("agent-b")==b and inspect(sid)==original_source
        # Selecting a different origin clears the previous hierarchy.
        run("profile","set",profile="agent-a",url="http://127.0.0.1:1")
        assert ctx("agent-a",True)["pack"] is None
        # Native installed package regression: new feature works through current
        # exact Maker API, not merely in help output. Separate profile unaffected.
        run("profile","set","--pack","Target","--round","Renamed","--theme","id:target-t","--question","id:target-q",profile="agent-a",url=True)
        initial=inspect(tid)
        preview=run("q","reveal-text","--text","Visible package explanation",profile="agent-a")
        assert preview["dryRun"] and inspect(tid)==initial
        created=run("q","reveal-text","--text","Visible package explanation","--execute",profile="agent-a")
        reveal_id=created["changes"][0]["stepId"]
        run("q","reveal-text","--step-id",reveal_id,"--text","Revised visible explanation","--execute",profile="agent-a")
        result=inspect(tid)
        final_q=result["current"]["rounds"][0]["themes"][0]["questions"][0]
        assert final_q["answer"]=="Edited\nanswer" and final_q["steps"][-1]["value"]=="Revised visible explanation"
        assert final_q["steps"][-1]["id"]==reveal_id and final_q["revealMode"]=="custom"
        assert inspect(sid)==original_source
        print("PASS explicit local profile isolation/permissions, origin and ancestor guards, live revision, short round/copy/question/media/reveal text, XSD and source preservation")
    finally:
        server.terminate()
        try:server.wait(timeout=5)
        except subprocess.TimeoutExpired:server.kill();server.wait()
