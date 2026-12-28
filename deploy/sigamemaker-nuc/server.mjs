import http from 'node:http';
import fs from 'node:fs/promises';
import {createReadStream,createWriteStream} from 'node:fs';
import {createHash,randomUUID} from 'node:crypto';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {Transform} from 'node:stream';
import {pipeline} from 'node:stream/promises';
import {WorkspaceStore,draftFields,workspaceError} from './workspace-store.mjs';

const root=path.dirname(fileURLToPath(import.meta.url));
const web=path.join(root,'web');
const data=path.resolve(process.env.DATA_DIR||path.join(root,'data'));
const blobs=path.join(data,'blobs'), history=path.join(data,'history'), statePath=path.join(data,'state.json');
const MAX_BLOB=128*1024*1024,MAX_STATE=32*1024*1024,MAX_HISTORY=50,MAX_PROBE=512;
const sha=/^[a-f0-9]{64}$/;
await fs.mkdir(blobs,{recursive:true});await fs.mkdir(history,{recursive:true});
let state={revision:0,current:null,media:[],merge:null};
try{state=JSON.parse(await fs.readFile(statePath,'utf8'));}catch(e){if(e.code!=='ENOENT')throw e;}
let serial=Promise.resolve();
const lock=fn=>{const task=serial.then(fn);serial=task.catch(()=>{});return task;};
const exists=async p=>{try{await fs.access(p);return true;}catch(e){if(e.code==='ENOENT')return false;throw e;}};
const error=(status,message)=>Object.assign(new Error(message),{status});
async function atomic(p,bytes){
 const temp=p+'.'+randomUUID()+'.tmp';
 try{const h=await fs.open(temp,'wx',0o600);try{await h.writeFile(bytes);await h.sync();}finally{await h.close();}await fs.rename(temp,p);const d=await fs.open(path.dirname(p),'r');try{await d.sync();}finally{await d.close();}}
 finally{await fs.rm(temp,{force:true});}
}
function json(res,status,body){res.writeHead(status,{'Content-Type':'application/json; charset=utf-8'});res.end(JSON.stringify(body));}
function validateOrigin(req){
 if(req.headers['x-quiz-workspace']!=='1'||['cross-site','same-site'].includes(req.headers['sec-fetch-site']))throw error(403,'Private same-origin workspace only');
}
async function readJson(req){
 let size=0,chunks=[];for await(const chunk of req){size+=chunk.length;if(size>MAX_STATE)throw error(413,'Draft too large');chunks.push(chunk);}
 try{return JSON.parse(Buffer.concat(chunks).toString('utf8'));}catch{throw error(400,'Invalid JSON');}
}
async function verifyRefs(input){
 const refs=new Set();let nodes=0;
 function visit(v,depth=0){
  if(++nodes>1_000_000||depth>100)throw error(400,'Draft exceeds nesting limit');
  if(!v||typeof v!=='object')return;
  if(Object.hasOwn(v,'__quizBlob')){
   if(typeof v.__quizBlob!=='string'||!sha.test(v.__quizBlob)||typeof v.type!=='string'||v.type.length>200||Object.hasOwn(v,'__quizMap'))throw error(400,'Invalid media reference');
   refs.add(v.__quizBlob);
  }
  if(Object.hasOwn(v,'__quizMap')&&(!Array.isArray(v.__quizMap)||v.__quizMap.some(entry=>!Array.isArray(entry)||entry.length!==2)))throw error(400,'Invalid encoded map');
  for(const x of Object.values(v))visit(x,depth+1);
 }
 visit(input);
 const all=[...refs];
 for(let offset=0;offset<all.length;offset+=64){
  const present=await Promise.all(all.slice(offset,offset+64).map(async ref=>{
   try{return (await fs.lstat(path.join(blobs,ref))).isFile();}catch(e){if(e.code==='ENOENT')return false;throw e;}
  }));
  if(present.some(value=>!value))throw error(400,'Missing media blob');
 }
}
const workspace=await WorkspaceStore.open({data,atomic,verifyRefs});
// The operations helper lands in a separate draft PR. Until the branches
// are integrated, the workspace CRUD API remains usable and /apply explicitly
// reports unavailable rather than partially executing an operation.
let applyWorkspaceOperations=null;
if(await exists(path.join(root,'workspace-ops.mjs'))){
 ({applyWorkspaceOperations}=await import('./workspace-ops.mjs'));
 if(typeof applyWorkspaceOperations!=='function')throw new Error('Invalid workspace operations module');
}
async function readyWorkspace(){
 if(!workspace.migrated)await lock(()=>workspace.ensureMigrated(state));
}
const mime={'.html':'text/html; charset=utf-8','.js':'text/javascript; charset=utf-8','.css':'text/css; charset=utf-8','.png':'image/png','.jpg':'image/jpeg','.svg':'image/svg+xml','.json':'application/json','.txt':'text/plain; charset=utf-8','.xml':'application/xml'};
const policy="default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; media-src 'self' blob:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'";
const server=http.createServer(async(req,res)=>{
 res.setHeader('Cache-Control','no-store');res.setHeader('X-Content-Type-Options','nosniff');res.setHeader('X-Frame-Options','DENY');res.setHeader('Content-Security-Policy',policy);res.setHeader('Referrer-Policy','no-referrer');res.setHeader('Permissions-Policy','camera=(), microphone=(), geolocation=()');
 try{
  const pathname=new URL(req.url,'http://localhost').pathname;
  if(pathname.startsWith('/api/')){
   validateOrigin(req);
   if(pathname==='/api/state'&&req.method==='GET')return json(res,200,state);
   if(pathname==='/api/state'&&req.method==='PUT'){
    const next=await readJson(req);
    return await lock(async()=>{
     if(!workspace.legacyWritable)throw workspaceError(409,'This legacy workspace has been migrated. Export unsaved edits and reload the updated editor.','workspace_migrated');
     if(!next||typeof next!=='object'||Array.isArray(next)||!Number.isSafeInteger(next.revision)||next.revision<0)throw error(400,'Invalid draft revision');
     if(next.revision!==state.revision)throw error(409,'Draft changed on another device. Export unsaved edits before reloading.');
     if(!Array.isArray(next.media)||!Object.hasOwn(next,'current')||!Object.hasOwn(next,'merge'))throw error(400,'Invalid draft');
     const mediaIds=new Set();
     for(const entry of next.media){
      if(!Array.isArray(entry)||entry.length!==2||typeof entry[0]!=='string'||!entry[0]||mediaIds.has(entry[0])||!entry[1]||typeof entry[1]!=='object'||!Object.hasOwn(entry[1],'__quizBlob'))throw error(400,'Invalid draft media index');
      mediaIds.add(entry[0]);
     }
     await verifyRefs(next);
     const updated={revision:state.revision+1,current:next.current,media:next.media,merge:next.merge};
     if(state.revision>0)await atomic(path.join(history,String(state.revision).padStart(12,'0')+'.json'),JSON.stringify(state));
     await atomic(statePath,JSON.stringify(updated));state=updated;
     const files=(await fs.readdir(history)).filter(x=>/^\d{12}\.json$/.test(x)).sort();
     for(const file of files.slice(0,Math.max(0,files.length-MAX_HISTORY)))await fs.rm(path.join(history,file)).catch(()=>{});
     return json(res,200,{revision:state.revision});
    });
   }
   if(pathname==='/api/workspace'&&req.method==='GET'){
    await readyWorkspace();return json(res,200,workspace.summary());
   }
   if(pathname==='/api/workspace/drafts'&&req.method==='POST'){
    const input=await readJson(req);
    return await lock(async()=>{
     // A malformed create request must not activate migration and freeze the
     // old client. Validate it before any workspace publication.
     const fields=draftFields(input,{create:true});await verifyRefs(fields);
     await workspace.ensureMigrated(state);
     return json(res,201,await workspace.create(fields));
    });
   }
   if(pathname==='/api/workspace/context'){
    if(req.method==='GET'){await readyWorkspace();return json(res,200,workspace.context());}
    if(req.method==='PUT'){
     const input=await readJson(req);
     return await lock(async()=>{
      if(!workspace.migrated)throw workspaceError(409,'Open the workspace catalog before setting context','workspace_uninitialized');
      return json(res,200,await workspace.setContext(input));
     });
    }
   }
   const draftMatch=pathname.match(/^\/api\/workspace\/drafts\/([a-f0-9-]+)(\/(?:apply|history|restore))?$/);
   if(draftMatch){
    const [,id,action]=draftMatch;
    if(!action&&req.method==='GET'){
     return await lock(async()=>{
      if(!workspace.migrated)throw workspaceError(404,'Workspace draft not found','draft_not_found');
      return json(res,200,await workspace.get(id));
     });
    }
    if(!action&&req.method==='PUT'){
     const input=await readJson(req);
     return await lock(async()=>{
      if(!workspace.migrated)throw workspaceError(404,'Workspace draft not found','draft_not_found');
      return json(res,200,await workspace.update(id,input));
     });
    }
    if(action==='/history'&&req.method==='GET'){
     if(!workspace.migrated)throw workspaceError(404,'Workspace draft not found','draft_not_found');
     return json(res,200,workspace.history(id));
    }
    if(action==='/restore'&&req.method==='POST'){
     const input=await readJson(req);
     return await lock(async()=>{
      if(!workspace.migrated)throw workspaceError(404,'Workspace draft not found','draft_not_found');
      return json(res,200,await workspace.restore(id,input));
     });
    }
    if(action==='/apply'&&req.method==='POST'){
     if(!applyWorkspaceOperations)throw workspaceError(501,'Workspace operations are not installed yet','operations_unavailable');
     const input=await readJson(req);
     return await lock(async()=>{
      if(!workspace.migrated)throw workspaceError(404,'Workspace draft not found','draft_not_found');
      return json(res,200,await workspace.apply(id,input,applyWorkspaceOperations));
     });
    }
   }
   // Existence checks are an ordinary successful operation, not failed asset retrieval.
   if(pathname==='/api/blobs/exists'&&req.method==='POST'){
    const body=await readJson(req),keys=body?.hashes;
    if(!Array.isArray(keys)||keys.length>MAX_PROBE||keys.some(key=>typeof key!=='string'||!sha.test(key)))throw error(400,'Invalid media hashes');
    const unique=[...new Set(keys)],found=[];
    for(let offset=0;offset<unique.length;offset+=64){
     const chunk=unique.slice(offset,offset+64),present=await Promise.all(chunk.map(key=>exists(path.join(blobs,key))));
     for(let i=0;i<chunk.length;i++)if(present[i])found.push(chunk[i]);
    }
    return json(res,200,{exists:found});
   }
   const match=pathname.match(/^\/api\/blob\/([a-f0-9]{64})$/);
   if(match){
    const key=match[1],file=path.join(blobs,key);
    if(req.method==='GET'||req.method==='HEAD'){
     if(!await exists(file))throw error(404,'Media not found');const stat=await fs.stat(file);
     res.writeHead(200,{'Content-Type':'application/octet-stream','Content-Length':stat.size});
     if(req.method==='HEAD')return res.end();return await pipeline(createReadStream(file),res);
    }
    if(req.method==='PUT'){
     if(Number(req.headers['content-length']||0)>MAX_BLOB)throw error(413,'Media exceeds 128 MiB');
     const temp=path.join(blobs,'.'+randomUUID()+'.tmp'),hash=createHash('sha256');let size=0;
     try{
      const limiter=new Transform({transform(chunk,_,cb){size+=chunk.length;if(size>MAX_BLOB)return cb(error(413,'Media exceeds 128 MiB'));hash.update(chunk);cb(null,chunk);}});
      await pipeline(req,limiter,createWriteStream(temp,{flags:'wx',mode:0o600}));
      if(hash.digest('hex')!==key)throw error(400,'Media checksum mismatch');
      const h=await fs.open(temp,'r');try{await h.sync();}finally{await h.close();}
      if(!await exists(file))await fs.rename(temp,file);
      const d=await fs.open(blobs,'r');try{await d.sync();}finally{await d.close();}
      return json(res,200,{ok:true});
     }finally{await fs.rm(temp,{force:true});}
    }
   }
   throw error(404,'Unknown API endpoint');
  }
  if(!['GET','HEAD'].includes(req.method))throw error(405,'Method not allowed');
  const relative=decodeURIComponent(pathname).replace(/^\/+/,''),file=path.resolve(web,relative);
  if(file!==web&&!file.startsWith(web+path.sep))throw error(403,'Forbidden');
  let target=file;try{if((await fs.stat(target)).isDirectory())target=path.join(target,'index.html');const stat=await fs.stat(target);if(!stat.isFile())throw error(404,'Not found');res.writeHead(200,{'Content-Type':mime[path.extname(target)]||'application/octet-stream','Content-Length':stat.size});if(req.method==='HEAD')return res.end();await pipeline(createReadStream(target),res);}catch(e){if(e.code==='ENOENT')throw error(404,'Not found');throw e;}
  }catch(e){
  const body={error:e.status?e.message:'Server save failed; preserve your local export and check server logs'};
  if(e.status&&typeof e.code==='string')body.code=e.code;
  if(e.status&&Number.isSafeInteger(e.revision))body.revision=e.revision;
  if(e.status&&Number.isSafeInteger(e.operationIndex))body.operationIndex=e.operationIndex;
  if(!res.headersSent&&!res.destroyed)json(res,e.status||500,body);else if(!res.destroyed)res.destroy();
  if(!e.status)console.error(e.code||e.name);
 }
});
server.requestTimeout=180_000;server.headersTimeout=15_000;
server.listen(Number(process.env.PORT||4173),process.env.HOST||'0.0.0.0',()=>console.log('Private Quiz Studio ready'));
