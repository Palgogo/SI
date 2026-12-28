"""Reproduce the early static file-input event while workspace initialization is delayed."""
import json, os, subprocess, tempfile, time, urllib.request
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
ROOT=Path(__file__).resolve().parents[1]
BASE='http://127.0.0.1:18769'
HEADERS={'X-Quiz-Workspace':'1'}
def api(path):
    with urllib.request.urlopen(urllib.request.Request(BASE+path,headers=HEADERS),timeout=10) as r:
        return json.load(r)
with tempfile.TemporaryDirectory() as d:
    pth=Path(d)/'normal.siq'
    subprocess.run(['node','tests/make-fixture.mjs',str(pth)],cwd=ROOT,check=True)
    p=subprocess.Popen(['node','server.mjs'],cwd=ROOT,env={**os.environ,'DATA_DIR':str(Path(d)/'data'),'PORT':'18769','HOST':'127.0.0.1'},stdout=subprocess.DEVNULL)
    try:
        for i in range(50):
            try:api('/api/workspace');break
            except OSError:time.sleep(.1)
        else:raise RuntimeError('server not ready')
        with sync_playwright() as pw:
            b=pw.chromium.launch(**({'executable_path':os.environ['CHROMIUM_PATH']} if 'CHROMIUM_PATH' in os.environ else {}),headless=True,args=['--no-sandbox','--disable-dev-shm-usage'])
            page=b.new_page()
            held=[];errors=[];console=[];failed=[];bad_http=[]
            page.on('pageerror',lambda e:errors.append(e.stack))
            page.on('console',lambda msg:console.append(msg.text) if msg.type=='error' else None)
            page.on('requestfailed',lambda req:failed.append((req.url,req.failure)))
            page.on('response',lambda r:bad_http.append((r.url,r.status)) if r.status>=400 else None)
            def route(r):
                if r.request.method=='GET' and not held:held.append(r)
                else:r.continue_()
            page.route('**/api/workspace',route)
            page.goto(BASE,wait_until='domcontentloaded')
            for _ in range(100):
                if held:break
                page.wait_for_timeout(20)
            assert held,'workspace GET not seen'
            page.locator('#import-file').set_input_files(str(pth))
            # The input event must neither dereference an uninitialized question
            # model nor race a new draft creation against the held boot request.
            page.wait_for_timeout(500)
            assert not errors,errors
            assert api('/api/workspace')['drafts']==[]
            held[0].continue_()
            expect(page.locator('#save-status')).to_have_text('Сохранено на NUC',timeout=20000)
            expect(page.locator('#correct-answer')).to_have_value('Original answer')
            drafts=api('/api/workspace')['drafts']
            assert len(drafts)==1
            doc=api('/api/workspace/drafts/'+drafts[0]['id'])
            assert len(doc['media'])==6
            assert doc['current']['rounds'][0]['themes'][0]['questions'][0]['answer']=='Original answer'
            assert not (errors or console or failed or bad_http),(errors,console,failed,bad_http)
            b.close()
        print('Actual Chromium: early file input queued until boot; one durable draft, all six references, no errors')
    finally:p.terminate();p.wait(timeout=10)
