import assert from 'node:assert/strict';
import {mkdtemp,readFile,readdir,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {setTimeout as delay} from 'node:timers/promises';
import {initial,step} from '../web/model.js';
import {exportSIQ} from '../web/siq.js';
import {unzipSync} from '../web/vendor/fflate.js';
const root=dirname(dirname(fileURLToPath(import.meta.url))),data=await mkdtemp(join(tmpdir(),'quiz-nuc-')),port=18764,base='http://127.0.0.1:'+port,originalFetch=globalThis.fetch;
globalThis.fetch=(url,options)=>originalFetch(new URL(url,base),options);
let server;
const header={'X-Quiz-Workspace':'1'};
const req=(url,opts={})=>fetch(url,{...opts,headers:{...header,...opts.headers}});
async function start(){
 server=spawn(process.execPath,['server.mjs'],{cwd:root,env:{...process.env,DATA_DIR:data,PORT:String(port),HOST:'127.0.0.1'},stdio:['ignore','pipe','inherit']});
 for(let i=0;i<60;i++){try{const r=await req('/api/state');if(r.ok)return;}catch{}await delay(100);}
 throw Error('server not ready');
}
async function stop(){if(server&&server.exitCode===null){server.kill();await once(server,'exit');}}
const snapshot=async()=>await (await req('/api/state')).json();
try{
 await start();
 assert.equal((await fetch('/api/state')).status,403);
 assert.equal((await req('/api/state',{headers:{'Sec-Fetch-Site':'cross-site'}})).status,403);
 const a=await import('../web/storage.js?client=a');const b=await import('../web/storage.js?client=b');
 await a.openDB();assert.equal(await a.getDraft(),null);
 const p=initial(),q=p.rounds[0].themes[0].questions[0];q.answer='Original';
 const s=step('image');s.mediaId=crypto.randomUUID();s.filename='test.png';q.steps.unshift(s);
 const bytes=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL6WQAAAABJRU5ErkJggg==','base64'),blob=new Blob([bytes],{type:'image/png'});
 await a.putMedia(s.mediaId,blob);await a.saveDraft(p);
 await b.openDB();assert.equal((await b.getDraft()).rounds[0].themes[0].questions[0].answer,'Original');
 assert.deepEqual(Buffer.from(await (await b.getMedia()).get(s.mediaId).arrayBuffer()),bytes);
 // New blob ID using identical bytes shares one file.
 await a.saveMergeDraft({sources:[{pack:p,media:new Map([[s.mediaId,blob]])},null],pack:p,media:new Map([[s.mediaId,blob]]),stage:1});
 assert.equal((await readdir(join(data,'blobs'))).length,1);
 q.answer='Newest';await a.saveDraft(p);
 const stale=await b.getDraft();stale.rounds[0].themes[0].questions[0].answer='Old';await assert.rejects(b.saveDraft(stale),/другом устройстве/);
 assert.equal((await snapshot()).current.rounds[0].themes[0].questions[0].answer,'Newest');
 // Failed validation leaves prior committed state unchanged.
 const before=await snapshot(),broken={...before,media:[['missing',{__quizBlob:'f'.repeat(64),type:'image/png'}]]};
 const bad=await req('/api/state',{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify(broken)});
 assert.equal(bad.status,400);assert.deepEqual(await snapshot(),before);
 const wrong=await req('/api/blob/'+'a'.repeat(64),{method:'PUT',body:blob});assert.equal(wrong.status,400);
 assert.equal((await readdir(join(data,'blobs'))).length,1);
 assert.ok((await readdir(join(data,'history'))).length>=2);
 await stop();await start();
 const c=await import('../web/storage.js?client=c');await c.openDB();
 const restored=await c.getDraft(),files=await c.getMedia(),merge=await c.getMergeDraft();
 assert.equal(restored.rounds[0].themes[0].questions[0].answer,'Newest');
 assert.deepEqual(Buffer.from(await files.get(s.mediaId).arrayBuffer()),bytes);
 assert.ok(merge.media instanceof Map&&merge.sources[0].media instanceof Map);
 assert.deepEqual(Buffer.from(await merge.sources[0].media.get(s.mediaId).arrayBuffer()),bytes);
 const zip=unzipSync(await exportSIQ(restored,files));
 assert.deepEqual(Buffer.from(zip[Object.keys(zip).find(k=>k.startsWith('Images/'))]),bytes);
 assert.match(Buffer.from(zip['content.xml']).toString(),/Newest/);
 console.log('PASS: HTTP API + real storage adapter: media bytes and merge maps, deduplication, separate client, stale-write rejection, invalid blob/ref rejection, history, restart recovery, SIQ export.');
}finally{await stop();await rm(data,{recursive:true,force:true});}
