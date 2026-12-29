"""Neutral actual Chromium regression: visible answer text, caption, AV media and private notes."""
import os,sys,time,json,zipfile,subprocess,tempfile,hashlib,socket,urllib.request,urllib.error,base64,wave
from pathlib import Path
from playwright.sync_api import sync_playwright,expect
import struct,zlib
from lxml import etree as E
ROOT=Path(sys.argv[1]).resolve();CLI=Path(sys.argv[2]).resolve()
CHROMIUM=os.environ.get('CHROMIUM_PATH','/tmp/chromium')
def png(color):
 def chunk(tag,raw):return struct.pack('>I',len(raw))+tag+raw+struct.pack('>I',zlib.crc32(tag+raw))
 return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',32,32,8,2,0,0,0))+chunk(b'IDAT',zlib.compress((b'\x00'+bytes(color)*32)*32))+chunk(b'IEND',b'')
NS='https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd'
def sha(value):return hashlib.sha256(value).hexdigest()
def wait_server(url):
 for _ in range(120):
  try:return urllib.request.urlopen(url,timeout=.5)
  except OSError:time.sleep(.1)
 raise RuntimeError('server not ready')
def opt(page,name):return page.locator(f'[data-action="{name}"]')
def ready(page):expect(page.locator('#save-status')).to_have_text('Сохранено на NUC',timeout=20000)
def set_file(page,source,name):
 page.locator('#import-file').set_input_files(str(source))
 expect(page.locator('.studio-pack-name')).to_contain_text(name,timeout=30000)
 ready(page)
NSMAP={'s':NS}
with tempfile.TemporaryDirectory() as tmp:
 d=Path(tmp); data=d/'data';target=d/'target.siq'
 for name,color in [('first.png',(220,30,30)),('second.png',(0,220,30))]:(d/name).write_bytes(png(color))
 with wave.open(str(d/'silent.wav'),'wb') as w:w.setparams((1,2,8000,0,'NONE','not compressed'));w.writeframes(b'\x00\x00'*8000)
 subprocess.run(['ffmpeg','-hide_banner','-loglevel','error','-f','lavfi','-i','color=c=blue:s=64x64:d=1:r=10','-c:v','libvpx-vp9','-an',str(d/'video.webm')],check=True)
 xml=f'<package xmlns="{NS}" name="Neutral" id="answer-test" version="5"><files></files><info><authors><author>Pack author</author></authors></info><rounds><round name="Round" type="standard"><themes><theme name="Theme"><questions><question type="simple" price="100"><info><authors><author>Question author</author></authors><sources><source>Original source</source></sources><comments>General metadata</comments><showmanComments>Original host note</showmanComments></info><params><param name="question" type="content"><item type="text">Neutral clue</item></param><param name="answerDuration">7</param></params><right><answer>Accepted answer</answer><answer>Alternative answer</answer></right><wrong><answer>Wrong answer</answer></wrong></question></questions></theme></themes></round></rounds></package>'
 with zipfile.ZipFile(target,'w') as z:z.writestr('content.xml',xml)
 original=sha(target.read_bytes())
 with socket.socket() as sock:sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
 addr=f'http://127.0.0.1:{port}'
 server=subprocess.Popen(['node','server.mjs'],cwd=ROOT,env={**os.environ,'DATA_DIR':str(data),'PORT':str(port),'HOST':'127.0.0.1','WORKSPACE_PREVIEW':'1'},stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
 def api(path):
  req=urllib.request.Request(addr+path,headers={'X-Quiz-Workspace':'1'})
  with urllib.request.urlopen(req,timeout=10) as res:return json.load(res)
 def catalog():return api('/api/workspace')['drafts']
 def doc(id):return api('/api/workspace/drafts/'+id)
 def cli(*args,error=False):
  r=subprocess.run([str(CLI),'ws','--url',addr,'--profile','answer-test',*map(str,args),'--json'],capture_output=True,text=True,timeout=60,env={**os.environ,'SIQ_WORKSPACE_PROFILE_DIR':str(d/'profiles')})
  assert (r.returncode!=0)==error,(r.returncode,args,r.stderr)
  return json.loads(r.stdout if not error else r.stderr)
 def question(doc):return doc['current']['rounds'][0]['themes'][0]['questions'][0]
 try:
  wait_server(addr).close()
  with sync_playwright() as pw:
   browser=pw.chromium.launch(executable_path=CHROMIUM,args=['--no-sandbox','--disable-dev-shm-usage'])
   p=browser.new_page(viewport={'width':1440,'height':900});errors=[];p.on('pageerror',lambda e:errors.append(str(e)));p.on('dialog',lambda a:a.accept());p.goto(addr);expect(opt(p,'workspace-migrate')).to_be_visible(timeout=15000);opt(p,'workspace-migrate').click();expect(p.locator('[data-workspace-retain]')).to_be_visible(timeout=15000)
   set_file(p,target,'Neutral');tid=catalog()[0]['id'];base=doc(tid);qid=question(base)['id']
   cli('p','set','--pack','Neutral','--round','Round','--theme','Theme','--question','price:100')
   cli('q','edit','--comment','Host private clarification');assert doc(tid)==base
   cli('q','edit','--comment','Host private clarification','--execute')
   rev=doc(tid)['revision']
   preview=cli('q','reveal-text','--text','Draft explanation','--duration','3')
   assert preview['dryRun'] and doc(tid)['revision']==rev
   added=cli('q','reveal-text','--text','Draft explanation','--duration','3','--execute')
   reveal=added['changes'][0]['stepId']
   cli('q','reveal-text','--step-id',question(base)['steps'][0]['id'],'--text','must reject','--execute',error=True)
   cli('q','reveal-text','--step-id',reveal,'--text','Visible explanation','--execute')
   cli('q','reveal-text','--text','stale','--revision',rev,'--execute',error=True)
   r=cli('m','insert','--role','answer','--file',d/'first.png','--caption','Visible image caption','--duration','5');assert r['dryRun'] and doc(tid)['revision']==base['revision']+3
   r=cli('m','insert','--role','answer','--file',d/'first.png','--caption','Visible image caption','--duration','5','--execute')
   step=r['changes'][0]['stepId']
   cli('m','replace','--role','answer','--step-id',step,'--file',d/'second.png','--execute')
   cli('m','insert','--role','answer','--file',d/'silent.wav','--execute')
   cli('m','insert','--role','answer','--file',d/'video.webm','--execute')
   final=doc(tid);q=question(final)
   assert q['answer']=='Accepted answer' and q['comment']=='Host private clarification' and q['source']=='Original source' and q['info']['authors']==['Question author']
   assert [s['type'] for s in q['steps']]==['text','answer','text','image','audio','video'],q['steps']
   assert q['steps'][3]['caption']=='Visible image caption' and q['steps'][3]['id']==step and q['steps'][3]['duration']==5
   expect(p.locator('#correct-answer')).to_have_value('Accepted answer',timeout=20000)
   expect(p.locator('[data-field=comment]')).to_have_value('Host private clarification',timeout=20000)
   def audience():
    panel=p.locator('[data-audience-preview]')
    opt(p,'audience-mode').filter(has_text='Ответ').click()
    expect(panel).to_contain_text('Visible explanation',timeout=20000)
    opt(p,'audience-next').click();expect(panel.locator('img')).to_be_visible();expect(panel.locator('figcaption')).to_have_text('Visible image caption');p.wait_for_function("() => document.querySelector('[data-audience-preview] img').naturalWidth===32")
    opt(p,'audience-next').click();expect(panel.locator('audio')).to_be_visible();p.wait_for_function("() => document.querySelector('[data-audience-preview] audio').readyState>=1")
    opt(p,'audience-next').click();expect(panel.locator('video')).to_be_visible();p.wait_for_function("() => document.querySelector('[data-audience-preview] video').readyState>=1")
    assert 'Host private clarification' not in panel.inner_text() and 'Accepted answer' not in panel.inner_text()
   audience()
   out=d/'export.siq';cli('export',tid,'--revision',final['revision'],'--output',out)
   with zipfile.ZipFile(out) as z:
    x=E.fromstring(z.read('content.xml'));E.XMLSchema(E.parse(str(ROOT/'web/../..'/'si-studio/docs/siq_5.xsd'))).assertValid(x)
    qe=x.find('.//s:question',NSMAP)
    assert qe.xpath('s:info/s:authors/s:author/text()',namespaces=NSMAP)==['Question author']
    assert qe.xpath('s:info/s:sources/s:source/text()',namespaces=NSMAP)==['Original source']
    assert qe.xpath('s:info/s:comments/text()',namespaces=NSMAP)==['General metadata']
    assert qe.xpath('s:info/s:showmanComments/text()',namespaces=NSMAP)==['Host private clarification']
    assert qe.xpath('s:right/s:answer/text()',namespaces=NSMAP)==['Accepted answer','Alternative answer']
    assert qe.xpath('s:wrong/s:answer/text()',namespaces=NSMAP)==['Wrong answer']
    items=qe.xpath('s:params/s:param[@name="answer"]/s:item',namespaces=NSMAP)
    assert [a.get('type') for a in items]==['text','image','text','audio','video']
    assert [items[0].text,items[2].text]==['Visible explanation','Visible image caption']
    assert items[1].get('waitForFinish')=='False' and items[2].get('waitForFinish')=='True'
    byfolder={'Images':d/'second.png','Audio':d/'silent.wav','Video':d/'video.webm'}
    for item in [items[1],items[3],items[4]]:
     folder={'image':'Images','audio':'Audio','video':'Video'}[item.get('type')];path=folder+'/'+item.text
     assert z.read(path)==byfolder[folder].read_bytes()
     manifest=x.xpath('s:files/s:file[@name=$name]/@hash',namespaces=NSMAP,name=path);assert manifest==[sha(z.read(path)).upper()],manifest
    assert json.loads(z.read('SIStudio-captions.json'))['captions']==[[{'index':3,'text':'Visible image caption'}]]
   print('PASS new CLI reveal insert/update dryrun, stale rejection, wrong-side refusal; answer image caption/time/replace, silent audio/video, accepted answers and private host/source/author metadata, actual browser and XSD/media hashes/manifest/caption sidecar',flush=True)
   p.locator('#import-file').set_input_files(str(out))
   for _ in range(120):
    if len(catalog())==2:break
    p.wait_for_timeout(100)
   assert len(catalog())==2
   new=doc(next(x['id'] for x in catalog() if x['id']!=tid));assert question(new)['answer']=='Accepted answer' and question(new)['comment']=='Host private clarification' and question(new)['steps'][3]['caption']=='Visible image caption'
   ready(p);audience();assert sha(target.read_bytes())==original and not errors,errors
   print('PASS real browser reimport, visible reveal and all original distinct metadata unchanged',flush=True)
   browser.close()
 finally:
  server.terminate();server.wait(timeout=10)
