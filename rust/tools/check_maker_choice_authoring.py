"""Neutral end-to-end choice authoring through Maker HTTP, CLI, Chromium and SIQ v5."""
import argparse, base64, json, os, socket, subprocess, tempfile, time, urllib.error, urllib.request, zipfile
from pathlib import Path
from lxml import etree
from playwright.sync_api import sync_playwright, expect
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--maker',type=Path,required=True)
parser.add_argument('--cli',type=Path,required=True)
parser.add_argument('--chromium',type=Path,required=True)
parser.add_argument('--xsd',type=Path,required=True)
args=parser.parse_args()
ROOT=args.maker.resolve()
BIN=str(args.cli.resolve())
schema=etree.XMLSchema(etree.parse(str(args.xsd.resolve())))
temp=tempfile.TemporaryDirectory(prefix='siq-choice-qa-')
OUT=Path(temp.name)
NS='https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd'
PNG=base64.b64decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL6WQAAAABJRU5ErkJggg==')
source=OUT/'seed.siq'; export=OUT/'export.siq'
with zipfile.ZipFile(source,'w') as archive:
    archive.writestr('content.xml', f'<package xmlns="{NS}" name="QA neutral" version="5" id="qa-neutral"><rounds><round name="Seed round" type="standard"><themes><theme name="Seed theme"><questions><question price="100" type="simple"><params><param name="question" type="content"><item type="text" waitForFinish="True">Baseline image question</item><item type="image" isRef="True" waitForFinish="True">neutral.png</item></param><param name="answerDuration">7</param></params><right><answer>Baseline answer</answer></right></question></questions></theme></themes></round></rounds></package>')
    archive.writestr('Images/neutral.png', PNG)
with socket.socket() as sock:sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
addr=f'http://127.0.0.1:{port}'; data=OUT/'data'; proc=None
# Separate data directory per run, no existing user data.
data=Path(tempfile.mkdtemp(prefix='isolated-data-',dir=OUT))
def start():
    global proc
    proc=subprocess.Popen(['node','server.mjs'],cwd=ROOT,env={**os.environ,'DATA_DIR':str(data),'PORT':str(port),'HOST':'127.0.0.1','WORKSPACE_PREVIEW':'1'},stdout=open(OUT/'server.log','a'),stderr=subprocess.STDOUT)
    for _ in range(120):
        if proc.poll() is not None: raise RuntimeError('server exited')
        try:urllib.request.urlopen(urllib.request.Request(addr+'/api/state',headers={'X-Quiz-Workspace':'1'}),timeout=.5).close();return
        except OSError:time.sleep(.1)
    raise RuntimeError('server not ready')
def stop():
    global proc
    if proc and proc.poll() is None:proc.terminate();proc.wait(timeout=10)
def api(path,method='GET',body=None,status=200,raw=False):
    b=None if body is None else json.dumps(body).encode();req=urllib.request.Request(addr+path,data=b,method=method,headers={'X-Quiz-Workspace':'1','Content-Type':'application/json'})
    try: resp=urllib.request.urlopen(req,timeout=10)
    except urllib.error.HTTPError as error:resp=error
    assert resp.status==status,(resp.status,resp.read().decode(errors='replace'));return resp.read() if raw else json.load(resp)
def cli(*args,ok=True):
    cmd=[BIN,'ws','--json','--url',addr,*map(str,args)]
    env={**os.environ,'XDG_CONFIG_HOME':str(data/'cli-config'),'SIQ_WORKSPACE_PROFILE_DIR':str(data/'cli-config'/'profiles')};env.pop('SIQ_WORKSPACE_PROFILE',None)
    p=subprocess.run(cmd,capture_output=True,text=True,env=env,timeout=30)
    print('CLI', ' '.join(cmd[4:]), 'exit',p.returncode,flush=True)
    with open(OUT/'cli-output.jsonl','a') as f:f.write(json.dumps({'argv':cmd[1:],'code':p.returncode,'stdout':p.stdout,'stderr':p.stderr},ensure_ascii=False)+'\n')
    if not ok:
        assert p.returncode!=0,(cmd,p.stdout,p.stderr);return
    assert p.returncode==0,(cmd,p.stdout,p.stderr)
    try:return json.loads(p.stdout)
    except Exception: return p.stdout

def choices(doc):return doc['current']['rounds'][1]['themes'][0]['questions'][0]
def state():return api(f'/api/workspace/drafts/{draft}')
def check_q(doc, opts, correct):
    q=choices(doc)
    assert [(o['label'],o['text']) for o in q['options']]==opts,q
    assert q['correctOption']==correct and q['answer']==dict(opts)[correct],q
    return q

def pair_args(opts):return [v for k,t in opts for v in ('--option',k+'='+t)]
def preview_execute(args, old, revision):
    preview=cli(*args)
    # CLI returns the exact operation plan/revision and change evidence.
    assert preview['dryRun'] and preview['revision']==revision,preview
    assert state()==old
    result=cli(*args,'--execute')
    assert not result['dryRun'] and result['revision']==revision+1,result
    assert preview['changes']==result['changes']
    saved=state(); assert saved['revision']==revision+1
    if 'current' in result:
        assert preview['current']==result['current']
        assert saved['current']==result['current']
    return saved

def wait_catalog(n):
    for i in range(120):
        rows=api('/api/workspace')['drafts']
        if len(rows)==n:return rows
        time.sleep(.25)
    raise AssertionError(('catalog did not reach expected size',n,rows))

def check_ui(page, opts, correct):
    expect(page.locator('.studio-option')).to_have_count(len(opts),timeout=20000)
    for i,(label,txt) in enumerate(opts):
        expect(page.locator(f'[data-option="{i}"]')).to_have_value(txt)
    idx=[x[0] for x in opts].index(correct)
    expect(page.locator(f'input[name="correct-option"][value="{idx}"]')).to_be_checked()
    audience=page.locator('[data-audience-preview]')
    for label,txt in opts:expect(audience).to_contain_text(txt)

try:
    start()
    with sync_playwright() as pw:
        browser=pw.chromium.launch(executable_path=str(args.chromium.resolve()),args=['--no-sandbox','--disable-dev-shm-usage'])
        context=browser.new_context(viewport={'width':1440,'height':1000},accept_downloads=True,reduced_motion='reduce')
        page=context.new_page();errors=[];page.on('pageerror',lambda e:errors.append(str(e)));page.goto(addr)
        page.once('dialog',lambda dialog:dialog.accept());page.locator('[data-action="workspace-migrate"]').click()
        expect(page.locator('[data-workspace-retain]')).to_be_visible(timeout=15000)
        page.locator('#import-file').set_input_files(str(source));expect(page.locator('.studio-pack-name')).to_contain_text('QA neutral',timeout=20000)
        expect(page.locator('#save-status')).to_have_text('Сохранено на NUC',timeout=20000)
        row=wait_catalog(1)[0];draft=row['id'];old=state();baseline=old['current']['rounds'][0];baseline_media=old['media'];rev=old['revision']
        # Existing round creation: explicitly create an empty round through the real CLI.
        rargs=['r','create',draft,'--revision',rev,'--name','Choice round'];new=preview_execute(rargs,old,rev);rev=new['revision'];assert new['current']['rounds'][1]['themes']==[]
        # New theme and choice question from the empty round.
        targs=['theme','create',draft,'--round','Choice round','--revision',rev,'--name','Choice topic'];new=preview_execute(targs,state(),rev);rev=new['revision'];assert new['current']['rounds'][1]['themes'][0]['questions']==[]
        opts=[('A','Venus'),('B','Jupiter'),('C','Saturn'),('D','Mars')]
        qargs=['q','create',draft,'--round','Choice round','--theme','Choice topic','--revision',rev,'--price',100,'--text','Which planet has the largest mass?',*pair_args(opts),'--correct-option','B']
        new=preview_execute(qargs,state(),rev);rev=new['revision'];q=check_q(new,opts,'B');qid=q['id']
        assert len(q['steps'])==2 and q['steps'][0]['value']=='Which planet has the largest mass?'
        assert new['current']['rounds'][0]==baseline and new['media']==baseline_media
        # Already-open browser must poll the changed workspace and expose board cell.
        expect(page.locator('[data-action="select-round"]')).to_have_count(2,timeout=20000)
        page.locator('[data-action="select-round"]').nth(1).click()
        page.locator('[data-action="board-question"]').first.click()
        check_ui(page,opts,'B');page.screenshot(path=str(OUT/'choice-initial.png'))
        # Correct option edit is supported without replacing options. Browser sees it live.
        eargs=['q','edit',draft,'--revision',rev,'--question-id',qid,'--correct-option','C'];new=preview_execute(eargs,state(),rev);rev=new['revision'];check_q(new,opts,'C');check_ui(page,opts,'C')
        # Add an image to the question; then replace ordered labels/options and clue together.
        mediafile=OUT/'choice.png';mediafile.write_bytes(PNG)
        margs=['m','insert',draft,'--revision',rev,'--question-id',qid,'--role','question','--file',mediafile]
        m=cli(*margs,'--execute');rev=m['revision'];old=state();media_before=old['media'];image_steps=[s for s in choices(old)['steps'] if s['type']=='image'];assert len(image_steps)==1
        opts2=[('А','Земля'),('Б','Сатурн'),('В','Юпитер = гигант'),('Г','Марс')]
        eargs=['q','edit',draft,'--revision',rev,'--question-id',qid,'--text','Какая планета самая массивная?',*pair_args(opts2),'--correct-option','В'];new=preview_execute(eargs,old,rev);rev=new['revision'];q=check_q(new,opts2,'В');assert [s for s in q['steps'] if s['type']=='image']==image_steps;assert new['media']==media_before;assert new['current']['rounds'][0]==baseline
        check_ui(page,opts2,'В');page.screenshot(path=str(OUT/'choice-edited.png'))
        # Invalid options and stale revisions must not alter persisted draft.
        good=state();good_bytes=(data/'workspace.json').read_bytes()
        bads=[(['--option','X=one','--option','X=two','--correct-option','X'],rev),(['--option','X=same','--option','Y=SAME','--correct-option','X'],rev),(['--option','X=','--option','Y=two','--correct-option','Y'],rev),(['--option','X=one','--option','Y=two','--correct-option','Z'],rev),(['--option','X=one','--option','Y=two'],rev),(['--correct-option','А'],rev-1)]
        for extra,r in bads:
            cli('q','edit',draft,'--question-id',qid,'--revision',r,*extra,'--execute',ok=False)
            assert state()==good and (data/'workspace.json').read_bytes()==good_bytes
        # API transaction containing a valid edit + invalid choice rollback must be atomic.
        failed=api(f'/api/workspace/drafts/{draft}/apply','POST',{'revision':rev,'dryRun':False,'operations':[{'op':'setQuestion','questionId':qid,'fields':{'comment':'not committed'}},{'op':'setQuestion','questionId':qid,'fields':{'options':[{'label':'x','text':'one'},{'label':'x','text':'two'}],'correctOption':'x'}}]},status=400)
        assert state()==good and (data/'workspace.json').read_bytes()==good_bytes
        # The explicit profile uses stable selected IDs and live revisions for creation.
        cli('--profile','author','p','set','--pack',f'id:{draft}','--round','Choice round','--theme','Choice topic')
        pargs=['--profile','author','q','create','--price',200,'--text','Capital of Italy?','--answer','Rome','--comment','Host only']
        new=preview_execute(pargs,good,rev);rev=new['revision']
        plain=new['current']['rounds'][1]['themes'][0]['questions'][1]
        assert plain['price']==200 and plain['answer']=='Rome' and not plain.get('options') and plain['comment']=='Host only',plain
        check_q(new,opts2,'В'); good=state()
        # Export through exact CLI, validate original image bytes and content.xml choice data.
        cli('export',draft,'--revision',rev,'--output',export)
        with zipfile.ZipFile(export) as z:
            xml=z.read('content.xml');schema.assertValid(etree.fromstring(xml))
            assert all(v.encode() in xml for k,v in opts2) and 'Какая планета'.encode() in xml
            assert all(z.read(n)==PNG for n in z.namelist() if n.startswith('Images/'))
            assert len([n for n in z.namelist() if n.startswith('Images/')])>=1
        checked=subprocess.run([BIN,'validate',str(export),'--json'],capture_output=True,check=True,timeout=60)
        verdict=json.loads(checked.stdout);assert verdict['ok'] and verdict['missing_media']==0 and verdict['media_crc_and_sha256_verified']>=1,verdict
        # Server restart and browser re-import exported SIQ as independent draft.
        context.close();stop();start();assert state()==good
        context=browser.new_context(viewport={'width':1440,'height':1000},accept_downloads=True,reduced_motion='reduce');page=context.new_page();page.on('pageerror',lambda e:errors.append(str(e)));page.goto(addr)
        expect(page.locator('[data-workspace-retain]')).to_be_visible(timeout=15000)
        page.locator('#import-file').set_input_files(str(export))
        rows=wait_catalog(2);other=next(x['id'] for x in rows if x['id']!=draft);roundtrip=api('/api/workspace/drafts/'+other)
        q2=check_q(roundtrip,opts2,'В');assert q2['price']==100 and any(s['type']=='image' for s in q2['steps'])
        assert roundtrip['current']['rounds'][1]['themes'][0]['questions'][1]['answer']=='Rome'
        assert state()==good
        page.locator('[data-action="select-round"]').nth(1).click();page.locator('[data-action="board-question"]').first.click();check_ui(page,opts2,'В');page.screenshot(path=str(OUT/'choice-roundtrip.png'))
        assert not errors,errors
        context.close();browser.close()
    print('PASS: CLI create round/theme/choice question, dry-run deterministic IDs, existing media preserved, live UI correct option and text edits, invalid choices and stale revision rollback, archive export and browser re-import after restart, answer and media preserved',flush=True)
finally:
    stop()
    temp.cleanup()
