// Per-browser presentation state; the NUC remains the source of draft data.
const KEY='si-studio-tabs-v1';
export function readTabPreferences(store=localStorage){
 try{const x=JSON.parse(store.getItem(KEY)||'{}');return {closed:new Set(Array.isArray(x.closed)?x.closed.filter(id=>typeof id==='string'):[]),selection:x.selection&&typeof x.selection==='object'?x.selection:{},home:x.home===true};}
 catch{return {closed:new Set(),selection:{},home:false};}
}
export function writeTabPreferences(prefs,store=localStorage){try{store.setItem(KEY,JSON.stringify({closed:[...prefs.closed],selection:prefs.selection,home:prefs.home}));}catch{/* Presentation storage is optional. */}}
export function resolveSelection(pack,wanted={}){const rounds=pack?.rounds||[],r=rounds.find(r=>r.id===wanted?.roundId)||rounds[0],t=r?.themes.find(t=>t.id===wanted?.themeId)||r?.themes[0],q=t?.questions.find(q=>q.id===wanted?.questionId)||t?.questions[0];return {roundId:r?.id??null,themeId:t?.id??null,questionId:q?.id??null};}
export function openDrafts(drafts,closed,activeId){return drafts.filter(d=>d.id===activeId||!closed.has(d.id));}
export function remoteDecision({serverRevision,knownRevision,dirty,saving,busy}){if(!Number.isSafeInteger(serverRevision)||serverRevision<=knownRevision)return 'none';if(saving||busy)return 'defer';return dirty?'conflict':'reload';}
