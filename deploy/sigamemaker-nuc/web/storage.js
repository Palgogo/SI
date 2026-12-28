import {usedMediaIds} from './model.js';
let state,media=new Map(),serial=Promise.resolve();
const sent=new Set(),memo=new WeakMap(),uploads=new Map();
const MEDIA_LIMIT=128*1024*1024,CONCURRENCY=4,PROBE_LIMIT=512;
const request=async(url,options={})=>{
 const res=await fetch(url,{cache:'no-store',...options,headers:{'X-Quiz-Workspace':'1',...options.headers}});
 if(!res.ok){
  if(res.status===409)throw Error('Черновик изменён на другом устройстве. Скачайте .siq перед обновлением страницы.');
  throw Error('Хранилище NUC недоступно: HTTP '+res.status);
 }
 return res;
};
// Keep work bounded: large media files can consume substantial browser memory.
// On failure, stop scheduling new work and wait for every in-flight operation.
async function mapLimited(items,fn,limit=CONCURRENCY){
 const out=new Array(items.length);let next=0,failure;
 async function worker(){
  while(!failure&&next<items.length){
   const index=next++;
   try{out[index]=await fn(items[index],index);}catch(error){failure??=error;}
  }
 }
 await Promise.all(Array.from({length:Math.min(limit,items.length)},worker));
 if(failure)throw failure;
 return out;
}
async function describe(blob){
 if(memo.has(blob))return memo.get(blob);
 const work=(async()=>{
  if(blob.size>MEDIA_LIMIT)throw Error('Медиафайл больше 128 МБ');
  const digest=await crypto.subtle.digest('SHA-256',await blob.arrayBuffer());
  const key=Array.from(new Uint8Array(digest),n=>n.toString(16).padStart(2,'0')).join('');
  return {__quizBlob:key,type:blob.type};
 })();
 memo.set(blob,work);try{return await work;}catch(e){memo.delete(blob);throw e;}
}
async function probe(keys){
 const unique=[...new Set(keys)].filter(key=>!sent.has(key));
 for(let offset=0;offset<unique.length;offset+=PROBE_LIMIT){
  const hashes=unique.slice(offset,offset+PROBE_LIMIT),allowed=new Set(hashes);
  const result=await (await request('/api/blobs/exists',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({hashes})})).json();
  if(!Array.isArray(result.exists)||result.exists.some(key=>!allowed.has(key)))throw Error('Некорректный ответ хранилища NUC');
  for(const key of result.exists)sent.add(key);
 }
}
async function ensureBlob(blob,ref,check=true){
 const key=ref.__quizBlob;
 if(sent.has(key))return;
 if(uploads.has(key))return uploads.get(key);
 const work=(async()=>{
  if(check)await probe([key]);
  if(!sent.has(key))await request('/api/blob/'+key,{method:'PUT',body:blob});
  sent.add(key);
 })();
 uploads.set(key,work);
 try{await work;}finally{uploads.delete(key);}
}
async function storeBlob(blob){
 const ref=await describe(blob);await ensureBlob(blob,ref);return ref;
}
async function prepareBlobs(blobs,onProgress=()=>{}){
 // Hash before checking so an entire pack needs one existence lookup per chunk,
 // and a duplicate byte sequence is uploaded only once across all media IDs.
 const refs=await mapLimited(blobs,describe);
 await probe(refs.map(ref=>ref.__quizBlob));
 let completed=0;await mapLimited(blobs,async(blob,index)=>{
  await ensureBlob(blob,refs[index],false);onProgress(++completed,blobs.length);
 });
 return refs;
}
function blobReader(){
 // Deduplicate repeated hashes within this restore. Keep the cache scoped to
 // one restore so dropped drafts are not retained indefinitely in memory.
 const raw=new Map();
 return async ref=>{
  const key=ref.__quizBlob;
  if(!raw.has(key))raw.set(key,request('/api/blob/'+key).then(res=>res.blob()));
  const typed=new Blob([await raw.get(key)],{type:ref.type});
  sent.add(key);memo.set(typed,Promise.resolve(ref));return typed;
 };
}
// Encode structured clone values with Blob and Map without base64 expansion.
async function encode(value){
 if(value instanceof Blob)return storeBlob(value);
 if(value instanceof Map){const entries=[];for(const [k,v] of value)entries.push([await encode(k),await encode(v)]);return {__quizMap:entries};}
 if(Array.isArray(value)){const out=[];for(const item of value)out.push(await encode(item));return out;}
 if(value&&typeof value==='object'){const entries=[];for(const [k,v] of Object.entries(value))entries.push([k,await encode(v)]);return Object.fromEntries(entries);}
 return value;
}
async function decode(value,getBlob){
 if(!value||typeof value!=='object')return value;
 if(Object.hasOwn(value,'__quizBlob'))return getBlob(value);
 if(Object.hasOwn(value,'__quizMap')){const entries=[];for(const [k,v] of value.__quizMap)entries.push([await decode(k,getBlob),await decode(v,getBlob)]);return new Map(entries);}
 if(Array.isArray(value)){const out=[];for(const v of value)out.push(await decode(v,getBlob));return out;}
 const entries=[];for(const [k,v] of Object.entries(value))entries.push([k,await decode(v,getBlob)]);return Object.fromEntries(entries);
}
function commit(patch){
 const task=serial.then(async()=>{
  if(!state)throw Error('Хранилище NUC не загружено');
  const next={...state,...patch};
  const result=await (await request('/api/state',{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify(next)})).json();
  state={...next,revision:result.revision};
 });
 serial=task.catch(()=>{});return task;
}
export async function acquireWorkspace({ifAvailable=false}={}){
 if(!navigator.locks)throw Error('Откройте редактор через приватный HTTPS-адрес Tailscale.');
 return new Promise((resolve,reject)=>navigator.locks.request('si-studio-workspace',{ifAvailable},lock=>{
  if(!lock){reject(Error('Закройте другую вкладку редактора.'));return;}
  return new Promise(release=>resolve(release));
 }).catch(reject));
}
export async function openDB(){
 state=await (await request('/api/state')).json();
 media=new Map(state.media);
}
export async function getDraft(){if(!state)throw Error('Хранилище NUC не загружено');return structuredClone(state.current);}
export async function putMedia(id,blob){media.set(id,await storeBlob(blob));}
export async function putMediaBatch(entries,onProgress=()=>{}){
 const items=[...entries],refs=await prepareBlobs(items.map(([,blob])=>blob),onProgress);
 // A failure leaves the prior in-memory media index and committed draft intact.
 for(let i=0;i<items.length;i++)media.set(items[i][0],refs[i]);
}
export async function getMedia(){
 const read=blobReader();
 return new Map(await mapLimited([...media],async([id,ref])=>[id,await read(ref)]));
}
export async function pruneMedia(packs){
 const keep=usedMediaIds(packs),removed=[];for(const id of media.keys())if(!keep.has(id)){media.delete(id);removed.push(id);}return removed;
}
export async function saveDraft(pack,retained=[],pending=[]){
 const keep=usedMediaIds([pack,...retained]);for(const id of pending)keep.add(id);
 const before=new Map(media),entries=[...before].filter(([id])=>keep.has(id));
 const active=new Set(entries.map(([id])=>id));
 for(const id of usedMediaIds([pack]))if(!active.has(id))throw Error('Не найден медиафайл, черновик не перезаписан');
 await commit({current:pack,media:entries});
 const removed=[];for(const [id,ref] of before)if(!keep.has(id)&&media.get(id)===ref){media.delete(id);removed.push(id);}
 return removed;
}
export async function getMergeDraft(){if(!state)throw Error('Хранилище NUC не загружено');return decode(state.merge,blobReader());}
export async function saveMergeDraft(value){
 const seen=new WeakSet(),blobs=[];
 function collect(v){
  if(!v||typeof v!=='object'||seen.has(v))return;
  seen.add(v);if(v instanceof Blob){blobs.push(v);return;}
  if(v instanceof Map){for(const [k,item] of v){collect(k);collect(item);}return;}
  for(const item of Object.values(v))collect(item);
 }
 collect(value);await prepareBlobs(blobs);
 await commit({merge:await encode(value)});
}
export async function readMigrationSnapshot(){return {current:await getDraft(),merge:await getMergeDraft(),media:await getMedia()};}
export async function writeMigrationSnapshot(){throw Error('Для переноса скачайте исходный .siq и откройте его на NUC.');}
