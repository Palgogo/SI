"""Actual Chromium workspace tabs, durable independent edits, external focus/conflict.
Run against the combined workspace API + frontend: python tests/studio-board-tabs-e2e.py
Optional CHROMIUM_PATH and STUDIO_SCREENSHOTS directory.
"""
import json, os, subprocess, tempfile, time, urllib.request
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
ROOT=Path(__file__).resolve().parents[1]
BASE='http://127.0.0.1:18768'
HEADERS={'X-Quiz-Workspace':'1','Content-Type':'application/json'}
def api(path, method='GET', data=None):
    req=urllib.request.Request(BASE+path,method=method,headers=HEADERS,
                               data=json.dumps(data).encode() if data is not None else None)
    with urllib.request.urlopen(req,timeout=10) as r: return json.load(r)
def make_pack(name):
    js="import {initial} from './web/model.js'; const p=initial(false); p.name=process.argv[1]; p.rounds[0].themes[0].questions[0].answer='Neutral answer'; console.log(JSON.stringify(p))"
    return json.loads(subprocess.check_output(['node','--input-type=module','-e',js,name],cwd=ROOT))
def create(name):
    return api('/api/workspace/drafts','POST',{'name':name,'current':make_pack(name),'media':[],'merge':None})
def detail(id):return api('/api/workspace/drafts/'+id)
def update(doc,answer):
    doc['current']['rounds'][0]['themes'][0]['questions'][0]['answer']=answer
    return api('/api/workspace/drafts/'+doc['id'],'PUT',{k:doc[k] for k in ('revision','name','current','media','merge')})
def context(doc,session):
    r=doc['current']['rounds'][0];t=r['themes'][0];q=t['questions'][0]
    return api('/api/workspace/context','PUT',{'session':session,'draftId':doc['id'],'roundId':r['id'],'themeId':t['id'],'questionId':q['id']})
def wait(fn):
    for _ in range(80):
        if fn():return
        time.sleep(.1)
    raise AssertionError('condition did not become true')
def tab(page,id):return page.locator(f'[data-action=select-pack][data-id="{id}"]')
def answer(doc):return doc['current']['rounds'][0]['themes'][0]['questions'][0]['answer']
with tempfile.TemporaryDirectory() as d:
    env={**os.environ,'DATA_DIR':d,'PORT':'18768','HOST':'127.0.0.1'}
    server=subprocess.Popen(['node','server.mjs'],cwd=ROOT,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
    try:
        for i in range(50):
            try:api('/api/workspace');break
            except OSError:time.sleep(.1)
        else:raise RuntimeError('server not ready')
        a,b=create('Neutral Alpha'),create('Neutral Beta')
        with sync_playwright() as pw:
            browser=pw.chromium.launch(**({'executable_path':os.environ['CHROMIUM_PATH']} if 'CHROMIUM_PATH' in os.environ else {}),headless=True,args=['--no-sandbox','--disable-dev-shm-usage'])
            browser_context=browser.new_context(viewport={'width':1440,'height':900});page=browser_context.new_page()
            errors=[];page.on('pageerror',lambda e:errors.append(str(e)))
            page.goto(BASE)
            page.locator(f'[data-action=reopen-pack][data-id="{a["id"]}"]').click()
            expect(tab(page,a['id'])).to_have_attribute('aria-selected','true')
            expect(tab(page,b['id'])).to_be_visible()
            page.locator('#correct-answer').fill('Alpha edited')
            expect(page.locator('#save-status')).to_have_text('Сохранено на NUC',timeout=15000)
            assert answer(detail(a['id']))=='Alpha edited'
            tab(page,b['id']).click()
            expect(page.locator('#correct-answer')).to_have_value('Neutral answer')
            page.locator('#correct-answer').fill('Beta edited')
            expect(page.locator('#save-status')).to_have_text('Сохранено на NUC',timeout=15000)
            tab(page,a['id']).click()
            expect(page.locator('#correct-answer')).to_have_value('Alpha edited')
            assert answer(detail(b['id']))=='Beta edited'
            # Close/reopen does not delete the persisted draft.
            page.locator(f'[data-action=close-pack][data-id="{b["id"]}"]').click()
            expect(tab(page,b['id'])).to_have_count(0)
            assert len(api('/api/workspace')['drafts'])==2
            page.locator('[data-action=open-pack-list]').click()
            page.locator(f'[data-action=reopen-pack][data-id="{b["id"]}"]').click()
            expect(tab(page,b['id'])).to_have_attribute('aria-selected','true')
            expect(page.locator('#correct-answer')).to_have_value('Beta edited')
            # Actual server context survives reload, targeted context follows only this session.
            session=page.evaluate("sessionStorage.getItem('si-studio-session-v1')")
            assert session
            wait(lambda:api('/api/workspace')['context'] and api('/api/workspace')['context']['draftId']==b['id'])
            page.reload()
            expect(tab(page,b['id'])).to_have_attribute('aria-selected','true')
            context(a,session)
            expect(tab(page,a['id'])).to_have_attribute('aria-selected','true',timeout=8000)
            context(b,'unrelated-session')
            page.wait_for_timeout(2500)
            expect(tab(page,a['id'])).to_have_attribute('aria-selected','true')
            update(detail(a['id']),'External edit')
            expect(page.locator('#correct-answer')).to_have_value('External edit',timeout=8000)
            # Delay poll while a focused field retains local text and server changed revision.
            page.locator('#correct-answer').focus()
            update(detail(a['id']),'Concurrent server answer')
            page.locator('#correct-answer').fill('Concurrent local answer')
            expect(page.locator('#workspace-conflict')).to_be_visible(timeout=8000)
            assert answer(detail(a['id']))=='Concurrent server answer'
            expect(page.locator('#correct-answer')).to_have_value('Concurrent local answer')
            # The newly committed copy must reopen even if its context PUT never
            # reaches the server (power loss/restart immediately after durable save).
            def hold_context(route):
                if route.request.method=='PUT':route.abort()
                else:route.continue_()
            page.route('**/api/workspace/context',hold_context)
            page.locator('[data-action=save-conflict-copy]').click()
            expect(page.locator('#workspace-conflict')).to_have_count(0)
            assert answer(detail(a['id']))=='Concurrent server answer'
            drafts=api('/api/workspace')['drafts']
            assert len(drafts)==3
            copied=next(d for d in drafts if d['id'] not in (a['id'],b['id']))
            expect(tab(page,copied['id'])).to_have_attribute('aria-selected','true')
            expect(page.locator('#save-status')).to_have_text('Сохранено на NUC')
            assert answer(detail(copied['id']))=='Concurrent local answer'
            assert api('/api/workspace')['context']['draftId']!=copied['id']
            server.terminate();server.wait(timeout=10)
            server=subprocess.Popen(['node','server.mjs'],cwd=ROOT,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
            for _ in range(50):
                try:api('/api/workspace');break
                except OSError:time.sleep(.1)
            else:raise RuntimeError('restart failed')
            page.reload()
            expect(tab(page,copied['id'])).to_have_attribute('aria-selected','true',timeout=8000)
            expect(page.locator('#correct-answer')).to_have_value('Concurrent local answer')
            assert set(d['id'] for d in api('/api/workspace')['drafts'])=={a['id'],b['id'],copied['id']}
            page.unroute('**/api/workspace/context',hold_context)
            # A second tab in the very same browser profile has an independent
            # session and can change the global last-context without stealing ours.
            other=page.context.new_page()
            other.goto(BASE)
            expect(tab(other,copied['id'])).to_have_attribute('aria-selected','true')
            assert other.evaluate("sessionStorage.getItem('si-studio-session-v1')")!=session
            tab(other,b['id']).click()
            expect(tab(other,b['id'])).to_have_attribute('aria-selected','true')
            wait(lambda:api('/api/workspace')['context']['draftId']==b['id'])
            page.reload()
            expect(tab(page,copied['id'])).to_have_attribute('aria-selected','true',timeout=8000)
            expect(page.locator('#correct-answer')).to_have_value('Concurrent local answer')
            other.close()
            # Explicit reveal and responsive layout, neutral authored content only.
            page.locator('[data-action=preview-question]').click()
            expect(page.locator('.studio-card-screen')).to_have_attribute('data-preview-mode','question')
            page.locator('[data-action=preview-answer]').click()
            expect(page.locator('.studio-card-screen')).to_have_attribute('data-preview-mode','answer')
            out=os.getenv('STUDIO_SCREENSHOTS')
            if out:
                Path(out).mkdir(parents=True,exist_ok=True)
                page.screenshot(path=str(Path(out)/'board-desktop.png'))
            page.set_viewport_size({'width':390,'height':844})
            page.locator('[data-action=preview-question]').click()
            assert page.evaluate('document.documentElement.scrollWidth <= innerWidth+1')
            if out:page.screenshot(path=str(Path(out)/'board-compact.png'),full_page=True)
            assert not errors,errors
            browser.close()
        print('Actual Chromium: independent commits, close/reopen, rapid restart with stale context, independent same-profile sessions, external reload, conflict copy, explicit reveal, compact viewport PASS')
    finally:
        server.terminate();server.wait(timeout=10)
