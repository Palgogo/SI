#!/usr/bin/env python3
"""Neutral actual Maker no-edit export -> C#/Rust callback parity gate."""
import argparse, hashlib, json, os, socket, struct, subprocess, tempfile, time, urllib.request, zipfile, zlib
from pathlib import Path

NS = 'https://github.com/VladimirKhil/SI/blob/master/assets/siq_5.xsd'
XML = f'''<package xmlns="{NS}" name="Neutral playback" id="neutral-playback" version="5" date="2001-02-03"><info><authors><author>Example</author></authors><showmanComments>Neutral presenter note</showmanComments><extension>Neutral extension</extension></info><rounds><round name="A" type="standard"><themes><theme name="T"><questions><question price="100" type="simple"><params><param name="question" type="content"><item type="text" waitForFinish="True" duration="00:00:02">Neutral Q</item><item type="image" isRef="True" waitForFinish="False" duration="00:00:03" placement="screen">question.png</item></param><param name="answerDuration">7</param><param name="answer" type="content"><item type="image" isRef="True" waitForFinish="True" duration="00:00:04">answer.png</item></param></params><right><answer>Primary</answer><answer>Alternative line one\nAlternative line two</answer><answer>  leading and trailing  </answer></right><wrong><answer>Wrong line one\nWrong line two</answer></wrong></question></questions></theme></themes></round></rounds></package>'''

def sha(data): return hashlib.sha256(data).hexdigest()

def png(rgb):
    def chunk(kind, data):
        return struct.pack('!I', len(data)) + kind + data + struct.pack('!I', zlib.crc32(kind + data))
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('!IIBBBBB', 8, 8, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress((b'\0' + bytes(rgb)*8)*8)) + chunk(b'IEND', b'')

def export(maker, output):
    from lxml import etree
    from playwright.sync_api import sync_playwright, expect
    schema = etree.XMLSchema(etree.parse(str(maker / 'si-studio/docs/siq_5.xsd')))
    schema.assertValid(etree.fromstring(XML.encode()))
    output.mkdir(parents=True, exist_ok=True)
    source = output / 'original.siq'; target = output / 'roundtrip.siq'
    with zipfile.ZipFile(source, 'w') as archive:
        archive.writestr('content.xml', XML)
        archive.writestr('Images/question.png', png([30, 180, 90]))
        archive.writestr('Images/answer.png', png([160, 70, 200]))
    before = sha(source.read_bytes())
    with tempfile.TemporaryDirectory() as data:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0)); port = sock.getsockname()[1]
        address = f'http://127.0.0.1:{port}'
        process = subprocess.Popen(['node', 'server.mjs'], cwd=maker / 'self-hosted', env={**os.environ,'DATA_DIR':data,'PORT':str(port),'HOST':'127.0.0.1'})
        try:
            for i in range(100):
                try: urllib.request.urlopen(address, timeout=.5).close(); break
                except OSError: time.sleep(.1)
            else: raise RuntimeError('Maker server did not start')
            with sync_playwright() as pw:
                options = {'args':['--no-sandbox','--disable-dev-shm-usage']}
                if os.environ.get('CHROMIUM_PATH'): options['executable_path'] = os.environ['CHROMIUM_PATH']
                browser = pw.chromium.launch(**options); page = browser.new_page(accept_downloads=True)
                errors=[]; page.on('pageerror', lambda error: errors.append(str(error)))
                page.goto(address); expect(page.locator('[data-action="import"]')).to_be_visible(timeout=10000)
                page.locator('#import-file').set_input_files(str(source)); expect(page.locator('#correct-answer')).to_have_value('Primary', timeout=20000)
                with page.expect_download() as downloaded: page.locator('[data-action="export"]').click()
                downloaded.value.save_as(target); browser.close(); assert not errors, errors
        finally: process.terminate(); process.wait(timeout=5)
    assert sha(source.read_bytes()) == before
    for pack in (source, target):
        with zipfile.ZipFile(pack) as archive:
            assert archive.testzip() is None
            schema.assertValid(etree.fromstring(archive.read('content.xml')))
    print('Actual Maker export and XSD/CRC validated; original SHA unchanged')

def normalize(pack, trace):
    events = [json.loads(line) for line in trace.read_text().splitlines()]
    assert events[0]['e']=='driver.start' and events[-1]['e']=='driver.end'
    assert not any(e['e']=='driver.error' for e in events)
    with zipfile.ZipFile(pack) as archive:
        for event in events:
            if event['e']=='driver.start': event['pack']='fixture.siq'
            for item in event.get('content', []):
                if item.get('isRef'):
                    folder = {'image':'Images','audio':'Audio','video':'Video'}[item['type']]
                    item['value']='sha256:'+sha(archive.read(folder+'/'+item['value']))
    return events

def compare(packs, refs, rust):
    outputs = [normalize(packs / (name+'.siq'), trace) for name in ('original','roundtrip') for trace in (refs/(name+'.Classic.jsonl'),rust/(name+'.jsonl'))]
    for i, events in enumerate(outputs[1:], 1):
        assert events == outputs[0], f'engine/pack trace {i} differs: '+str(next(((a,b) for a,b in zip(outputs[0],events) if a!=b),('event count',len(events))))
    events=outputs[0]; assert len(events)==22 and sum(e['e']=='OnQuestionEnd' for e in events)==1
    assert any(e['e']=='OnAskAnswer' and e['duration']==7 for e in events)
    image_items=[item for e in events if e['e']=='OnQuestionContent' for item in e['content'] if item['type']=='image']
    assert [(item['duration'],item['waitForFinish']) for item in image_items]==[(3000,False),(4000,True)]
    assert image_items[0]['value']!=image_items[1]['value']
    assert [(e['rightAnswers']) for e in events if e['e']=='OnQuestionStart']==[['Primary','Alternative line one\nAlternative line two','  leading and trailing  ']]
    print('Four actual Classic callback traces identical after only filename/media digest normalization:', len(events),'events',sha(json.dumps(events,ensure_ascii=False,separators=(',',':')).encode()))

if __name__=='__main__':
    parser=argparse.ArgumentParser(); subs=parser.add_subparsers(dest='command',required=True)
    exp=subs.add_parser('export'); exp.add_argument('maker',type=Path); exp.add_argument('output',type=Path)
    cmp=subs.add_parser('compare'); cmp.add_argument('packs',type=Path); cmp.add_argument('refs',type=Path); cmp.add_argument('rust',type=Path)
    args=parser.parse_args()
    if args.command=='export': export(args.maker.resolve(),args.output.resolve())
    else: compare(args.packs,args.refs,args.rust)
