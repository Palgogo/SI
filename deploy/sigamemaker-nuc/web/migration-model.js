import {usedMediaIds} from './model.js';

// Production and Preview are intentionally isolated. No arbitrary host or wildcard is trusted.
export const migrationPairs=Object.freeze([
 Object.freeze(['https://sigamemaker.karkaplay.workers.dev','https://sigamemaker.cc']),
 Object.freeze(['https://preview-sigamemaker.karkaplay.workers.dev','https://preview.sigamemaker.cc'])
]);
export const migrationSource=origin=>migrationPairs.find(pair=>pair[1]===origin)?.[0];
export const migrationTarget=origin=>migrationPairs.find(pair=>pair[0]===origin)?.[1];
// Both accepted pairs are live independently; all other origins remain untouched.
export const legacyMoveEnabled=origin=>Boolean(migrationTarget(origin));
export const legacyEntryTarget=(origin,search='')=>legacyMoveEnabled(origin)&&new URLSearchParams(search).get('stay')!=='1'?migrationTarget(origin):null;
export const hasMigrationDrafts=value=>Boolean(value?.current||value?.merge);
export const migrationSelection=(snapshot,existing)=>({
 current:Boolean(snapshot.current&&!existing.current),
 merge:Boolean(snapshot.merge&&!existing.merge)
});
// Compare stored content, not pack titles or Blob sizes alone. Unsupported values
// and unreadable media are conservatively treated as different.
async function sameStoredValue(a,b){
 if(Object.is(a,b))return true;
 if(!a||!b||typeof a!=='object'||typeof b!=='object')return false;
 if(a instanceof Blob||b instanceof Blob){
  if(!(a instanceof Blob&&b instanceof Blob)||a.size!==b.size||a.type!==b.type||a.name!==b.name)return false;
  const chunk=1024*1024;
  for(let offset=0;offset<a.size;offset+=chunk){
   const [left,right]=await Promise.all([a.slice(offset,offset+chunk).arrayBuffer(),b.slice(offset,offset+chunk).arrayBuffer()]);
   const x=new Uint8Array(left),y=new Uint8Array(right);
   if(x.some((byte,index)=>byte!==y[index]))return false;
  }
  return true;
 }
 if(a instanceof Map||b instanceof Map){
  if(!(a instanceof Map&&b instanceof Map)||a.size!==b.size)return false;
  for(const [key,value] of a)if(!b.has(key)||!await sameStoredValue(value,b.get(key)))return false;
  return true;
 }
 if(Array.isArray(a)||Array.isArray(b)){
  if(!Array.isArray(a)||!Array.isArray(b)||a.length!==b.length)return false;
  for(let i=0;i<a.length;i++)if(!await sameStoredValue(a[i],b[i]))return false;
  return true;
 }
 if(Object.getPrototypeOf(a)!==Object.prototype||Object.getPrototypeOf(b)!==Object.prototype)return false;
 const keys=Object.keys(a);
 if(keys.length!==Object.keys(b).length)return false;
 for(const key of keys)if(!Object.hasOwn(b,key)||!await sameStoredValue(a[key],b[key]))return false;
 return true;
}
export async function planMigration(snapshot,existing){
 const copy={current:false,merge:false},conflicts={current:false,merge:false},identical={current:false,merge:false};
 for(const key of ['current','merge']){
  if(!snapshot[key])continue;
  if(!existing[key]){copy[key]=true;continue;}
  try{
   const same=await sameStoredValue(snapshot[key],existing[key]);
   if(same&&key==='current'){
    const used=usedMediaIds([existing.current]);
    const media=new Map([...existing.media].filter(([id])=>used.has(id)));
    identical[key]=await sameStoredValue(snapshot.media,media);
   }else identical[key]=same;
  }catch{}
  conflicts[key]=!identical[key];
 }
 return {copy,conflicts,identical};
}
export const migrationNonce=()=>Array.from(crypto.getRandomValues(new Uint8Array(16)),v=>v.toString(16).padStart(2,'0')).join('');

export const allowedMigration=(source,target)=>typeof source==='string'&&migrationSource(target)===source;
export const validNonce=value=>typeof value==='string'&&/^[0-9a-f]{32}$/.test(value);
export const migrationMessage=(nonce,type,extra={})=>({protocol:'si-studio-migration-v1',nonce,type,...extra});
export function matchesMigration(event,peer,origin,nonce){
 return Boolean(peer&&event.source===peer&&event.origin===origin&&event.data?.protocol==='si-studio-migration-v1'&&event.data.nonce===nonce);
}
function validatePack(pack){
 if(!pack||typeof pack.name!=='string'||!Array.isArray(pack.rounds)||!pack.rounds.every(r=>r&&Array.isArray(r.themes)&&r.themes.every(t=>t&&Array.isArray(t.questions)&&t.questions.every(q=>q&&Array.isArray(q.steps)&&(!q.customRevealSteps||Array.isArray(q.customRevealSteps))))))throw Error('Неподдерживаемый формат черновика.');
}
function validateMedia(media){
 if(!(media instanceof Map)||[...media].some(([id,blob])=>typeof id!=='string'||!(blob instanceof Blob)))throw Error('Не удалось прочитать медиафайлы.');
}
function requireMedia(pack,media){
 for(const id of usedMediaIds([pack]))if(!media.has(id))throw Error('В исходном черновике отсутствуют медиафайлы. Проверьте его на старом адресе.');
}
export function prepareMigration(snapshot){
 if(!snapshot||typeof snapshot!=='object')throw Error('Не удалось прочитать черновики.');
 const {current,merge,media}=snapshot;
 validateMedia(media);
 if(current!=null){validatePack(current);requireMedia(current,media);}
 if(merge!=null){validatePack(merge.pack);validateMedia(merge.media);requireMedia(merge.pack,merge.media);if(merge.sources!=null){if(!Array.isArray(merge.sources))throw Error('Неподдерживаемый формат объединения.');for(const item of merge.sources.filter(Boolean)){validatePack(item.pack);validateMedia(item.media);requireMedia(item.pack,item.media);}}}
 // Keep all current references, including collapsed reveal steps; orphan/history-only files are not drafts.
 const used=current?usedMediaIds([current]):new Set();
 return {current:current??null,merge:merge??null,media:new Map([...media].filter(([id])=>used.has(id)))};
}
