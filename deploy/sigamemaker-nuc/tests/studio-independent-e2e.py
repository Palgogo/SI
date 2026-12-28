"""Independent neutral multi-draft browser/CLI acceptance; no user corpus in CI."""
import collections
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import time
import urllib.parse
import urllib.request
import uuid
import xml.etree.ElementTree as ET
import zipfile
import zlib
from playwright.sync_api import sync_playwright, expect

ROOT=Path(__file__).resolve().parents[1]
BASE='http://127.0.0.1:'+os.environ.get('STUDIO_QA_PORT','18772')
WS='/api/workspace'
HEADERS={'X-Quiz-Workspace':'1'}
CLI=os.environ.get('STUDIO_QA_CLI')
NS='https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd'
ET.register_namespace('',NS)

def element(parent,name,attrs=None,text=None):
    item=ET.SubElement(parent,'{'+NS+'}'+name,attrs or {})
    item.text=text
    return item

def local(node):return node.tag.rpartition('}')[2]
def one(node,name):return next(x for x in node if local(x)==name)

def png_bytes(rgb):
    def chunk(name,data):return struct.pack('!I',len(data))+name+data+struct.pack('!I',zlib.crc32(name+data))
    return (b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('!2I5B',8,8,8,2,0,0,0))
            +chunk(b'IDAT',zlib.compress((b'\x00'+bytes(rgb)*8)*8))+chunk(b'IEND',b''))

def make_packs(directory):
    seed=directory/'seed.siq'
    subprocess.run(['node','tests/make-fixture.mjs',str(seed)],cwd=ROOT,check=True)
    with zipfile.ZipFile(seed) as original:
        assets={name:original.read(name) for name in original.namelist() if name.startswith(('Images/','Audio/','Video/'))}
    first={k:next(name for name in assets if name.startswith(k+'/')).split('/',1)[1] for k in ('Images','Audio','Video')}
    def write(path,name,prices_by_round,color,unsupported=False):
        root=ET.Element('{'+NS+'}package',{'name':name,'version':'5','id':str(uuid.uuid4()),'language':'en-US','difficulty':'3'})
        element(element(element(root,'info'),'authors'),'author',text='Neutral author '+name)
        rounds=element(root,'rounds')
        for ri,rows in enumerate(prices_by_round):
            final=ri==len(prices_by_round)-1
            r=element(rounds,'round',{'name':f'{name} Round {ri+1}',**({'type':'final'} if final else {})})
            themes=element(r,'themes')
            for ti,prices in enumerate(rows):
                theme=element(themes,'theme',{'name':f'{name} Theme {ti+1}'})
                questions=element(theme,'questions')
                for qi,price in enumerate(prices):
                    q=element(questions,'question',{'price':str(price)})
                    element(element(element(q,'info'),'sources'),'source',text='Neutral source')
                    params=element(q,'params')
                    qp=element(params,'param',{'name':'question','type':'content'})
                    is_media=ri==ti==qi==0
                    if is_media:
                        ap=element(params,'param',{'name':'answer','type':'content'})
                        for kind,folder in [('image','Images'),('audio','Audio'),('video','Video')]:
                            for role in (qp,ap):element(role,'item',{'type':kind,'isRef':'True'},first[folder])
                    else:
                        element(qp,'item',text=f'{name}_PROMPT_{ri}_{ti}_{qi}')
                    if unsupported and is_media:element(qp,'item',{'type':'html','isRef':'True'},'opaque.html')
                    element(element(q,'right'),'answer',text=f'{name}_ANSWER_{ri}_{ti}_{qi}')
        with zipfile.ZipFile(path,'w',compression=zipfile.ZIP_DEFLATED) as z:
            z.writestr('content.xml',ET.tostring(root,encoding='utf-8',xml_declaration=True))
            z.writestr('[Content_Types].xml','<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="si/xml"/></Types>')
            selected={folder+'/'+name for folder,name in first.items()}
            for member,value in assets.items():
                if member in selected:z.writestr(member,png_bytes(color) if member.startswith('Images/') else value)
            if unsupported:z.writestr('Html/opaque.html','<script>window.__qa_opaque_executed=true</script>')
    a,b,bad,corrupt=(directory/name for name in ('a.siq','b.siq','unsupported.siq','corrupt.siq'))
    write(a,'QA_A',[[[100,250,700],[80,150]],[[40,90,120,240]],[[0],[0]]],(25,70,100))
    write(b,'QA_B',[[[77],[800,900,1234,1700]],[[0]]],(220,30,40))
    write(bad,'QA_HTML',[[[100]],[[0]]],(10,20,30),unsupported=True);corrupt.write_bytes(b'not a SIQ archive')
    return a,b,bad,corrupt

def request(path):
    with urllib.request.urlopen(urllib.request.Request(BASE+path,headers=HEADERS),timeout=5) as response:return json.load(response)
def catalog():return request(WS)
def draft(did):return request(WS+'/drafts/'+urllib.parse.quote(did,safe=''))
def wait(fn,timeout=30):
    end=time.monotonic()+timeout
    while time.monotonic()<end:
        try:
            value=fn()
            if value:return value
        except Exception:pass
        time.sleep(.15)
    raise AssertionError('condition timed out')
def saved(page):expect(page.locator('#save-status')).to_have_text('Сохранено на NUC',timeout=90000)
def current_tab(page):
    tab=page.locator('.studio-pack-tab[aria-selected="true"]');expect(tab).to_have_count(1)
    return tab.get_attribute('data-id')
def choose_pack(page,did):
    page.locator(f'[data-action="select-pack"][data-id="{did}"]').click(timeout=15000)
    expect(page.locator(f'.studio-pack-tab[aria-selected="true"][data-id="{did}"]')).to_be_visible(timeout=20000)
def choose_round(page,rid):
    page.locator(f'#app [data-action="select-round"][data-id="{rid}"]').click()
    expect(page.locator(f'#app .studio-round-tab[data-id="{rid}"][aria-current="true"]')).to_be_visible()
def assert_board(page,round_):
    cells=page.locator('#app .studio-board-pane [data-action="board-question"]')
    ids=[q['id'] for theme in round_['themes'] for q in theme['questions']]
    expect(cells).to_have_count(len(ids),timeout=20000)
    assert cells.evaluate_all("(nodes)=>nodes.map(n=>n.dataset.id)")==ids,'board order or cell identity differs'
    if round_['type']!='final':
        prices=[str(q['price']) for theme in round_['themes'] for q in theme['questions']]
        assert cells.evaluate_all("(nodes)=>nodes.map(n=>n.querySelector('span')?.textContent?.trim())")==prices,'board price grid differs'
    else:expect(page.locator('.studio-final-board')).to_be_visible()
def import_pack(page,path):
    trigger=page.locator('[data-action="import"]:visible').first
    if not trigger.count():
        page.locator('[data-action="open-pack-list"]').click()
        trigger=page.locator('[data-action="import"]:visible').first
    expect(trigger).to_be_visible(timeout=15000)
    with page.expect_file_chooser(timeout=15000) as chooser:trigger.click()
    chooser.value.set_files(str(path))
def select_question(page,qid):
    page.locator(f'#app .studio-board-pane [data-action="board-question"][data-id="{qid}"]').click()
    expect(page.locator(f'#app .studio-board-pane [data-action="board-question"][data-id="{qid}"][aria-current="true"]')).to_be_visible()
    expect(page.locator('#correct-answer')).to_be_visible()

def exact_referenced_media(path):
    folders={'image':'Images','audio':'Audio','video':'Video'}
    with zipfile.ZipFile(path) as z:
        names=collections.defaultdict(list)
        for name in z.namelist():names[urllib.parse.unquote(name.replace('\\','/'))].append(name)
        root=ET.fromstring(z.read('content.xml'));result=[]
        for r in one(root,'rounds'):
            for t in one(r,'themes'):
                for q in one(t,'questions'):
                    qresult=[]
                    for param in one(q,'params'):
                        if param.get('name') not in ('question','answer'):continue
                        for item in param:
                            kind=item.get('type','text')
                            if kind not in folders:continue
                            candidates=names[urllib.parse.unquote(folders[kind]+'/'+(item.text or ''))]
                            assert len(candidates)==1,'missing or ambiguous internal archive reference'
                            qresult.append((param.get('name'),kind,hashlib.sha256(z.read(candidates[0])).hexdigest()))
                    result.append(qresult)
        return result

class Observe:
    def __init__(self,page):
        self.errors=[];self.responses=[];self.failed=[];self.external=[];self.navigations=0
        page.on('pageerror',lambda e:self.errors.append(type(e).__name__))
        page.on('console',lambda msg:self.errors.append('console') if msg.type=='error' else None)
        page.on('response',lambda r:self.responses.append((r.request.method,r.status)) if r.status>=400 else None)
        page.on('requestfailed',lambda r:self.failed.append(r.failure))
        page.on('request',lambda r:self.external.append(1) if r.url.startswith(('http://','https://')) and not r.url.startswith(BASE+'/') else None)
        page.on('framenavigated',lambda frame:setattr(self,'navigations',self.navigations+1) if frame==page.main_frame else None)
    def clean(self):
        assert not self.errors,'unexpected JS/console errors'
        assert not self.responses,'unexpected HTTP failures'
        assert not self.external,'unexpected nonlocal browser request'
        assert not self.failed,'unexpected request failure'

def cli(*args,expected=0):
    assert CLI,'CLI binary required'
    r=subprocess.run([CLI,'workspace','--url',BASE,*map(str,args),'--json'],capture_output=True,timeout=30)
    assert r.returncode==expected,'unexpected CLI exit status'
    return json.loads(r.stdout if expected==0 else r.stderr)
def cli_plan(directory,payload):
    path=directory/'plan.json';path.write_text(json.dumps(payload));return path
def edit_plan(directory,did,revision,qid,answer):
    return cli_plan(directory,{'schema_version':1,'draft_id':did,'revision':revision,'operations':[{'op':'setQuestion','questionId':qid,'fields':{'answer':answer}}]})

def shot(page,name):
    directory=os.environ.get('STUDIO_QA_SCREENSHOTS')
    if directory:
        root=Path(directory);root.mkdir(parents=True,exist_ok=True)
        page.screenshot(path=str(root/(name+'.png')),animations='disabled')

def check_full_media_preview(page):
    # Actual browser playback of neutral silence/color clips; not codec probes.
    page.locator('[data-action="preview"]:visible').first.click()
    expect(page.locator('#dialog.studio-preview-dialog[open]')).to_be_visible(timeout=15000)
    counts=collections.Counter()
    for _ in range(24):
        area=page.locator('#dialog .demo-play-area')
        phase='answer' if 'ПРАВИЛЬНЫЙ ОТВЕТ' in area.locator('.screen-brand').inner_text() else 'question'
        for image in area.locator('img:visible').all():
            image.evaluate("(e)=>e.decode()")
            assert image.evaluate('(e)=>e.complete&&e.naturalWidth>0')
            counts[phase+':image']+=1
            if counts[phase+':image']==1:shot(page,'05-full-image-'+phase)
        for kind in ('audio','video'):
            for player in area.locator(kind+':visible').all():
                player.evaluate("(e)=>{e.muted=true;e.play().catch(()=>{});}")
                page.wait_for_function(
                    "(kind)=>[...document.querySelectorAll('#dialog .demo-play-area '+kind)].some(e=>e.readyState>=2&&e.currentTime>0)",
                    arg=kind,timeout=10000)
                counts[phase+':'+kind]+=1
                if kind=='video' and counts[phase+':video']==1:shot(page,'06-full-video-'+phase)
                player.evaluate('(e)=>e.pause()')
        next_button=page.locator('#dialog [data-preview-next]')
        if next_button.get_attribute('data-action')=='close-dialog':
            next_button.click();break
        next_button.click()
    else:raise AssertionError('media sequence did not finish')
    for phase in ('question','answer'):
        for kind in ('image','audio','video'):assert counts[phase+':'+kind]>=1,phase+' '+kind+' playback missing'
    print('PASS: actual neutral full preview media frames (question+answer): '+json.dumps(dict(counts)),flush=True)

def main():
    with tempfile.TemporaryDirectory(prefix='studio-independent-browser-') as name:
        directory=Path(name);a,b,unsupported,corrupt=make_packs(directory);data=directory/'data'
        env={**os.environ,'DATA_DIR':str(data),'PORT':BASE.rsplit(':',1)[1],'HOST':'127.0.0.1'}
        server=None
        def start():
            nonlocal server
            server=subprocess.Popen(['node','server.mjs'],cwd=ROOT,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            wait(lambda:catalog() is not None,15)
        def stop():
            if server and server.poll() is None:
                server.terminate()
                try:server.wait(timeout=5)
                except subprocess.TimeoutExpired:server.kill();server.wait()
        start()
        try:
            with sync_playwright() as pw:
                options={'executable_path':os.environ['CHROMIUM_PATH']} if 'CHROMIUM_PATH' in os.environ else {}
                browser=pw.chromium.launch(**options,headless=True,args=['--no-sandbox','--disable-dev-shm-usage'])
                context=browser.new_context(viewport={'width':1440,'height':900},accept_downloads=True)
                page=context.new_page();observed=Observe(page);page.goto(BASE)
                import_pack(page,a);expect(page.locator('.studio-pack-tab')).to_have_count(1,timeout=120000);saved(page)
                aid=current_tab(page);adoc=draft(aid);assert_board(page,adoc['current']['rounds'][0])
                media_q=adoc['current']['rounds'][0]['themes'][0]['questions'][0]
                select_question(page,media_q['id'])
                shot(page,'01-import-completed')
                page.locator('[data-action="preview-question"]').click();shot(page,'02-inline-media-question')
                page.locator('[data-action="preview-answer"]').click();shot(page,'03-inline-media-answer')
                check_full_media_preview(page)
                ar2=adoc['current']['rounds'][1];choose_round(page,ar2['id']);assert_board(page,ar2)
                aq=ar2['themes'][0]['questions'][2];select_question(page,aq['id'])
                assert page.locator('#correct-answer').input_value()==aq['answer']
                import_pack(page,b);expect(page.locator('.studio-pack-tab')).to_have_count(2,timeout=120000);saved(page)
                bid=current_tab(page);assert bid!=aid;bdoc=draft(bid);assert_board(page,bdoc['current']['rounds'][0])
                choose_round(page,bdoc['current']['rounds'][-1]['id']);assert_board(page,bdoc['current']['rounds'][-1])
                choose_pack(page,aid);shot(page,'04-package-and-round-tabs')
                expect(page.locator(f'#app .studio-round-tab[data-id="{ar2["id"]}"][aria-current="true"]')).to_be_visible()
                expect(page.locator(f'#app .studio-board-pane [data-action="board-question"][data-id="{aq["id"]}"][aria-current="true"]')).to_be_visible()
                page.locator('[data-action="preview-question"]').click();preview=page.locator('.studio-card-preview')
                expect(preview).to_be_visible();assert aq['answer'] not in preview.inner_text()
                page.locator('[data-action="preview-answer"]').click();expect(preview).to_contain_text(aq['answer'])
                page.locator('#correct-answer').fill('Browser independent edit');saved(page)
                assert draft(aid)['current']['rounds'][1]['themes'][0]['questions'][2]['answer']=='Browser independent edit'
                assert draft(bid)==bdoc;observed.clean()
                print('PASS: independent imports, varying price grid, final round, restored selection, private preview, independent edit',flush=True)
                page.locator(f'[data-action="close-pack"][data-id="{bid}"]').click();expect(page.locator('.studio-pack-tab')).to_have_count(1)
                assert draft(bid)==bdoc
                page.locator('[data-action="open-pack-list"]').click();page.locator(f'[data-action="reopen-pack"][data-id="{bid}"]').click()
                expect(page.locator('.studio-pack-tab')).to_have_count(2);choose_pack(page,aid)
                expect(page.locator(f'#app .studio-board-pane [data-action="board-question"][data-id="{aq["id"]}"][aria-current="true"]')).to_be_visible()
                page.set_viewport_size({'width':820,'height':640})
                expect(page.locator('.studio-pack-tab[aria-selected="true"]')).to_be_visible()
                page.locator(f'#app .studio-board-pane [data-action="board-question"][data-id="{aq["id"]}"]').scroll_into_view_if_needed()
                expect(page.locator(f'#app .studio-board-pane [data-action="board-question"][data-id="{aq["id"]}"]')).to_be_visible()
                shot(page,'07-compact-board')
                page.set_viewport_size({'width':1440,'height':900})
                print('PASS: close/reopen without deletion and compact viewport',flush=True)
                with page.expect_download(timeout=90000) as dl:page.locator('[data-action="export"]').click()
                exported=directory/'a-export.siq';dl.value.save_as(str(exported))
                assert exact_referenced_media(a)==exact_referenced_media(exported)
                print('PASS: exact question/answer media bytes after export',flush=True)
                every_before={d['id']:draft(d['id']) for d in catalog()['drafts']}
                for path in (unsupported,corrupt):
                    import_pack(page,path);issues=page.locator('#dialog[open] .import-problems')
                    expect(issues).to_be_visible(timeout=120000);assert issues.locator('li').count()>0
                    shot(page,'08-import-review' if path==unsupported else '09-corrupt-report')
                    assert not page.evaluate('Boolean(window.__qa_opaque_executed)')
                    assert every_before=={d['id']:draft(d['id']) for d in catalog()['drafts']}
                    page.locator('#dialog [data-action="close-dialog"]').first.click();expect(page.locator('#dialog')).not_to_be_visible()
                print('PASS: explicit unsupported/corrupt reports; existing drafts unchanged; no HTML execution',flush=True)
                if CLI:
                    choose_pack(page,aid);choose_round(page,ar2['id']);select_question(page,aq['id'])
                    wait(lambda:request(WS+'/context') and request(WS+'/context').get('questionId')==aq['id'])
                    ctx=cli('context')['context'];assert ctx['draftId']==aid and ctx['questionId']==aq['id']
                    old=draft(aid);plan=edit_plan(directory,aid,old['revision'],aq['id'],'CLI live update')
                    assert cli('apply','--plan',plan,'--dry-run')['ok'] and draft(aid)==old
                    navs=observed.navigations
                    committed=cli('apply','--plan',plan,'--execute');assert committed['ok']
                    committed_revision=draft(aid)['revision']
                    expect(page.locator('#correct-answer')).to_have_value('CLI live update',timeout=20000);assert observed.navigations==navs
                    page.locator('#correct-answer').fill('Browser after CLI');saved(page)
                    inspected=cli('inspect',aid)
                    assert inspected['current']['rounds'][1]['themes'][0]['questions'][2]['answer']=='Browser after CLI'
                    old_stale=directory/'stale.json';old_stale.write_text(json.dumps({'schema_version':1,'draft_id':aid,'revision':old['revision'],'operations':[{'op':'setQuestion','questionId':aq['id'],'fields':{'answer':'stale'}}]}))
                    stale=cli('apply','--plan',old_stale,'--execute',expected=1);assert stale['error']['code']=='revision_conflict'
                    print('PASS: actual CLI context/dry-run/commit, no reload, browser-to-CLI edit, stale revision rejection',flush=True)
                    other=ar2['themes'][0]['questions'][1]
                    focused=cli('focus','--session',ctx['session'],aid,'--round-id',ar2['id'],'--theme-id',ar2['themes'][0]['id'],'--question-id',other['id'])
                    assert focused['ok']
                    expect(page.locator('#workspace-notice')).to_contain_text('запрошен переход',timeout=20000)
                    expect(page.locator('#correct-answer')).to_have_value('Browser after CLI')
                    # Remote focus must not tear away an actively edited field.
                    # Complete the local editing interaction, then expect navigation.
                    page.locator('#correct-answer').blur()
                    expect(page.locator(f'#app .studio-board-pane [data-action="board-question"][data-id="{other["id"]}"][aria-current="true"]')).to_be_visible(timeout=20000)
                    select_question(page,aq['id'])
                    now=draft(aid)
                    history=cli('history',aid);assert any(x['revision']==committed_revision for x in history['history'])
                    preview_restore=cli('restore',aid,'--revision',now['revision'],'--restore-revision',committed_revision,'--dry-run')
                    assert preview_restore['ok'] and draft(aid)==now
                    restore=cli('restore',aid,'--revision',now['revision'],'--restore-revision',committed_revision,'--execute')
                    assert restore['ok'] and draft(aid)['revision']==now['revision']+1
                    expect(page.locator('#correct-answer')).to_have_value('CLI live update',timeout=20000)
                    assert observed.navigations==navs
                    print('PASS: actual CLI focus and history/restore update live browser, revision remains monotonic',flush=True)
                    before_offline=draft(aid);context.set_offline(True)
                    page.locator('#correct-answer').fill('Local offline edit')
                    page.wait_for_timeout(2000)
                    assert cli('apply','--plan',edit_plan(directory,aid,before_offline['revision'],aq['id'],'Remote concurrent edit'),'--execute')['ok']
                    context.set_offline(False)
                    expect(page.locator('#workspace-notice')).to_contain_text('Изменения пока не сохранены',timeout=20000)
                    expect(page.locator('#correct-answer')).to_have_value('Local offline edit')
                    assert draft(aid)['current']['rounds'][1]['themes'][0]['questions'][2]['answer']=='Remote concurrent edit'
                    page.locator('#correct-answer').blur()
                    expect(page.locator('#workspace-conflict')).to_be_visible(timeout=20000)
                    shot(page,'10-conflict-reconnect')
                    expect(page.locator('#correct-answer')).to_have_value('Local offline edit')
                    assert draft(aid)['current']['rounds'][1]['themes'][0]['questions'][2]['answer']=='Remote concurrent edit'
                    print('PASS: disconnected dirty client retained local edit; explicit conflict after reconnect',flush=True)
                    if page.locator('[data-action="save-conflict-copy"]:visible').count():
                        old_ids={d['id'] for d in catalog()['drafts']}
                        page.locator('[data-action="save-conflict-copy"]').click()
                        new_id=wait(lambda:next(iter({d['id'] for d in catalog()['drafts']}-old_ids),None),30)
                        assert draft(new_id)['current']['rounds'][1]['themes'][0]['questions'][2]['answer']=='Local offline edit'
                        expect(page.locator(f'.studio-pack-tab[aria-selected="true"][data-id="{new_id}"]')).to_be_visible(timeout=20000)
                        saved(page)
                        print('PASS: conflict copy preserves local and committed remote revisions',flush=True)
                    elif page.locator('[data-action="reload-remote"]:visible').count():
                        page.locator('[data-action="reload-remote"]').click()
                    else:raise AssertionError('no conflict recovery control')
                else:
                    assert os.environ.get('STUDIO_QA_REQUIRE_CLI')!='1','actual CLI binary required'
                    print('BLOCKED: actual CLI binary not supplied; CLI checks not run',flush=True)
                ids={d['id'] for d in catalog()['drafts']};open_ids=set(page.locator('.studio-pack-tab').evaluate_all('(nodes)=>nodes.map(n=>n.dataset.id)'));active_id=current_tab(page)
                stop();start();page.reload(wait_until='domcontentloaded');expect(page.locator('.studio-pack-tab')).to_have_count(len(open_ids),timeout=20000)
                assert set(page.locator('.studio-pack-tab').evaluate_all('(nodes)=>nodes.map(n=>n.dataset.id)'))==open_ids
                expect(page.locator(f'.studio-pack-tab[aria-selected="true"][data-id="{active_id}"]')).to_be_visible(timeout=20000)
                assert {d['id'] for d in catalog()['drafts']}==ids
                print('PASS: server restart preserves workspace and browser open tabs',flush=True)
                context.close();browser.close()
        finally:stop()

if __name__=='__main__':main()
