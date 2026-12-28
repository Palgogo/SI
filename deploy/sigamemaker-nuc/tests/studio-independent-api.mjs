// Independent neutral workspace HTTP acceptance. Never reads a private corpus.
import assert from 'node:assert/strict';
import {mkdtemp,mkdir,readFile,writeFile,readdir,rm} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {setTimeout as delay} from 'node:timers/promises';
import {question,step,uid} from '../web/model.js';

const root=dirname(dirname(fileURLToPath(import.meta.url))), data=await mkdtemp(join(tmpdir(),'studio-independent-api-'));
const base='http://127.0.0.1:'+String(process.env.STUDIO_QA_PORT||18771), headers={'X-Quiz-Workspace':'1'}, ws='/api/workspace';
const pathOf=id=>ws+'/drafts/'+encodeURIComponent(id), clone=structuredClone;
const png=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL6WQAAAABJRU5ErkJggg==','base64');
const hash=createHash('sha256').update(png).digest('hex'), descriptor={__quizBlob:hash,type:'image/png'};
function makePack(name){
 const q=question(100,'Neutral question '+name,'Neutral answer '+name);
 q.comment='Neutral moderator note';q.source='Neutral credited source';q.info={authors:['Neutral question author'],sources:['Neutral source']};
 const image=step('image');image.filename='same name.png';image.mediaId=uid();
 q.steps.unshift(image);q.steps.push({...image,id:uid()});q.revealMode='custom';
 return {current:{id:uid(),name,author:'Neutral pack author '+name,description:'Neutral',difficulty:2,language:'en-US',rounds:[
  {id:uid(),name:'Round '+name,type:'standard',info:{authors:['Round author']},themes:[
   {id:uid(),name:'Theme '+name,info:{sources:['Theme source']},questions:[q,question(250,'Another question','Another answer')]},
   {id:uid(),name:'Short theme',questions:[question(700,'Short','Done')]}
  ]},
  {id:uid(),name:'Final '+name,type:'final',themes:[{id:uid(),name:'Final theme',questions:[question(0,'Final question','Final answer')]}]}
 ]},media:[[image.mediaId,clone(descriptor)]],merge:null};
}
const firstQ=d=>d.current.rounds[0].themes[0].questions[0];
let server;
async function api(path,method='GET',body,extra={}){
 const response=await fetch(base+path,{method,headers:{...headers,...(body===undefined?{}:{'Content-Type':'application/json'}),...extra},...(body===undefined?{}:{body:JSON.stringify(body)})});
 return {status:response.status,value:await response.json()};
}
async function status(path,method,expected,body,extra){
 const r=await api(path,method,body,extra);assert.equal(r.status,expected,method+' '+path.split('/').slice(0,3).join('/')+' status');return r.value;
}
async function start(){
 server=spawn(process.execPath,['server.mjs'],{cwd:root,env:{...process.env,DATA_DIR:data,PORT:base.split(':').at(-1),HOST:'127.0.0.1'},stdio:'ignore'});
 for(let i=0;i<100;i++){try{if((await fetch(base+'/api/state',{headers})).ok)return;}catch{}await delay(100);}
 throw Error('server not ready');
}
async function stop(){if(server?.exitCode===null){server.kill();await once(server,'exit');}}
const catalog=()=>status(ws,'GET',200), get=id=>status(pathOf(id),'GET',200);
const post=(pack,name=pack.current.name)=>status(ws+'/drafts','POST',201,{name,...pack});
const put=(d,patch={})=>status(pathOf(d.id),'PUT',200,{revision:d.revision,name:d.name,current:d.current,media:d.media,merge:d.merge,...patch});
const apply=(id,body)=>api(pathOf(id)+'/apply','POST',body);
function mediaRef(doc,q){
 const mids=[...new Set(q.steps.filter(s=>s.mediaId).map(s=>s.mediaId))];assert.equal(mids.length,1);return [mids[0],new Map(doc.media).get(mids[0])];
}
function allQuestionIds(doc){return doc.current.rounds.flatMap(r=>r.themes.flatMap(t=>t.questions.map(q=>q.id)));}
const results=[];
try{
 const legacy=makePack('Legacy'),oldMerge={sources:[{pack:clone(legacy.current),media:{__quizMap:clone(legacy.media)}},null],pack:clone(legacy.current),media:{__quizMap:clone(legacy.media)},stage:1};
 const old={revision:7,current:legacy.current,media:legacy.media,merge:oldMerge};
 await mkdir(join(data,'blobs'));await mkdir(join(data,'history'));
 const stateBytes=Buffer.from(JSON.stringify(old,null,2)+'\n'),historyBytes=Buffer.from(JSON.stringify({...old,revision:6})+'\n');
 await writeFile(join(data,'state.json'),stateBytes);await writeFile(join(data,'history','000000000006.json'),historyBytes);await writeFile(join(data,'blobs',hash),png);
 await start();
 assert.equal((await api(ws,'GET',undefined,{'X-Quiz-Workspace':'0'})).status,403);
 assert.equal((await api(ws,'GET',undefined,{'Sec-Fetch-Site':'cross-site'})).status,403);
 const initial=await catalog();assert.equal(initial.schema_version,1);assert.equal(initial.drafts.length,1);assert.equal(initial.context,null);
 const migratedId=initial.drafts[0].id,migrated=await get(migratedId);
 assert.equal(migrated.revision,1);assert.deepEqual(migrated.current,old.current);assert.deepEqual(migrated.media,old.media);assert.deepEqual(migrated.merge,old.merge);
 assert.deepEqual(await readFile(join(data,'state.json')),stateBytes);assert.deepEqual(await readFile(join(data,'history','000000000006.json')),historyBytes);
 const legacyWrite=await api('/api/state','PUT',old);assert.equal(legacyWrite.status,409);assert.equal(legacyWrite.value.code,'workspace_migrated');
 results.push('legacy migration and backup');
 await stop();await start();assert.equal((await catalog()).drafts[0].id,migratedId);assert.deepEqual(await get(migratedId),migrated);
 results.push('migration restart stable');

 const a=await post(makePack('A')),b=await post(makePack('B'));
 assert.notEqual(a.id,b.id);assert.equal(a.revision,1);assert.equal(b.revision,1);assert.equal((await catalog()).drafts.length,3);
 const aChanged=clone(a.current);aChanged.rounds[0].themes[0].questions[0].answer='Independent A edit';
 const a2=await put(a,{current:aChanged});assert.equal(a2.revision,2);assert.deepEqual(await get(b.id),b);
 const stale=await api(pathOf(a.id),'PUT',{revision:a.revision,name:a.name,current:a.current,media:a.media,merge:a.merge});
 assert.equal(stale.status,409);assert.equal(stale.value.code,'revision_conflict');assert.equal(stale.value.revision,2);assert.deepEqual(await get(a.id),a2);
 const [a3,b2]=await Promise.all([put(a2,{name:'Renamed A'}),put(b,{name:'Renamed B'})]);
 assert.equal(a3.revision,3);assert.equal(b2.revision,2);
 const bodies=['Race one','Race two'].map(name=>({revision:b2.revision,name,current:b2.current,media:b2.media,merge:b2.merge}));
 const raced=await Promise.all(bodies.map(body=>api(pathOf(b2.id),'PUT',body)));
 assert.deepEqual(raced.map(r=>r.status).sort(),[200,409]);
 const b3=await get(b.id);assert.equal(b3.revision,3);assert.ok(bodies.some(x=>x.name===b3.name));
 results.push('independent drafts, stale conflict, concurrent commit');

 const beforeInvalid=await catalog(),beforeDoc=await get(a.id),invalid=clone(beforeDoc.current);
 firstQ({current:invalid}).steps[0].mediaId='missing-media';
 const missing=await api(pathOf(a.id),'PUT',{revision:beforeDoc.revision,name:beforeDoc.name,current:invalid,media:beforeDoc.media,merge:beforeDoc.merge});
 assert.equal(missing.status,400);assert.deepEqual(await get(a.id),beforeDoc);
 // Ambiguous editor objects must be refused at commit, not discovered later by CLI.
 for(const mutate of [
  current=>{current.rounds[0].themes[0].questions[1].id=current.rounds[0].themes[0].questions[0].id;},
  current=>{delete current.rounds[0].themes[0].questions[0].steps[0].id;},
  current=>{current.rounds[1].themes[0].id=current.rounds[0].themes[0].id;},
  current=>{current.rounds[0].id='\" data-qa-opaque=\"';}
 ]){
  const malformed=clone(beforeDoc.current);mutate(malformed);
  const rejected=await api(pathOf(a.id),'PUT',{revision:beforeDoc.revision,name:beforeDoc.name,current:malformed,media:beforeDoc.media,merge:beforeDoc.merge});
  assert.equal(rejected.status,400,'ambiguous or missing stable editor ID was persisted');
  assert.deepEqual(await get(a.id),beforeDoc);
 }
 const unsafeMedia=clone(beforeDoc.current),unsafeIndex=clone(beforeDoc.media);
 const oldMediaId=unsafeIndex[0][0];unsafeIndex[0][0]='../opaque-media';
 for(const q of unsafeMedia.rounds.flatMap(r=>r.themes.flatMap(t=>t.questions)))
  for(const step of q.steps)if(step.mediaId===oldMediaId)step.mediaId='../opaque-media';
 assert.equal((await api(pathOf(a.id),'PUT',{revision:beforeDoc.revision,name:beforeDoc.name,current:unsafeMedia,media:unsafeIndex,merge:beforeDoc.merge})).status,400,'unsafe archive media identifier persisted');
 assert.deepEqual(await get(a.id),beforeDoc);
 const cloned=clone(beforeDoc.media);cloned.push(clone(cloned[0]));
 assert.equal((await api(ws+'/drafts','POST',{name:'Duplicate media ID',current:beforeDoc.current,media:cloned,merge:null})).status,400);
 assert.deepEqual(await catalog(),beforeInvalid);assert.equal((await readdir(join(data,'blobs'))).length,1);
 const blob=await fetch(base+'/api/blob/'+hash,{headers});assert.equal(blob.status,200);assert.deepEqual(Buffer.from(await blob.arrayBuffer()),png);
 results.push('atomic bad references and exact shared immutable blob');

 const selected={session:'independent-browser',draftId:a.id,roundId:a3.current.rounds[0].id,themeId:a3.current.rounds[0].themes[0].id,questionId:firstQ(a3).id};
 await status(ws+'/context','PUT',200,selected);assert.deepEqual(await status(ws+'/context','GET',200),selected);
 assert.equal((await api(ws+'/context','PUT',{...selected,questionId:firstQ(b3).id})).status,400);
 assert.deepEqual(await status(ws+'/context','GET',200),selected);
 results.push('explicit session context hierarchy');

 const from=await get(a.id),to=await get(b.id),questionId=firstQ(from).id;
 const targetThemeId=to.current.rounds[0].themes[0].id;
 const copy={op:'copyQuestion',sourceDraftId:from.id,sourceRevision:from.revision,questionId,targetThemeId};
 const dry=await apply(to.id,{revision:to.revision,operations:[copy],dryRun:true});
 if(dry.status===501||dry.status===404){
  assert.notEqual(process.env.STUDIO_QA_REQUIRE_OPERATIONS,'1','operations unavailable');
  results.push('BLOCKED operations unavailable (not passed)');
 }else{
  assert.equal(dry.status,200);assert.equal(dry.value.dryRun,true);assert.deepEqual(await get(to.id),to);assert.deepEqual(await get(from.id),from);
  const implicitDry=await apply(to.id,{revision:to.revision,operations:[copy]});
  assert.equal(implicitDry.status,200);assert.equal(implicitDry.value.dryRun,true);assert.deepEqual(await get(to.id),to);
  assert.equal((await apply(to.id,{revision:to.revision,operations:[copy],dryRun:false})).status,200);
  const copied=await get(to.id);assert.equal(copied.revision,to.revision+1);assert.deepEqual(await get(from.id),from);
  const newTheme=copied.current.rounds[0].themes[0],oldTheme=to.current.rounds[0].themes[0];
  assert.equal(newTheme.questions.length,oldTheme.questions.length+1);
  const q=newTheme.questions.at(-1),original=firstQ(from);
  assert.notEqual(q.id,original.id);assert.ok(!allQuestionIds(to).includes(q.id));
  for(const key of ['price','type','answer','alternatives','wrong','comment'])assert.deepEqual(q[key],original[key]);
  assert.ok(q.source.includes(original.source),'lost source attribution');
  assert.deepEqual(q.steps.map(({id,mediaId,...rest})=>rest),original.steps.map(({id,mediaId,...rest})=>rest));
  const [newMid,newRef]=mediaRef(copied,q),[oldMid,oldRef]=mediaRef(from,original);
  assert.notEqual(newMid,oldMid);assert.deepEqual(newRef,oldRef);assert.equal((await readdir(join(data,'blobs'))).length,1);
  const failed=await apply(copied.id,{revision:copied.revision,dryRun:false,operations:[
   {op:'setQuestion',questionId:firstQ(copied).id,fields:{answer:'MUST NOT COMMIT'}},{...copy,sourceRevision:from.revision-1}
  ]});
  assert.ok([400,409].includes(failed.status));assert.deepEqual(await get(copied.id),copied);
  assert.equal((await apply(copied.id,{revision:copied.revision,dryRun:false,operations:[{op:'copyTheme',sourceDraftId:from.id,sourceRevision:from.revision,themeId:from.current.rounds[0].themes[0].id,targetRoundId:copied.current.rounds[0].id}]})).status,200);
  const withTheme=await get(copied.id);assert.equal(withTheme.current.rounds[0].themes.length,copied.current.rounds[0].themes.length+1);
  assert.equal((await apply(withTheme.id,{revision:withTheme.revision,dryRun:false,operations:[{op:'copyRound',sourceDraftId:from.id,sourceRevision:from.revision,roundId:from.current.rounds[0].id}]})).status,200);
  const withRound=await get(withTheme.id);assert.equal(withRound.current.rounds.length,withTheme.current.rounds.length+1);assert.equal(withRound.current.rounds.at(-1).type,'final');
  assert.equal(new Set(allQuestionIds(withRound)).size,allQuestionIds(withRound).length);
  assert.deepEqual(await get(from.id),from);assert.equal((await readdir(join(data,'blobs'))).length,1);
  const extraFinal=await apply(withRound.id,{revision:withRound.revision,dryRun:false,operations:[{op:'copyRound',sourceDraftId:from.id,sourceRevision:from.revision,roundId:from.current.rounds.at(-1).id}]});
  assert.ok([400,409].includes(extraFinal.status));assert.deepEqual(await get(withRound.id),withRound);
  results.push('dry-run/apply, exact cross-pack media copy, theme/round order, atomic rejection');
  const metadata=await apply(withRound.id,{revision:withRound.revision,dryRun:false,operations:[
   {op:'setPack',packId:withRound.current.id,fields:{name:'Renamed from operation'}},
   {op:'setRound',roundId:withRound.current.rounds[0].id,fields:{name:'Round renamed'}},
   {op:'setTheme',themeId:withRound.current.rounds[0].themes[0].id,fields:{name:'Theme renamed'}}
  ]});
  assert.equal(metadata.status,200);
  const renamed=await get(withRound.id);
  assert.equal(renamed.name,'Renamed from operation');assert.equal(renamed.current.name,renamed.name);
  assert.equal(renamed.current.rounds[0].name,'Round renamed');assert.equal(renamed.current.rounds[0].themes[0].name,'Theme renamed');
  assert.equal((await catalog()).drafts.find(x=>x.id===renamed.id).name,renamed.name);
  const hist=await status(pathOf(renamed.id)+'/history','GET',200);
  assert.equal(hist.revision,renamed.revision);assert.ok(hist.history.some(x=>x.revision===withTheme.revision));
  const restoration={revision:renamed.revision,restoreRevision:withTheme.revision,dryRun:true};
  const restoreDry=await status(pathOf(renamed.id)+'/restore','POST',200,restoration);
  assert.equal(restoreDry.dryRun,true);assert.deepEqual(restoreDry.current,withTheme.current);assert.deepEqual(await get(renamed.id),renamed);
  const restored=await status(pathOf(renamed.id)+'/restore','POST',200,{...restoration,dryRun:false});
  assert.equal(restored.revision,renamed.revision+1);
  assert.deepEqual(restored.current,withTheme.current);assert.deepEqual(restored.media,withTheme.media);assert.deepEqual(restored.merge,withTheme.merge);
  assert.equal((await api(pathOf(renamed.id)+'/restore','POST',{...restoration,dryRun:false})).status,409);
  assert.deepEqual((await get(renamed.id)).current,withTheme.current);assert.deepEqual(await get(from.id),from);
  assert.equal((await readdir(join(data,'blobs'))).length,1);
  results.push('safe preview default, metadata operations, immutable history and optimistic restore');
 }
 const finalCatalog=await catalog(),finalDrafts=await Promise.all(finalCatalog.drafts.map(d=>get(d.id)));
 await stop();await start();assert.deepEqual(await catalog(),finalCatalog);
 for(const d of finalDrafts)assert.deepEqual(await get(d.id),d);
 assert.deepEqual(await readFile(join(data,'state.json')),stateBytes);assert.deepEqual(await readFile(join(data,'history','000000000006.json')),historyBytes);
 results.push('restart preserves workspace and frozen legacy bytes');
 console.log('PASS:',results.join('; '));
}finally{await stop();await rm(data,{recursive:true,force:true});}
