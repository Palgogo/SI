import {test} from 'node:test';
import assert from 'node:assert/strict';
import {zipSync} from '../web/vendor/fflate.js';
import {summarizeImport,importReviewWarnings,importReportHTML,importReadyHTML,countArchiveMediaEntries,archiveMediaWarning,inspectArchiveDiagnostics,importCompatibilityWarnings} from '../web/import-report.js';

const result={pack:{rounds:[{themes:[{questions:[{},{}]},{questions:[{}]}]},{themes:[]}]},media:new Map([['image',new Blob()],['audio',new Blob()]])};
test('summary describes imported rounds, themes, questions and distinct media',()=>{
 assert.deepEqual(summarizeImport(result),{rounds:2,themes:2,questions:3,media:2});
 assert.deepEqual(summarizeImport(null),{rounds:0,themes:0,questions:0,media:0});
});
test('review summary explicitly discloses all repaired and cleared decisions',()=>{
 const warnings=importReviewWarnings({repairedQuestions:3,clearedQuestions:2,clearedRounds:1});
 assert.equal(warnings.length,3);assert.match(warnings[0],/Исправлено вопросов: 3/);
 assert.match(warnings[1],/Очищено вопросов: 2/);assert.match(warnings[2],/Очищено раундов: 1/);
 assert.deepEqual(importReviewWarnings({clearedQuestions:0,clearedRounds:-1,repairedQuestions:'3'}),[]);
});
test('interactive report keeps every error, actions, revision and disabled clear',()=>{
 const error={issues:[{location:'Раунд 1',message:'Не поддерживается HTML',target:{kind:'question',key:'r:0/t:0/q:1'},code:'unsupported'},{location:'Пак',message:'Неполная структура',target:null,code:'invalid'}]};
 const html=importReportHTML(error,'neutral.siq',{interactive:true,revision:7,notice:'Проверено',outcome:'failure'});
 assert.match(html,/Найдено причин: 2/);assert.match(html,/Не поддерживается HTML/);assert.match(html,/Неполная структура/);
 assert.match(html,/data-action="import-repair" data-index="0" data-revision="7"/);
 assert.match(html,/data-action="import-clear" data-index="1" data-revision="7" disabled/);
 assert.match(html,/Существующие черновики не заменены/);assert.match(html,/отдельный черновик/);
});
test('ready report summarizes copy and explicitly warns about changes',()=>{
 const html=importReadyHTML({result,summary:{clearedQuestions:2,repairedQuestions:1}},'neutral.siq');
 assert.match(html,/Проблем импорта больше нет/);assert.match(html,/<dt>Раунды<\/dt><dd>2<\/dd>/);
 assert.match(html,/<dt>Темы<\/dt><dd>2<\/dd>/);assert.match(html,/<dt>Вопросы<\/dt><dd>3<\/dd>/);
 assert.match(html,/<dt>Медиафайлы<\/dt><dd>2<\/dd>/);assert.match(html,/Очищено вопросов: 2/);
 assert.match(html,/Очищенные вопросы остались пустыми/);assert.match(html,/создаст отдельный черновик/);
});
test('untrusted filenames, imported messages and location are escaped',()=>{
 const inj='<script>alert(1)</script><img src=x onerror=alert(1)>';
 const html=importReportHTML({issues:[{location:inj,message:inj,target:{key:inj},code:inj}]},inj,{interactive:true,notice:inj});
 assert.doesNotMatch(html,/<script>|<img /);assert.match(html,/&lt;script&gt;/);
 const ready=importReadyHTML({result,notice:inj},inj);assert.doesNotMatch(ready,/<script>|<img /);assert.match(ready,/&lt;script&gt;/);
});

test('archive extra media are disclosed without inflating or changing source',()=>{
 const bytes=zipSync({'content.xml':new Uint8Array([0]),'Images/':new Uint8Array(),'images/a.PNG':new Uint8Array([1]),'Audio/track.wav':new Uint8Array([2]),'Video/unused.mp4':new Uint8Array([3]),'notes.txt':new Uint8Array([4])});
 const before=Buffer.from(bytes);assert.equal(countArchiveMediaEntries(bytes),3);assert.deepEqual(Buffer.from(bytes),before);
 const warning=archiveMediaWarning(result,3);assert.match(warning,/исходном архиве: 3/);assert.match(warning,/Не перенесено в черновик: 1/);
 assert.equal(archiveMediaWarning(result,2),null);assert.equal(archiveMediaWarning(result,null),null);
 const html=importReadyHTML({result,sourceMediaCount:3},'neutral.siq');assert.match(html,/Не перенесено в черновик: 1/);
 assert.equal(countArchiveMediaEntries(new Uint8Array([1,2,3])),null);
});


test('bounded archive diagnostics count extra objects without exposing paths or values',()=>{
 const bytes=zipSync({'content.xml':new TextEncoder().encode('<package/>'),'Images/a.png':new Uint8Array([0]),'Extra/private-object.dat':new Uint8Array([1]),'_rels/.rels':new Uint8Array([2]),'[Content_Types].xml':new Uint8Array([3]),'SIGameMaker.json':new Uint8Array([4])});
 const before=Buffer.from(bytes),diagnostics=inspectArchiveDiagnostics(bytes);
 assert.deepEqual(diagnostics,{sourceMediaCount:1,incidentalCount:1,containerCount:2,hintCount:1,metadata:null});
 assert.doesNotMatch(JSON.stringify(diagnostics),/private-object|content.xml/);assert.deepEqual(Buffer.from(bytes),before);
 const warnings=importCompatibilityWarnings(result,{...diagnostics,metadata:{unmodeledCount:2,unmodeledFields:['@logo'],unknownCount:1,normalizedCount:1,normalizedFields:['info/authors (объединяются в одну строку)'],regeneratedFields:['date']}});
 assert.equal(warnings.length,3);assert.match(warnings[0],/Непереносимые поля метаданных пака: 2.*@logo/);assert.match(warnings[1],/Представление полей метаданных изменится/);assert.match(warnings[2],/Дополнительных файлов архива/);
 assert.deepEqual(importCompatibilityWarnings(result,{...diagnostics,incidentalCount:0,metadata:{regeneratedFields:['date','generator']}}),[]);
 assert.equal(inspectArchiveDiagnostics(new Uint8Array([1,2,3])),null);
 const html=importReadyHTML({result},'neutral.siq');assert.match(html,/не копируется побайтно/);
});
