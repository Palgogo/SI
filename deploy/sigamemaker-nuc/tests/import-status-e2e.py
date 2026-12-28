"""Chromium smoke test for the persistent import status, real SIQ parser and report.

Uses only locally generated neutral fixtures. The full application import-hook
wiring is tested by the integrated workspace browser tests.
"""
import os, subprocess, tempfile, time, urllib.request
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
ROOT=Path(__file__).resolve().parents[1]

def main():
    with tempfile.TemporaryDirectory() as temp:
        temp=Path(temp);fixture=temp/'neutral.siq';data=temp/'data'
        subprocess.run(['node','tests/make-fixture.mjs',str(fixture)],cwd=ROOT,check=True)
        port='http://127.0.0.1:18769'
        proc=subprocess.Popen(['node','server.mjs'],cwd=ROOT,env={**os.environ,'DATA_DIR':str(data),'PORT':'18769','HOST':'127.0.0.1'},stdout=subprocess.DEVNULL)
        try:
            for _ in range(80):
                try:
                    urllib.request.urlopen(port+'/404.html',timeout=.4).close();break
                except OSError:time.sleep(.1)
            else:raise RuntimeError('Test HTTP server failed to start')
            with sync_playwright() as pw:
                args={'executable_path':os.environ['CHROMIUM_PATH']} if os.environ.get('CHROMIUM_PATH') else {}
                browser=pw.chromium.launch(headless=True,args=['--no-sandbox','--disable-dev-shm-usage'],**args)
                page=browser.new_page(viewport={'width':1440,'height':900});errors=[];http=[];console=[]
                page.on('pageerror',lambda e:errors.append(str(e)));page.on('response',lambda r:http.append((r.status,r.url)) if r.status>=400 else None)
                page.on('console',lambda msg:console.append(msg.text) if msg.type=='error' else None)
                page.goto(port+'/404.html')
                page.evaluate("""async()=>{
                  const mod=await import('./import-report.js');window.createStatus=mod.createImportStatus;
                  window.status1=mod.createImportStatus('Neutral <test>.siq');
                  const input=document.createElement('input');input.type='file';input.id='fixture';document.body.append(input);
                }""")
                card=page.locator('[data-import-status]');expect(card).to_be_visible();expect(card).to_have_attribute('data-phase','reading')
                expect(card.locator('[role=status]')).to_contain_text('1 / 4 · Читаем файл');expect(card.get_by_role('progressbar')).to_be_visible()
                assert not card.locator('progress').get_attribute('value')
                page.locator('#fixture').set_input_files(str(fixture));page.evaluate("window.status1.update('validating')")
                expect(card).to_have_attribute('data-phase','validating');expect(card).to_contain_text('2 / 4 · Проверяем содержимое')
                counts=page.evaluate("""async()=>{
                  const {createImportReview}=await import('./import-review.js');
                  const file=document.querySelector('#fixture').files[0];
                  window.review=createImportReview(new Uint8Array(await file.arrayBuffer())).scan();
                  if(!review.result)throw Error('Neutral fixture unexpectedly failed import');
                  return (await import('./import-report.js')).summarizeImport(review.result);
                }""")
                assert counts=={'rounds':1,'themes':5,'questions':25,'media':6},counts
                # Browser DOMParser examines metadata in a bounded content.xml only;
                # values and private-looking names below must never appear in diagnostics.
                diagnostics=page.evaluate("""async()=>{
                  const mod=await import('./import-report.js');
                  const {zipSync,unzipSync,strFromU8,strToU8}=await import('./vendor/fflate.js');
                  const original=new Uint8Array(await document.querySelector('#fixture').files[0].arrayBuffer());
                  const neutral=mod.inspectArchiveDiagnostics(original);
                  if(mod.importCompatibilityWarnings(review.result,neutral).length)throw Error('Own neutral export should not require an extra compatibility choice');
                  const files=unzipSync(original);
                  const xml=strFromU8(files['content.xml']).replace('<package ','<package logo="DO_NOT_SHOW_LOGO_VALUE" mystery="DO_NOT_SHOW_VALUE" ').replace('<authors></authors>','<authors><author>DO_NOT_SHOW_AUTHOR_ONE</author><author>DO_NOT_SHOW_AUTHOR_TWO</author></authors>').replace('</info>','<sources><source>DO_NOT_SHOW_SOURCE</source></sources></info>').replace('<rounds>','<tags><tag>DO_NOT_SHOW_TAG</tag></tags><rounds>');
                  files['content.xml']=strToU8(xml);files['Images/unused.png']=new Uint8Array([0]);files['extra/DO_NOT_SHOW_PATH.dat']=new Uint8Array([0]);files['_rels/.rels']=new Uint8Array([0]);files['[Content_Types].xml']=new Uint8Array([0]);
                  const altered=zipSync(files),details=mod.inspectArchiveDiagnostics(altered);
                  const {createImportReview}=await import('./import-review.js');const state=createImportReview(altered).scan();
                  if(!state.result)throw Error('Existing importer should parse this neutral metadata compatibility case');
                  window.archiveDiagnostics=details;window.compatibilityWarnings=mod.importCompatibilityWarnings(state.result,details);
                  const report=mod.importReadyHTML({...state,archiveDiagnostics:details},'neutral.siq');
                  return {details,warnings:compatibilityWarnings,report};
                }""")
                details=diagnostics['details'];metadata=details['metadata']
                assert details['sourceMediaCount']==7 and details['incidentalCount']==1 and details['containerCount']==2,details
                assert metadata['unmodeledCount']==4 and metadata['unknownCount']==1,metadata
                assert set(metadata['unmodeledFields'])=={'@logo','info/sources','tags'},metadata
                assert metadata['normalizedFields']==['info/authors (объединяются в одну строку)'],metadata
                assert set(metadata['regeneratedFields'])=={'date','generator'},metadata
                assert len(diagnostics['warnings'])==4,diagnostics['warnings']
                assert 'DO_NOT_SHOW' not in str(diagnostics),diagnostics
                assert 'не копируется побайтно' in diagnostics['report'] and 'Непереносимые поля метаданных пака: 4' in diagnostics['report']
                page.evaluate("window.status1.update('uploading',{done:2,total:6})")
                expect(card).to_contain_text('Файлы: 2 / 6');expect(card.locator('progress')).to_have_attribute('max','6');expect(card.locator('progress')).to_have_attribute('value','2')
                page.evaluate("window.status1.update('saving')");expect(card).to_contain_text('4 / 4 · Создаём черновик')
                # Explicit state change, not automatic success on the upload count.
                assert not card.locator('progress').get_attribute('value')
                page.evaluate("window.status1.complete(review.result,{summary:{clearedQuestions:1},sourceMediaCount:7,archiveDiagnostics:window.archiveDiagnostics,warnings:['Проверьте <script>']})")
                expect(card).to_have_attribute('data-phase','complete');expect(card).to_contain_text('Пак сохранён на NUC');expect(card).to_contain_text('Очищено вопросов: 1');expect(card).to_contain_text('Проверьте <script>');expect(card).to_contain_text('Не перенесено в черновик: 1');expect(card).to_contain_text('Непереносимые поля метаданных пака: 4');expect(card).to_contain_text('не копируется побайтно')
                assert card.locator('script').count()==0
                expect(card.locator('.import-summary dd')).to_have_text(['1','5','25','6']);expect(card.locator('progress')).not_to_be_visible()
                page.evaluate("window.status1.update('uploading',{done:0,total:6})");expect(card).to_have_attribute('data-phase','complete')
                page.evaluate("window.status2=createStatus('Second file.siq');window.status1.fail(new Error('stale callback'))")
                expect(card).to_have_count(1);expect(card).to_contain_text('Second file.siq');expect(card).not_to_contain_text('stale callback')
                page.evaluate("window.status2.update('review',{total:4})");expect(card).to_have_attribute('data-phase','review');expect(card).to_contain_text('Причин: 4');expect(card.locator('progress')).not_to_be_visible()
                page.evaluate("window.status2.fail({issues:[{location:'Step 1',message:'Unknown HTML content'},{location:'Step 2',message:'Missing media'},{location:'Step 3',message:'Invalid reference'},{location:'Step 4',message:'Untrusted <script>'}]})")
                expect(card).to_have_attribute('data-phase','failed');expect(card).to_contain_text('Unknown HTML content');expect(card).to_contain_text('Missing media');expect(card).to_contain_text('Ещё причин: 1');expect(card).to_contain_text('Существующие паки не заменены.')
                page.set_viewport_size({'width':375,'height':667});box=card.bounding_box();assert box['x']>=0 and box['x']+box['width']<=375,box
                dismiss=card.get_by_role('button',name='Закрыть отчёт импорта');expect(dismiss).to_be_visible();dismiss.focus();page.keyboard.press('Enter');expect(card).to_have_count(0)
                page.evaluate("window.status3=createStatus('Canceled.siq');window.status3.dispose();window.status3.complete(review.result)");expect(card).to_have_count(0)
                assert not errors,errors;assert not http,http;assert not console,console
                print('PASS: actual neutral SIQ parser; readable persistent progress; exact counts; explicit repair warning; terminal/retry/cancel isolation; bounded errors; mobile/focus; zero HTTP/JS/console errors.')
                browser.close()
        finally:
            proc.terminate();proc.wait(timeout=5)

if __name__=='__main__':main()
