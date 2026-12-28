import {usedMediaIds} from './model.js';
let workspace={schema_version:1,drafts:[],context:null},activeId=null,contextQueue=Promise.resolve();
const documents=new Map();
export const session=(()=>{try{const key='si-studio-session-v1',value=sessionStorage.getItem(key)||crypto.randomUUID();sessionStorage.setItem(key,value);return value;}catch{return crypto.randomUUID();}})();
const sent=new Set(),memo=new WeakMap(),uploads=new Map();
const MEDIA_LIMIT=128*1024*1024,CONCURRENCY=4,PROBE_LIMIT=512;
const request=async(url,options={})=>{
 const res=await fetch(url,{cache:'no-store',...options,headers:{'X-Quiz-Workspace':'1',...options.headers}});
 if(!res.ok){
  let details={};try{details=await res.json();}catch{}
  const error=new Error(res.status===409?'Черновик изменён на другом устройстве. Ваши правки сохранены в этой вкладке.':(details.error||'Хранилище NUC недоступно: HTTP '+res.status));
  error.status=res.status;error.code=details.code;error.revision=details.revision;throw error;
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
// Independent document revision, media references and serialized commits.
const jsonRequest=async(endpoint,method='GET',body)=>await (await request(endpoint,{method,...(body===undefined?{}:{headers:{'Content-Type':'application/json'},body:JSON.stringify(body)})})).json();
const detailURL=id=>'/api/workspace/drafts/'+encodeURIComponent(id);
const getState=id=>documents.get(id),activeState=()=>getState(activeId);
function rememberSummary(doc){const summary={id:doc.id,name:doc.name,revision:doc.revision},i=workspace.drafts.findIndex(d=>d.id===doc.id);if(i<0)workspace.drafts.push(summary);else if(workspace.drafts[i].revision<=doc.revision)workspace.drafts[i]=summary;}
function acceptDoc(doc){if(doc&&getState(doc.id)?.pending)throw Error('Дождитесь сохранения черновика');if(!doc||typeof doc.id!=='string'||!Number.isSafeInteger(doc.revision)||!Array.isArray(doc.media))throw Error('Некорректный ответ хранилища NUC');const state={doc,refs:new Map(doc.media),serial:Promise.resolve(),pending:0};documents.set(doc.id,state);rememberSummary(doc);return state;}
export function listDrafts(){return workspace.drafts.map(d=>({...d}));}
export function getContext(){return workspace.context?{...workspace.context}:null;}
export function draftRevision(id=activeId){return getState(id)?.doc.revision??0;}
export function activeDraftId(){return activeId;}
export async function refreshWorkspace(){const next=await jsonRequest('/api/workspace');if(next.schema_version!==1||!Array.isArray(next.drafts))throw Error('Некорректный список черновиков NUC');const previous=new Map(workspace.drafts.map(d=>[d.id,d]));const drafts=next.drafts.map(d=>previous.get(d.id)?.revision>d.revision?previous.get(d.id):d);for(const d of previous.values())if(!drafts.some(x=>x.id===d.id))drafts.push(d);workspace={...next,drafts};return listDrafts();}
export async function readDraft(id){return jsonRequest(detailURL(id));}
export function useDraft(doc){acceptDoc(doc);activeId=doc.id;return structuredClone(doc.current);}
export function selectCachedDraft(id){if(id!==null&&!getState(id))throw Error('Черновик не загружен');activeId=id;}
export async function openDraft(id){return useDraft(await readDraft(id));}
export async function setContext({draftId=null,roundId=null,themeId=null,questionId=null}={}){const body={session,draftId,roundId,themeId,questionId};const work=contextQueue.catch(()=>{}).then(async()=>{workspace.context=await jsonRequest('/api/workspace/context','PUT',body);return getContext();});contextQueue=work;return work;}
export async function acquireWorkspace({ifAvailable=false}={}){if(!navigator.locks)throw Error('Откройте редактор через приватный HTTPS-адрес Tailscale.');return new Promise((resolve,reject)=>navigator.locks.request('si-studio-workspace',{ifAvailable},lock=>{if(!lock){reject(Error('Закройте другую вкладку редактора.'));return;}return new Promise(release=>resolve(release));}).catch(reject));}
export async function openDB(preferredId=null,closed=new Set()){await refreshWorkspace();const available=workspace.drafts.filter(d=>!closed.has(d.id));const preferred=available.find(d=>d.id===preferredId)||available.find(d=>d.id===workspace.context?.draftId)||available[0];if(preferred)await openDraft(preferred.id);else activeId=null;}
export async function getDraft(){return structuredClone(activeState()?.doc.current??null);}
export async function putMedia(id,blob,draftId=activeId){const state=getState(draftId);if(!state)throw Error('Черновик не загружен');state.refs.set(id,await storeBlob(blob));}
export async function putMediaBatch(entries,onProgress=()=>{},draftId=activeId){const state=getState(draftId);if(!state)throw Error('Черновик не загружен');const items=[...entries],refs=await prepareBlobs(items.map(([,blob])=>blob),onProgress);for(let i=0;i<items.length;i++)state.refs.set(items[i][0],refs[i]);}
export async function mediaForDoc(doc,existing=new Map()){const read=blobReader(),before=getState(doc.id)?.refs;return new Map(await mapLimited(doc.media,async([id,ref])=>{const old=before?.get(id);return [id,existing.has(id)&&old?.__quizBlob===ref.__quizBlob&&old.type===ref.type?existing.get(id):await read(ref)];}));}
export async function getMedia(id=activeId){const state=getState(id);return state?mediaForDoc({id,media:[...state.refs]}):new Map();}
export async function pruneMedia(packs,id=activeId){const state=getState(id);if(!state)return [];const keep=usedMediaIds(packs),removed=[];for(const mid of state.refs.keys())if(!keep.has(mid)){state.refs.delete(mid);removed.push(mid);}return removed;}
function commit(state,patch){state.pending++;const task=state.serial.catch(()=>{}).then(async()=>{const next={...state.doc,...patch};const body={revision:state.doc.revision,name:next.name,current:next.current,media:next.media,merge:next.merge??null};const result=await jsonRequest(detailURL(state.doc.id),'PUT',body);state.doc=result;rememberSummary(result);return result;});state.serial=task.finally(()=>{state.pending--;});return state.serial;}
export async function createDraft(pack,blobs=new Map(),onProgress=()=>{},merge=null,onSaving=()=>{}){const keep=pack?usedMediaIds([pack]):new Set(),items=[...blobs].filter(([id])=>keep.has(id)),refs=await prepareBlobs(items.map(([,blob])=>blob),onProgress),media=items.map(([id],i)=>[id,refs[i]]);const included=new Set(media.map(([id])=>id));for(const id of keep)if(!included.has(id))throw Error('Не найден медиафайл, черновик не создан');onSaving();const doc=await jsonRequest('/api/workspace/drafts','POST',{name:pack?.name||'Сборка паков',current:pack,media,merge});acceptDoc(doc);activeId=doc.id;return doc;}
export async function saveDraft(pack,retained=[],pending=[],id=activeId){const state=getState(id);if(!state)throw Error('Черновик не загружен');const keep=usedMediaIds([pack,...retained]);for(const mid of pending)keep.add(mid);const before=new Map(state.refs),entries=[...before].filter(([mid])=>keep.has(mid)),included=new Set(entries.map(([mid])=>mid));for(const mid of usedMediaIds([pack]))if(!included.has(mid))throw Error('Не найден медиафайл, черновик не перезаписан');await commit(state,{name:pack.name,current:pack,media:entries});const removed=[];for(const [mid,ref] of before)if(!keep.has(mid)&&state.refs.get(mid)===ref){state.refs.delete(mid);removed.push(mid);}return removed;}
export async function getMergeDraft(){return decode(activeState()?.doc.merge??null,blobReader());}
export async function saveMergeDraft(value){const state=activeState(),seen=new WeakSet(),blobs=[];function collect(v){if(!v||typeof v!=='object'||seen.has(v))return;seen.add(v);if(v instanceof Blob){blobs.push(v);return;}if(v instanceof Map){for(const [k,item] of v){collect(k);collect(item);}return;}for(const item of Object.values(v))collect(item);}collect(value);await prepareBlobs(blobs);const merge=await encode(value);if(state)await commit(state,{merge});else await createDraft(null,new Map(),()=>{},merge);}
export async function readMigrationSnapshot(){return {current:await getDraft(),merge:await getMergeDraft(),media:await getMedia()};}
export async function writeMigrationSnapshot(){throw Error('Для переноса скачайте исходный .siq и откройте его на NUC.');}
