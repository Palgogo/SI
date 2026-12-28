import os, subprocess, tempfile, time, urllib.request, json, zipfile, hashlib
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
root=Path(__file__).resolve().parents[1]
class Observe:
 def __init__(self,page):
  self.http=[];self.console=[];self.errors=[];self.failed=[];self.api=[]
  def response(r):
   if '/api/' in r.url:self.api.append((r.request.method,r.url,r.status))
   if r.status>=400:self.http.append((r.request.method,r.url,r.status))
  page.on('response',response)
  page.on('console',lambda msg:self.console.append(msg.text) if msg.type=='error' else None)
  page.on('pageerror',lambda e:self.errors.append(str(e)))
  page.on('requestfailed',lambda r:self.failed.append((r.url,r.failure)))
 def clean(self,conflict=False):
  if conflict:
   assert len(self.http)==1 and self.http[0][0]=='PUT' and '/api/workspace/drafts/' in self.http[0][1] and self.http[0][2]==409,self.http
   assert len(self.console)==1 and '409' in self.console[0],self.console
  else:
   assert not self.http,self.http
   assert not self.console,self.console
  assert not self.errors,self.errors
  assert not self.failed,self.failed
 def count(self,method,endpoint,status=200):
  return len([1 for m,u,s in self.api if m==method and endpoint in u and s==status])

headers={'X-Quiz-Workspace':'1'}
with tempfile.TemporaryDirectory() as d:
 fixture=Path(d)/'nuc-fixture.siq';out=Path(d)/'nuc-roundtrip.siq';merged=Path(d)/'nuc-merge.siq';data_dir=Path(d)/'data'
 subprocess.run(['node','tests/make-fixture.mjs',str(fixture)],cwd=root,check=True)
 env={**os.environ,'DATA_DIR':str(data_dir),'PORT':'18763','HOST':'127.0.0.1'}
 port='http://127.0.0.1:18763'
 def start():
  p=subprocess.Popen(['node','server.mjs'],cwd=root,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
  for _ in range(50):
   try:
    with urllib.request.urlopen(port+'/',timeout=.5):return p
   except:time.sleep(.1)
  raise RuntimeError(p.communicate(timeout=1))
 def stop(p):
  p.terminate();p.wait(timeout=5)
 def api(path):
  return json.load(urllib.request.urlopen(urllib.request.Request(port+path,headers=headers)))
 def state():
  drafts=api('/api/workspace')['drafts'];assert len(drafts)==1,drafts
  return api('/api/workspace/drafts/'+drafts[0]['id'])
 def resume(page):
  expect(page.locator('[data-action="resume-pack"], #correct-answer').first).to_be_visible(timeout=25000)
  if page.locator('[data-action="resume-pack"]').is_visible():page.locator('[data-action="resume-pack"]').click()
  expect(page.locator('#correct-answer')).to_be_visible(timeout=20000)
 p=start()
 try:
  with sync_playwright() as pw:
   browser=pw.chromium.launch(**({'executable_path':os.environ['CHROMIUM_PATH']} if 'CHROMIUM_PATH' in os.environ else {}),headless=True,args=['--no-sandbox','--disable-dev-shm-usage'])
   c=browser.new_context(viewport={'width':1440,'height':900},accept_downloads=True)
   page=c.new_page();monitor=Observe(page)
   page.goto(port)
   expect(page.locator('[data-action="import"]')).to_be_visible(timeout=10000)
   page.locator('#import-file').set_input_files(str(fixture))
   expect(page.locator('#correct-answer')).to_be_visible(timeout=10000)
   expect(page.locator('#correct-answer')).to_have_value('Original answer')
   page.locator('#correct-answer').fill('Edited on NUC')
   expect(page.locator('#save-status')).to_have_text('Сохранено на NUC',timeout=20000)
   s=state();assert s['current']['rounds'][0]['themes'][0]['questions'][0]['answer']=='Edited on NUC'
   assert len(s['media'])==6 and len(list((data_dir/'blobs').iterdir()))==3
   monitor.clean()
   assert monitor.count('POST','/api/blobs/exists')==1 and monitor.count('PUT','/api/blob/')==3 and monitor.count('GET','/api/blob/')==0,monitor.api
   assert not any(m=='HEAD' for m,_,_ in monitor.api)
   # Two simultaneous browser contexts: both start from the same revision.
   c2=browser.new_context(viewport={'width':1440,'height':900},accept_downloads=True)
   p2=c2.new_page();monitor2=Observe(p2);p2.goto(port)
   resume(p2)
   expect(p2.locator('#correct-answer')).to_have_value('Edited on NUC');monitor2.clean();assert monitor2.count('GET','/api/blob/')==3,monitor2.api
   # Hold only context 2's revision polling to model an offline/stale client.
   old_list=api('/api/workspace')
   def freeze_poll(route):
    if route.request.method=='GET':route.fulfill(status=200,content_type='application/json',body=json.dumps(old_list))
    else:route.continue_()
   p2.route('**/api/workspace',freeze_poll)
   page.locator('#correct-answer').fill('Newest server answer')
   expect(page.locator('#save-status')).to_have_text('Сохранено на NUC')
   p2.locator('#correct-answer').fill('Stale edit must not overwrite')
   expect(p2.locator('#save-status')).to_have_text('Конфликт изменений')
   expect(p2.locator('#correct-answer')).to_have_value('Stale edit must not overwrite')
   assert state()['current']['rounds'][0]['themes'][0]['questions'][0]['answer']=='Newest server answer'
   monitor.clean();monitor2.clean(conflict=True)
   # Restart server and new browser (no browser persistence).
   c.close();c2.close();stop(p);p=start()
   c3=browser.new_context(viewport={'width':1440,'height':900},accept_downloads=True)
   p3=c3.new_page();monitor3=Observe(p3);p3.goto(port);resume(p3)
   expect(p3.locator('#correct-answer')).to_have_value('Newest server answer')
   monitor3.clean();assert monitor3.count('GET','/api/blob/')==3,monitor3.api
   with p3.expect_download(timeout=10000) as dl:p3.locator('[data-action="export"]').click()
   dl.value.save_as(str(out))
   with zipfile.ZipFile(str(fixture)) as a,zipfile.ZipFile(str(out)) as b:
    for folder in ['Images/','Audio/','Video/']:
     ma=sorted(hashlib.sha256(a.read(n)).hexdigest() for n in a.namelist() if n.startswith(folder));mb=sorted(hashlib.sha256(b.read(n)).hexdigest() for n in b.namelist() if n.startswith(folder));assert ma==mb and len(ma)==2
    assert b'Newest server answer' in b.read('content.xml')
   p3.locator('[data-action="home"]').last.click()
   expect(p3.locator('[data-action="merge-packs"]')).to_be_visible(timeout=10000)
   p3.locator('[data-action="merge-packs"]').click()
   for side in ['0','1']:
    with p3.expect_file_chooser() as fc:p3.locator(f'[data-merge="load"][data-side="{side}"]').click()
    fc.value.set_files(str(fixture))
    expect(p3.locator(f'.merge-source').nth(int(side))).to_contain_text('Private QA test')
   expect(p3.locator('[data-merge="start"]')).to_be_enabled()
   p3.locator('[data-merge="start"]').click()
   p3.locator('[data-merge="copy"][data-side="0"][data-ri="0"]:not([data-ti])').click()
   expect(p3.locator('#merge-save-status')).to_have_text('Сборка сохранена на NUC',timeout=20000)
   monitor3.clean();c3.close();c4=browser.new_context(viewport={'width':1440,'height':900},accept_downloads=True)
   p4=c4.new_page();monitor4=Observe(p4);p4.goto(port)
   if not p4.locator('[data-action="merge-packs"]').is_visible():
    resume(p4);p4.locator('[data-action="home"]').last.click()
   before_merge_gets=monitor4.count('GET','/api/blob/')
   p4.locator('[data-action="merge-packs"]').click()
   expect(p4.locator('.merge-result')).to_be_visible()
   expect(p4.locator('.merge-source').first).to_contain_text('Private QA test')
   with p4.expect_download(timeout=10000) as dl:p4.locator('[data-merge="export"]').click()
   dl.value.save_as(str(merged))
   with zipfile.ZipFile(str(merged)) as a:
    for folder in ['Images/','Audio/','Video/']: assert len([n for n in a.namelist() if n.startswith(folder)])==2
   assert state()['current']['rounds'][0]['themes'][0]['questions'][0]['answer']=='Newest server answer'
   monitor4.clean();assert monitor4.count('GET','/api/blob/')==before_merge_gets+3,monitor4.api
   print('PASS: real browser: photo/video/audio, zero unexpected HTTP and console errors, dedup, stale 409, server restart, exact SIQ export, cross-browser merge and export.')
   browser.close()
 finally:stop(p)
