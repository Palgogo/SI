import os, subprocess, tempfile, time, urllib.request, json, zipfile, hashlib
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
root=Path(__file__).resolve().parents[1]
headers={'X-Quiz-Workspace':'1'}
with tempfile.TemporaryDirectory() as d:
 env={**os.environ,'DATA_DIR':d,'PORT':'18763','HOST':'127.0.0.1'}
 port='http://127.0.0.1:18763'
 def start():
  p=subprocess.Popen(['node','server.mjs'],cwd=root,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
  for _ in range(50):
   try:
    with urllib.request.urlopen(urllib.request.Request(port+'/api/state',headers=headers),timeout=.5):return p
   except:time.sleep(.1)
  raise RuntimeError(p.communicate(timeout=1))
 def stop(p):
  p.terminate();p.wait(timeout=5)
 def state():
  return json.load(urllib.request.urlopen(urllib.request.Request(port+'/api/state',headers=headers)))
 p=start()
 try:
  with sync_playwright() as pw:
   browser=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'),headless=True,args=['--no-sandbox','--disable-dev-shm-usage'])
   c=browser.new_context(viewport={'width':1440,'height':900},accept_downloads=True)
   page=c.new_page();errors=[];page.on('pageerror',lambda e: errors.append(str(e)))
   page.goto(port)
   expect(page.locator('[data-action="import"]')).to_be_visible(timeout=10000)
   page.locator('#import-file').set_input_files('/tmp/nuc-fixture.siq')
   # Import goes through a review screen; wait for its action if present.
   page.wait_for_timeout(600)
   print('UI after import:', page.locator('body').inner_text()[:1000])
   if not page.locator('#correct-answer').is_visible():
    buttons=page.get_by_role('button',name='Открыть в редакторе',exact=False)
    if buttons.count():buttons.first.click()
   expect(page.locator('#correct-answer')).to_be_visible(timeout=10000)
   expect(page.locator('#correct-answer')).to_have_value('Original answer')
   page.locator('#correct-answer').fill('Edited on NUC')
   expect(page.locator('#save-status')).to_have_text('Сохранено на NUC',timeout=20000)
   s=state();assert s['current']['rounds'][0]['themes'][0]['questions'][0]['answer']=='Edited on NUC'
   assert len(s['media'])==6 and len(list((Path(d)/'blobs').iterdir()))==3
   assert not errors,errors
   # Two simultaneous browser contexts: both start from the same revision.
   c2=browser.new_context(viewport={'width':1440,'height':900},accept_downloads=True)
   p2=c2.new_page();p2.goto(port)
   expect(p2.locator('[data-action="resume-pack"]')).to_be_visible();p2.locator('[data-action="resume-pack"]').click()
   expect(p2.locator('#correct-answer')).to_have_value('Edited on NUC')
   page.locator('#correct-answer').fill('Newest server answer')
   expect(page.locator('#save-status')).to_have_text('Сохранено на NUC')
   p2.locator('#correct-answer').fill('Stale edit must not overwrite')
   expect(p2.locator('#save-status')).to_have_text('Не сохранено')
   assert state()['current']['rounds'][0]['themes'][0]['questions'][0]['answer']=='Newest server answer'
   # Restart server and new browser (no browser persistence).
   c.close();c2.close();stop(p);p=start()
   c3=browser.new_context(viewport={'width':1440,'height':900},accept_downloads=True)
   p3=c3.new_page();p3.goto(port);p3.locator('[data-action="resume-pack"]').click()
   expect(p3.locator('#correct-answer')).to_have_value('Newest server answer')
   p3.wait_for_timeout(900);p3.screenshot(path='/tmp/nuc-editor.png')
   with p3.expect_download(timeout=10000) as dl:p3.locator('[data-action="export"]').click()
   dl.value.save_as('/tmp/nuc-roundtrip.siq')
   with zipfile.ZipFile('/tmp/nuc-fixture.siq') as a,zipfile.ZipFile('/tmp/nuc-roundtrip.siq') as b:
    for folder in ['Images/','Audio/','Video/']:
     ma=sorted(hashlib.sha256(a.read(n)).hexdigest() for n in a.namelist() if n.startswith(folder));mb=sorted(hashlib.sha256(b.read(n)).hexdigest() for n in b.namelist() if n.startswith(folder));assert ma==mb and len(ma)==2
    assert b'Newest server answer' in b.read('content.xml')
   p3.locator('[data-action="home"]').last.click()
   expect(p3.locator('[data-action="merge-packs"]')).to_be_visible(timeout=10000)
   p3.locator('[data-action="merge-packs"]').click()
   for side in ['0','1']:
    with p3.expect_file_chooser() as fc:p3.locator(f'[data-merge="load"][data-side="{side}"]').click()
    fc.value.set_files('/tmp/nuc-fixture.siq')
    expect(p3.locator(f'.merge-source').nth(int(side))).to_contain_text('Private QA test')
   expect(p3.locator('[data-merge="start"]')).to_be_enabled()
   p3.locator('[data-merge="start"]').click()
   p3.locator('[data-merge="copy"][data-side="0"][data-ri="0"]:not([data-ti])').click()
   expect(p3.locator('#merge-save-status')).to_have_text('Сборка сохранена на NUC',timeout=20000)
   c3.close();c4=browser.new_context(viewport={'width':1440,'height':900},accept_downloads=True)
   p4=c4.new_page();p4.goto(port);p4.locator('[data-action="merge-packs"]').click()
   expect(p4.locator('.merge-result')).to_be_visible()
   expect(p4.locator('.merge-source').first).to_contain_text('Private QA test')
   with p4.expect_download(timeout=10000) as dl:p4.locator('[data-merge="export"]').click()
   dl.value.save_as('/tmp/nuc-merge.siq')
   with zipfile.ZipFile('/tmp/nuc-merge.siq') as a:
    for folder in ['Images/','Audio/','Video/']: assert len([n for n in a.namelist() if n.startswith(folder)])==2
   assert state()['current']['rounds'][0]['themes'][0]['questions'][0]['answer']=='Newest server answer'
   print('PASS: independent browser contexts, media round trip, stale-write rejection, server restart, verified SIQ export, cross-browser pack merge + export')
   browser.close()
 finally:stop(p)
