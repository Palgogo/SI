#!/usr/bin/env python3
"""Exercise the actual local static app in Chromium (no service, no mocks)."""
from pathlib import Path
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread
import json
import sys
from playwright.sync_api import sync_playwright, expect

ROOT=Path(__file__).resolve().parents[1]
OUT=Path(sys.argv[1]).resolve();OUT.mkdir(parents=True,exist_ok=True)
FIX=ROOT/'tmp/fixtures'
server=ThreadingHTTPServer(('127.0.0.1',0),partial(SimpleHTTPRequestHandler,directory=str(ROOT/'dist')))
Thread(target=server.serve_forever,daemon=True).start()
origin=f'http://127.0.0.1:{server.server_port}'
external=[];page_errors=[]

def check_score(page,name,score):
    card=page.locator('.score-card').filter(has=page.get_by_text(name,exact=True))
    expect(card.locator('.score-value')).to_have_text(str(score))

def screen(page,name):
    expect(page.locator('#audience')).to_have_attribute('data-screen',name)

def host_layout(page):
    # The embedded board must remain inside its visual card, not overflow
    # beneath the heading/footer as an earlier screenshot did.
    assert page.evaluate("""() => {
      const card = document.querySelector('.preview').getBoundingClientRect();
      const board = document.querySelector('.preview .audience').getBoundingClientRect();
      return board.left >= card.left && board.right <= card.right
        && board.top >= card.top && board.bottom <= card.bottom
        && document.documentElement.scrollWidth <= innerWidth + 1;
    }"""), 'host public preview overflows its card or viewport'


def shot(page,name):
    page.screenshot(path=str(OUT/f'{name}.png'),full_page=False,animations='disabled')

try:
    with sync_playwright() as p:
        browser=p.chromium.launch()
        context=browser.new_context(viewport={'width':1440,'height':900},device_scale_factor=1)
        context.route('**/*',lambda route:route.continue_() if route.request.url.startswith(origin+'/') else (external.append(route.request.url),route.abort()))
        context.add_init_script('''
          // Observe the REAL cross-window DTO transport without changing it.
          window.__sent_public = [];
          const original = BroadcastChannel.prototype.postMessage;
          BroadcastChannel.prototype.postMessage = function(value) {
            window.__sent_public.push(structuredClone(value));
            return original.call(this,value);
          };
        ''')
        host=context.new_page();host.on('pageerror',lambda e:page_errors.append(str(e)))
        response=host.goto(origin+'/');assert response.ok
        expect(host.locator('#status')).to_contain_text('Ready · choose a text SIQ')
        expect(host.locator('#pack')).to_be_enabled()
        shot(host,'01-local-start')
        with context.expect_page() as popup_info:
            host.get_by_role('button',name='Open player board').click()
        board=popup_info.value;board.on('pageerror',lambda e:page_errors.append(str(e)))
        board.wait_for_load_state('domcontentloaded');board.set_viewport_size({'width':1280,'height':720})
        expect(board.locator('#audience')).to_contain_text('Waiting for')
        assert board.evaluate('window.opener === null'), 'player board has access to host opener'
        assert board.locator('button,input').count()==0
        for name,expected in [('broken.siq','Cannot load SIQ'),('oversized.siq','up to 8 MiB'),('final-round.siq','final and alternative rounds'),('special.siq','special questions'),('media.siq','text-only'),('multi.siq','multi-item')]:
            host.locator('#pack').set_input_files(str(FIX/name));expect(host.locator('#status')).to_contain_text(expected)
            expect(board.locator('#audience')).to_contain_text('Waiting for')
        shot(host,'02-unsupported-file')
        host.locator('#pack').set_input_files(str(FIX/'host-text.siq'));expect(host.locator('#status')).to_have_text('Ready · local game only')
        screen(board,'table');expect(board.get_by_text('Math',exact=True)).to_be_visible();expect(board.get_by_text('Science',exact=True)).to_be_visible();assert board.get_by_text('56',exact=True).count()==0
        host_layout(host);shot(host,'03-table-host');shot(board,'03-table-public')
        # Explicit manual selection rather than deterministic NEXT.
        host.get_by_role('button',name='Choose Math 200').click();screen(board,'question')
        expect(host.locator('.expected')).to_contain_text('56');expect(board.locator('.board-text')).to_have_text('What is 7 times 8?');assert board.get_by_text('56',exact=True).count()==0
        public=host.evaluate('window.__sent_public.filter(x=>x.kind==="snapshot"&&x.snapshot!==null)')
        assert public and all('expectedAnswer' not in x['snapshot'] and 'rightAnswers' not in json.dumps(x) for x in public)
        assert '56' not in json.dumps(public[-1]),'raw grading answer leaked into public DTO'
        host_layout(host);shot(host,'04-private-answer-host');shot(board,'04-question-public')
        host.set_viewport_size({'width':820,'height':900});host_layout(host);shot(host,'04-private-answer-host-820');host.set_viewport_size({'width':1440,'height':900})
        board.set_viewport_size({'width':820,'height':640});expect(board.locator('.board-text')).to_be_visible();shot(board,'04-question-public-820')
        assert board.evaluate('document.documentElement.scrollWidth <= innerWidth+1')
        board.set_viewport_size({'width':1280,'height':720})
        host.get_by_role('button',name='Correct Alice',exact=True).click();screen(board,'reveal');expect(board.locator('.board-text')).to_have_text('56');check_score(board,'Alice',200);check_score(board,'Bob',0);shot(board,'05-answer-public')
        host.get_by_role('button',name='Return to table').click();screen(board,'table');expect(host.get_by_role('button',name='Choose Math 200')).to_be_disabled()
        host.get_by_role('button',name='Choose Science 100').click();screen(board,'question');expect(host.locator('.expected')).to_contain_text('Mercury');assert board.get_by_text('Mercury',exact=True).count()==0
        host.get_by_role('button',name='Incorrect Bob',exact=True).click();screen(board,'reveal');check_score(board,'Bob',-100)
        # The next available cell opens in one NEXT, preserving native workflow.
        host.get_by_role('button',name='NEXT',exact=True).click();screen(board,'question');expect(board.locator('.board-text')).to_have_text('What is 2 plus 2?')
        host.get_by_role('button',name='NEXT',exact=True).click();screen(board,'reveal');check_score(board,'Alice',200)
        host.get_by_role('button',name='NEXT',exact=True).click();screen(board,'question');expect(board.locator('.board-text')).to_have_text('Как по-польски «спасибо»?');expect(host.locator('.expected')).to_contain_text('Dziękuję');assert board.get_by_text('Dziękuję',exact=True).count()==0
        host.get_by_role('button',name='Correct Alice',exact=True).click();screen(board,'reveal');check_score(board,'Alice',500);check_score(board,'Bob',-100);expect(board.locator('.board-text')).to_have_text('Dziękuję');shot(board,'06-unicode-answer-public')
        host.get_by_role('button',name='NEXT',exact=True).click();screen(board,'finished');expect(board.locator('.board-text')).to_have_text('Final scores');check_score(board,'Alice',500);check_score(board,'Bob',-100);assert host.locator('.expected').count()==0;assert host.get_by_role('button',name='NEXT',exact=True).count()==0;shot(host,'07-finished-host');shot(board,'07-finished-public')
        # Invalid file must not discard the current game. New legitimate load
        # replaces it and resets revision without older public messages winning.
        host.locator('#pack').set_input_files(str(FIX/'broken.siq'));expect(host.locator('#status')).to_contain_text('Cannot load SIQ');screen(board,'finished')
        host.locator('#pack').set_input_files(str(FIX/'escaped.siq'));screen(board,'table')
        host.get_by_role('button',name='Choose Math 100').click();screen(board,'question');expect(board.locator('.board-text')).to_have_text('<img src=x onerror=alert(1)>');assert board.locator('img').count()==0
        # Exercise the production WASM API directly in the real browser: raw
        # test trace export is absent, invalid/stale actions fail atomically.
        result=host.evaluate('''async()=>{
          const m=await import('./pkg/si_wasm.js');await m.default();
          const bytes=new Uint8Array(await (await fetch('./demo.siq')).arrayBuffer());
          const g=new m.WebHost(bytes,'["Alice","Bob"]');
          const initial=g.audience_snapshot();let invalid=false,stale=false,duplicate=false;
          try {g.choose(0,0,9,0)} catch(e){invalid=true}
          const unchanged=initial===g.audience_snapshot();g.choose(0,0,0,1);
          try {g.next(0)} catch(e){stale=true}
          g.judge(1,0,true);try {g.judge(2,0,true)} catch(e){duplicate=true}
          const score=JSON.parse(g.audience_snapshot()).players[0].score;g.free();
          return {invalid,unchanged,stale,duplicate,score,traceExport:typeof m.fixture_traces};
        }''')
        assert result=={'invalid':True,'unchanged':True,'stale':True,'duplicate':True,'score':'200','traceExport':'undefined'},result
        assert not external,external
        assert not page_errors,page_errors
        (OUT/'evidence.json').write_text(json.dumps({'actual_chromium':browser.version,'local_origin':origin,'game_completed':True,'score':['500','-100'],'invalid_and_stale':result,'external_requests':external,'page_errors':page_errors},indent=2)+'\n')
        print('Actual local browser E2E passed:',browser.version,result)
        context.close();browser.close()
finally:
    server.shutdown();server.server_close()
