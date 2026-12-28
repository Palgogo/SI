import {usedMediaIds} from './model.js';
let state,media=new Map(),serial=Promise.resolve();
const sent=new Set(),memo=new WeakMap();
const request=async(url,options={})=>{
 const res=await fetch(url,{cache:'no-store',...options,headers:{'X-Quiz-Workspace':'1',...options.headers}});
 if(!res.ok){
  if(res.status===409)throw Error('Черновик изменён на другом устройстве. Скачайте .siq перед обновлением страницы.');
  throw Error('Хранилище NUC недоступно: HTTP '+res.status);
 }
 return res;
};
async function storeBlob(blob){
 if(memo.has(blob))return memo.get(blob);
 const work=(async()=>{
  if(blob.size>128*1024*1024)throw Error('Медиафайл больше 128 МБ');
  const digest=await crypto.subtle.digest('SHA-256',await blob.arrayBuffer());
  const key=Array.from(new Uint8Array(digest),n=>n.toString(16).padStart(2,'0')).join(''),url='/api/blob/'+key;
  if(!sent.has(key)){
   const existing=await fetch(url,{method:'HEAD',headers:{'X-Quiz-Workspace':'1'},cache:'no-store'});
   if(existing.status===404)await request(url,{method:'PUT',body:blob});
   else if(!existing.ok)throw Error('Не удалось проверить медиа на NUC');
   sent.add(key);
  }
  return {__quizBlob:key,type:blob.type};
 })();
 memo.set(blob,work);try{return await work;}catch(e){memo.delete(blob);throw e;}
}
async function getBlob(ref){
 const b=await (await request('/api/blob/'+ref.__quizBlob)).blob(),typed=new Blob([b],{type:ref.type});
 sent.add(ref.__quizBlob);memo.set(typed,Promise.resolve(ref));return typed;
}
// Encode structured clone values with Blob and Map without base64 expansion.
async function encode(value){
 if(value instanceof Blob)return storeBlob(value);
 if(value instanceof Map){const entries=[];for(const [k,v] of value)entries.push([await encode(k),await encode(v)]);return {__quizMap:entries};}
 if(Array.isArray(value)){const out=[];for(const item of value)out.push(await encode(item));return out;}
 if(value&&typeof value==='object'){const entries=[];for(const [k,v] of Object.entries(value))entries.push([k,await encode(v)]);return Object.fromEntries(entries);}
 return value;
}
async function decode(value){
 if(!value||typeof value!=='object')return value;
 if(Object.hasOwn(value,'__quizBlob'))return getBlob(value);
 if(Object.hasOwn(value,'__quizMap')){const entries=[];for(const [k,v] of value.__quizMap)entries.push([await decode(k),await decode(v)]);return new Map(entries);}
 if(Array.isArray(value)){const out=[];for(const v of value)out.push(await decode(v));return out;}
 const entries=[];for(const [k,v] of Object.entries(value))entries.push([k,await decode(v)]);return Object.fromEntries(entries);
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
export async function getMedia(){const result=new Map();for(const [id,ref] of media)result.set(id,await getBlob(ref));return result;}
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
export async function getMergeDraft(){if(!state)throw Error('Хранилище NUC не загружено');return decode(state.merge);}
export async function saveMergeDraft(value){await commit({merge:await encode(value)});}
export async function readMigrationSnapshot(){return {current:await getDraft(),merge:await getMergeDraft(),media:await getMedia()};}
export async function writeMigrationSnapshot(){throw Error('Для переноса скачайте исходный .siq и откройте его на NUC.');}
