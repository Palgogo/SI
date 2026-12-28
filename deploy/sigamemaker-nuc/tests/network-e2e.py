"""Actual Chromium HTTP + console regression tests (no private or protected assets)."""
import collections, hashlib, json, os, subprocess, tempfile, time, urllib.request, zipfile
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
ROOT=Path(__file__).resolve().parents[1]
HEADER={'X-Quiz-Workspace':'1'}
BASE='http://127.0.0.1:18765'
def read_state():
    drafts=json.load(urllib.request.urlopen(urllib.request.Request(BASE+'/api/workspace',headers=HEADER)))['drafts']
    assert len(drafts)==1,drafts
    return json.load(urllib.request.urlopen(urllib.request.Request(BASE+'/api/workspace/drafts/'+drafts[0]['id'],headers=HEADER)))
def launch_server(data):
    proc=subprocess.Popen(['node','server.mjs'],cwd=ROOT,env={**os.environ,'DATA_DIR':str(data),'PORT':'18765','HOST':'127.0.0.1'},stdout=subprocess.DEVNULL)
    for _ in range(60):
        try:
            urllib.request.urlopen(BASE+'/',timeout=.5).close()
            return proc
        except OSError:time.sleep(.1)
    proc.terminate();proc.wait()
    raise RuntimeError('Test HTTP server failed to start')
def stop(proc):
    if proc.poll() is None:proc.terminate();proc.wait(timeout=5)
class Observe:
    def __init__(self,page):
        self.api=collections.Counter();self.console=[];self.errors=[];self.failed=[];self.bad_http=[]
        def response(r):
            if r.url.startswith(BASE+'/api/'):
                endpoint=r.url[len(BASE):]
                if endpoint.startswith('/api/blob/'):endpoint='/api/blob/*'
                self.api[(r.request.method,endpoint,r.status)]+=1
            if r.status>=400:self.bad_http.append((r.request.method,r.url,r.status))
        page.on('response',response)
        page.on('console',lambda msg:self.console.append(msg.text) if msg.type=='error' else None)
        page.on('pageerror',lambda err:self.errors.append(str(err)))
        page.on('requestfailed',lambda req:self.failed.append((req.url,req.failure)))
    def clean(self):
        assert not self.bad_http,self.bad_http
        assert not self.console,self.console
        assert not self.errors,self.errors
        assert not self.failed,self.failed
    def count(self,method,endpoint,status=200):
        return self.api[(method,endpoint,status)]
def file_hashes(filename):
    with zipfile.ZipFile(filename) as z:
        return collections.Counter(hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist() if n.startswith(('Images/','Audio/','Video/')) and not n.endswith('/'))
def launch_page(browser):
    context=browser.new_context(viewport={'width':1440,'height':900},accept_downloads=True)
    page=context.new_page();monitor=Observe(page);page.goto(BASE)
    return context,page,monitor
def saved(page):
    expect(page.locator('#save-status')).to_have_text('Сохранено на NUC',timeout=180000)
def main():
    with tempfile.TemporaryDirectory() as temp:
        temp=Path(temp);large=temp/'large.siq';normal=temp/'normal.siq'
        subprocess.run(['node','tests/make-large-fixture.mjs',str(large)],cwd=ROOT,check=True)
        subprocess.run(['node','tests/make-fixture.mjs',str(normal)],cwd=ROOT,check=True)
        data=temp/'large-data';proc=launch_server(data)
        try:
            with sync_playwright() as pw:
                chromium_path=os.environ.get('CHROMIUM_PATH')
                kwargs={'executable_path':chromium_path} if chromium_path else {}
                browser=pw.chromium.launch(headless=True,args=['--no-sandbox','--disable-dev-shm-usage'],**kwargs)
                context,page,monitor=launch_page(browser)
                page.locator('#import-file').set_input_files(str(large));saved(page)
                state=read_state();assert len(state['media'])==550
                assert len(list((data/'blobs').iterdir()))==550
                monitor.clean()
                assert monitor.count('POST','/api/blobs/exists')==2,monitor.api
                assert monitor.count('PUT','/api/blob/*')==550,monitor.api
                assert monitor.count('GET','/api/blob/*')==0,monitor.api
                assert not any(m=='HEAD' for m,_,_ in monitor.api),monitor.api
                context.close();stop(proc);proc=launch_server(data)
                context,page,monitor=launch_page(browser)
                expect(page.locator('[data-action="resume-pack"], #save-status').first).to_be_visible(timeout=30000)
                if page.locator('[data-action="resume-pack"]').is_visible():page.locator('[data-action="resume-pack"]').click()
                saved(page);monitor.clean()
                assert monitor.count('GET','/api/blob/*')==550,monitor.api
                with page.expect_download(timeout=60000) as downloaded:page.locator('[data-action="export"]').click()
                out=temp/'large-export.siq';downloaded.value.save_as(str(out))
                assert file_hashes(large)==file_hashes(out)
                monitor.clean()
                print('PASS: 550 unique blobs, two batched probes, zero HEAD/4xx/5xx/page/console errors, no import echo-download, exact export after server restart.')
                context.close()
                # A failed import on a separate server state must not replace the previous
                # committed workspace. Its one 503 response is deliberately injected.
                stop(proc);data=temp/'failure-data';proc=launch_server(data)
                context,page,monitor=launch_page(browser)
                page.locator('#import-file').set_input_files(str(normal));saved(page)
                monitor.clean();before=read_state()
                page.locator('[data-action="home"]').last.click()
                page.on('dialog',lambda dialog:dialog.accept())
                rejected=[]
                def inject(route):
                    if route.request.method=='PUT' and not rejected:
                        rejected.append(route.request.url)
                        route.fulfill(status=503,content_type='application/json',body='{"error":"Injected test failure"}')
                    else:route.continue_()
                page.route('**/api/blob/*',inject)
                page.locator('#import-file').set_input_files(str(large))
                expect(page.locator('#dialog')).to_be_visible(timeout=60000)
                expect(page.locator('#dialog')).to_contain_text('Не удалось открыть пак')
                assert len(rejected)==1
                assert read_state()==before
                assert len(monitor.bad_http)==1 and monitor.bad_http[0][2]==503,monitor.bad_http
                assert not monitor.errors and not monitor.failed
                assert len(monitor.console)==1 and '503' in monitor.console[0],monitor.console
                print('PASS: one deliberate 503 is surfaced; prior committed pack and media index unchanged.')
                context.close();browser.close()
        finally:stop(proc)
if __name__=='__main__':main()
