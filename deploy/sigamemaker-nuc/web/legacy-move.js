import {legacyEntryTarget,hasMigrationDrafts,migrationNonce,migrationMessage,matchesMigration,prepareMigration,migrationSource,legacyMoveEnabled,migrationSelection} from './migration-model.js';

// Read only after the editor has acquired the origin's workspace lock.
// Failure to inspect storage is not evidence that there is no draft.
export async function planLegacyEntry(storage,origin,search){
 const target=legacyEntryTarget(origin,search);
 if(!target)return null;
 try{
  const [current,merge]=await Promise.all([storage.getDraft(),storage.getMergeDraft()]);
  return {target,hasDrafts:hasMigrationDrafts({current,merge})};
 }catch{return null;}
}

export function offerLegacyMove({target,storage}){
 const dialog=document.createElement('dialog');
 dialog.className='legacy-move-dialog';
 dialog.setAttribute('aria-labelledby','legacy-move-title');
 dialog.innerHTML='<div class="dialog-heading"><h2 id="legacy-move-title">SIGameMaker переехал!</h2></div><p class="legacy-move-copy">У вас есть сохранённые черновики. Перенесите их на новый адрес вместе с медиафайлами и продолжите работу. Исходные черновики останутся здесь.</p><p class="legacy-move-address"></p><p class="legacy-move-status" role="status" aria-live="polite"></p><div class="dialog-footer"><button class="secondary" type="button" data-stay>Остаться здесь</button><button type="button" data-skip>Перейти без переноса</button><button class="primary" type="button" data-move>Перенести и перейти</button></div>';
 const action=dialog.querySelector('[data-move]'),skip=dialog.querySelector('[data-skip]'),stay=dialog.querySelector('[data-stay]'),status=dialog.querySelector('.legacy-move-status');
 dialog.querySelector('.legacy-move-address').textContent=new URL(target).hostname;
 let peer,nonce,timer,sent=false,reading=false,inProgress=false;
 const say=message=>{status.textContent=message;};
 const cleanup=()=>{
  clearInterval(timer);window.removeEventListener('message',onMessage);
  if(peer&&!peer.closed)try{peer.close();}catch{}
  peer=null;inProgress=false;sent=false;reading=false;
 };
 const retry=message=>{cleanup();action.disabled=false;skip.disabled=false;stay.disabled=false;say(message);};
 const redirect=(withoutTransfer=false)=>{cleanup();location.replace(target+'/'+(withoutTransfer?'?skip-migration=1':''));};
 async function onMessage(event){
  if(!matchesMigration(event,peer,target,nonce)||!inProgress)return;
  if(event.data.type==='error'){retry(String(event.data.message||'Не удалось подготовить перенос. Повторите.'));return;}
  if(event.data.type==='ready'&&!sent&&!reading){
   reading=true;const activePeer=peer,activeNonce=nonce;
   try{
    const snapshot=prepareMigration(await storage.readMigrationSnapshot());
    if(!inProgress||peer!==activePeer||nonce!==activeNonce)return;
    activePeer.postMessage(migrationMessage(activeNonce,'snapshot',{snapshot}),target);sent=true;
    say('Данные отправлены на новый адрес. При необходимости подтвердите выбор в новом окне.');
   }catch(error){if(peer===activePeer&&nonce===activeNonce)retry(error.message||'Не удалось прочитать черновики.');}
   return;
  }
  if(sent&&(event.data.type==='saved'||event.data.type==='kept'))redirect(event.data.type==='kept');
 }
 action.onclick=()=>{
  if(inProgress)return;
  nonce=migrationNonce();const url=new URL('/migration/',target);
  url.hash=new URLSearchParams({from:location.origin,nonce}).toString();
  window.addEventListener('message',onMessage);
  try{peer=window.open(url.href,'_blank');}catch{peer=null;}
  if(!peer){retry('Браузер заблокировал окно. Разрешите его открытие и повторите.');return;}
  inProgress=true;action.disabled=true;skip.disabled=true;stay.disabled=true;
  say('Копируем черновики на новый адрес…');
  const start=Date.now();
  timer=setInterval(()=>{if(peer?.closed)retry('Окно переноса закрыто. Исходные данные не изменены.');else if(Date.now()-start>300000)retry('Истекло время ожидания. Повторите перенос.');},500);
 };
 skip.onclick=()=>redirect(true);
 stay.onclick=()=>dialog.close();
 dialog.addEventListener('cancel',event=>{if(inProgress)event.preventDefault();});
 dialog.addEventListener('close',()=>{cleanup();dialog.remove();},{once:true});
 document.body.append(dialog);dialog.showModal();action.focus();
}

// New-origin first visit: an empty or denied third-party result is never proof
// that the top-level old origin has no draft. Keep the explicit recovery link.
export async function tryAutomaticRecovery(storage,origin,search=''){
 const source=migrationSource(origin);
 if(!source||!legacyMoveEnabled(source))return false;
 // Explicitly skipping the move must not trigger the background copy on arrival.
 const skipped=new URLSearchParams(search).get('skip-migration')==='1';
 try{
  if(skipped)sessionStorage.setItem('si-studio-skip-auto-migration','1');
  if(skipped||sessionStorage.getItem('si-studio-skip-auto-migration')==='1')return false;
 }catch{if(skipped)return false;}
 let existing;
 try{const [current,merge]=await Promise.all([storage.getDraft(),storage.getMergeDraft()]);existing={current,merge};}
 catch{return false;}
 if(hasMigrationDrafts(existing))return false;
 const nonce=migrationNonce(),frame=document.createElement('iframe');
 frame.hidden=true;frame.title='Проверка сохранённых черновиков';frame.setAttribute('sandbox','allow-scripts allow-same-origin');
 const url=new URL('/migration/probe/',source);url.hash=new URLSearchParams({target:origin,nonce}).toString();
 const snapshot=await new Promise(resolve=>{
  let timer,started=false;
  const finish=value=>{clearTimeout(timer);window.removeEventListener('message',onMessage);frame.remove();resolve(value);};
  function onMessage(event){
   if(!matchesMigration(event,frame.contentWindow,source,nonce))return;
   if(event.data.type==='ready'&&!started){
    started=true;clearTimeout(timer);timer=setTimeout(()=>finish(null),8000);
    frame.contentWindow.postMessage(migrationMessage(nonce,'request'),source);
   }else if(started&&event.data.type==='snapshot'){
    try{finish(prepareMigration(event.data.snapshot));}catch{finish(null);}
   }else if(started&&event.data.type==='unavailable')finish(null);
  }
  window.addEventListener('message',onMessage);timer=setTimeout(()=>finish(null),1800);
  frame.src=url.href;document.body.append(frame);
 });
 if(!hasMigrationDrafts(snapshot))return false;
 try{await storage.writeMigrationSnapshot(snapshot,migrationSelection(snapshot,existing));return true;}
 catch{return false;}
}
