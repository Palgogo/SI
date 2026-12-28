import assert from 'node:assert/strict';
import {mkdtemp,readFile,readdir,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawn} from 'node:child_process';
import {createHash} from 'node:crypto';
import {once} from 'node:events';
import {setTimeout as delay} from 'node:timers/promises';
import {initial,step} from '../web/model.js';
import {exportSIQ} from '../web/siq.js';
import {unzipSync} from '../web/vendor/fflate.js';
const root=dirname(dirname(fileURLToPath(import.meta.url))),data=await mkdtemp(join(tmpdir(),'quiz-nuc-')),port=18764,base='http://127.0.0.1:'+port,originalFetch=globalThis.fetch;
const requests=[];
globalThis.fetch=async(url,options)=>{
 const target=new URL(url,base),method=options?.method||'GET';
 const response=await originalFetch(target,options);
 requests.push({method,path:target.pathname,status:response.status});
 return response;
};
let server;
const header={'X-Quiz-Workspace':'1'};
const req=(url,opts={})=>fetch(url,{...opts,headers:{...header,...opts.headers}});
async function start(){
 server=spawn(process.execPath,['server.mjs'],{cwd:root,env:{...process.env,DATA_DIR:data,PORT:String(port),HOST:'127.0.0.1'},stdio:['ignore','pipe','inherit']});
 for(let i=0;i<60;i++){try{const r=await req('/api/state');if(r.ok)return;}catch{}await delay(100);}
 throw Error('server not ready');
}
async function stop(){if(server&&server.exitCode===null){server.kill();await once(server,'exit');}}
let draftId;
const snapshot=async()=>await (await req('/api/workspace/drafts/'+draftId)).json();
try{
 await start();
 assert.equal((await fetch('/api/state')).status,403);
 assert.equal((await req('/api/state',{headers:{'Sec-Fetch-Site':'cross-site'}})).status,403);
 const hash='0'.repeat(64),check=()=>req('/api/blobs/exists',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({hashes:[hash,hash]})});
 assert.equal((await check()).status,200);assert.deepEqual(await (await check()).json(),{exists:[]});
 assert.equal((await req('/api/blobs/exists',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({hashes:['../private']})})).status,400);
 assert.equal((await req('/api/blobs/exists',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({hashes:Array(513).fill(hash)})})).status,400);
 assert.equal((await req('/api/blob/'+hash)).status,404); // real absent content remains an error
 const a=await import('../web/storage.js?client=a');const b=await import('../web/storage.js?client=b');
 await a.openDB();assert.equal(await a.getDraft(),null);
 const p=initial(),q=p.rounds[0].themes[0].questions[0];q.answer='Original';
 const s=step('image');s.mediaId=crypto.randomUUID();s.filename='test.png';q.steps.unshift(s);
 const bytes=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL6WQAAAABJRU5ErkJggg==','base64'),blob=new Blob([bytes],{type:'image/png'});
 const duplicate=step('image');duplicate.mediaId='duplicate-id';duplicate.filename='duplicate.png';q.steps.unshift(duplicate);
 const initialRequests=requests.length;
 const created=await a.createDraft(p,new Map([[s.mediaId,blob],['duplicate-id',new Blob([bytes],{type:'image/png'})]]));draftId=created.id;
 const normal=requests.slice(initialRequests);
 assert.equal(normal.filter(r=>r.path==='/api/blobs/exists').length,1);
 assert.equal(normal.filter(r=>r.method==='PUT'&&r.path.startsWith('/api/blob/')).length,1);
 assert.ok(normal.every(r=>r.status<400&&r.method!=='HEAD'),JSON.stringify(normal));
 const existingHash=createHash('sha256').update(bytes).digest('hex');
 const found=await req('/api/blobs/exists',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({hashes:[hash,existingHash,existingHash]})});
 assert.deepEqual(await found.json(),{exists:[existingHash]});
 // A fresh tab checks an already-stored media hash successfully without uploading.
 const probeClient=await import('../web/storage.js?client=probe');await probeClient.openDB();
 const warm=requests.length;await probeClient.putMedia('probe-existing',new Blob([bytes],{type:'image/png'}));
 assert.deepEqual(requests.slice(warm).map(r=>[r.method,r.path,r.status]),[['POST','/api/blobs/exists',200]]);
 // Failed staged batch must not change the live media index or persisted draft.
 const snapshotBefore=await snapshot(),indexBefore=await probeClient.getMedia();
 const impossible=new Blob(Array(129).fill(new Uint8Array(1024*1024)));
 await assert.rejects(probeClient.putMediaBatch(new Map([['should-not-publish',blob],['oversized',impossible]])),/128/);
 assert.equal((await probeClient.getMedia()).has('should-not-publish'),false);
 assert.deepEqual(await snapshot(),snapshotBefore);
 await b.openDB();assert.equal((await b.getDraft()).rounds[0].themes[0].questions[0].answer,'Original');
 assert.deepEqual(Buffer.from(await (await b.getMedia()).get(s.mediaId).arrayBuffer()),bytes);
 // New blob ID using identical bytes shares one file.
 await a.saveMergeDraft({sources:[{pack:p,media:new Map([[s.mediaId,blob],["duplicate-id",blob]])},null],pack:p,media:new Map([[s.mediaId,blob],["duplicate-id",blob]]),stage:1});
 assert.equal((await readdir(join(data,'blobs'))).length,1);
 q.answer='Newest';await a.saveDraft(p);
 const stale=await b.getDraft();stale.rounds[0].themes[0].questions[0].answer='Old';await assert.rejects(b.saveDraft(stale),/другом устройстве/);
 assert.equal((await snapshot()).current.rounds[0].themes[0].questions[0].answer,'Newest');
 // Failed validation leaves prior committed state unchanged.
 const before=await snapshot(),broken={...before,media:[['missing',{__quizBlob:'f'.repeat(64),type:'image/png'}]]};
 const bad=await req('/api/workspace/drafts/'+draftId,{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify(broken)});
 assert.equal(bad.status,400);assert.deepEqual(await snapshot(),before);
 for(const invalid of [null,[],{...before,revision:'bad'}, {...before,media:[null]}, {...before,media:[['same',before.media[0][1]],['same',before.media[0][1]]]}]){
  assert.equal((await req('/api/workspace/drafts/'+draftId,{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify(invalid)})).status,400);
  assert.deepEqual(await snapshot(),before);
 }
 const wrong=await req('/api/blob/'+'a'.repeat(64),{method:'PUT',body:blob});assert.equal(wrong.status,400);
 assert.equal((await readdir(join(data,'blobs'))).length,1);
 assert.ok((await readdir(join(data,'workspace-drafts',draftId))).length>=3);
 const history=await (await req('/api/workspace/drafts/'+draftId+'/history')).json();assert.ok(history.history.length>=2);
 await stop();await start();
 const c=await import('../web/storage.js?client=c');await c.openDB();
 const restored=await c.getDraft(),files=await c.getMedia(),merge=await c.getMergeDraft();
 assert.equal(restored.rounds[0].themes[0].questions[0].answer,'Newest');
 assert.deepEqual(Buffer.from(await files.get(s.mediaId).arrayBuffer()),bytes);
 assert.ok(merge.media instanceof Map&&merge.sources[0].media instanceof Map);
 assert.deepEqual(Buffer.from(await merge.sources[0].media.get(s.mediaId).arrayBuffer()),bytes);
 const zip=unzipSync(await exportSIQ(restored,files));
 const imageEntries=Object.keys(zip).filter(k=>k.startsWith('Images/'));assert.equal(imageEntries.length,2);for(const imageEntry of imageEntries)assert.deepEqual(Buffer.from(zip[imageEntry]),bytes);
 assert.match(Buffer.from(zip['content.xml']).toString(),/Newest/);
 console.log('PASS: HTTP API + storage: batched existence (missing=200), distinct retrieval 404, invalid hashes, dedup, failed staged import, merge maps, stale write, history, restart and byte-exact SIQ export.');
}finally{await stop();await rm(data,{recursive:true,force:true});}
