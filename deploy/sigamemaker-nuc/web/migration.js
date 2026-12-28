import * as storage from './storage.js';
import {migrationSource,allowedMigration,validNonce,migrationMessage,matchesMigration,prepareMigration,planMigration,migrationNonce} from './migration-model.js';

const $=id=>document.getElementById(id);
const action=$('action'),status=$('status'),description=$('description'),choices=$('choices'),back=$('back');
const origin=location.origin;
const fragment=new URLSearchParams(location.hash.slice(1));
const label={current:'Черновик редактора',merge:'Черновик объединения'};
const packName=(value,key)=>String((key==='current'?value?.name:value?.pack?.name)||'Без названия');
const say=text=>{status.textContent=text;};
function offer(text,fn){action.hidden=false;action.disabled=false;action.textContent=text;action.onclick=fn;}
function busy(){action.disabled=true;}
function fail(error){say(error?.message||'Перенос не удался. Исходные данные не изменены.');}
async function lockStorage(){const release=await storage.acquireWorkspace({ifAvailable:true});try{await storage.openDB();return release;}catch(error){release();throw error;}}

function sourcePage(){
 const target=fragment.get('target'),nonce=fragment.get('nonce'),peer=window.opener;
 $('title').textContent='Передача черновиков';
 description.textContent='Черновики и медиа будут скопированы в другой адрес этого сайта напрямую в браузере. Исходные данные останутся здесь.';
 back.textContent='В редактор';
 if(!allowedMigration(origin,target)||!validNonce(nonce)||!peer){say('Откройте перенос с нового адреса редактора.');return;}
 let connected=false,release,transferred=false;
 say('Ожидаем подключения к новому адресу…');
 const connectionTimer=setTimeout(()=>{if(!connected)say('Не удалось связаться с новым окном. Вернитесь на новый адрес и повторите перенос.');},10000);
 const send=(type,extra)=>peer.postMessage(migrationMessage(nonce,type,extra),target);
 window.addEventListener('message',event=>{
  if(!matchesMigration(event,peer,target,nonce))return;
  if(event.data.type==='request'&&!connected){
   connected=true;clearTimeout(connectionTimer);
   say('Получатель: '+target+'. Закройте другие вкладки редактора на этом адресе, если они открыты.');
   offer('Передать черновики',async()=>{
    busy();
    try{
     release=await lockStorage();
     const snapshot=prepareMigration(await storage.readMigrationSnapshot());
     say('Передаём данные. Не закрывайте эту вкладку.');
     send('snapshot',{snapshot});transferred=true;
     say('Данные переданы. Переключитесь в окно нового адреса и подтвердите сохранение.');
     action.hidden=true;
    }catch(error){fail(error);try{send('error',{message:error.message});}catch{}action.disabled=false;}
    finally{release?.();release=null;}
   });
  }
  if(event.data.type==='saved'&&transferred){say('Перенос завершён. Исходные черновики не изменены. Эту вкладку можно закрыть.');}
  if(event.data.type==='empty'&&transferred){say('Сохранённых черновиков нет. Эту вкладку можно закрыть.');}
 });
 // This only announces readiness; draft data is sent after the exact receiver responds and the user clicks.
 send('ready');
}

async function receiverPage(source,incoming=false){
 description.textContent='Перенесите черновики со старого адреса и продолжите работу. Исходные данные останутся на старом сайте.';
 let release,existing;
 let peer=incoming?window.opener:null,nonce=incoming?fragment.get('nonce'):null,timer,received=false;
 if(incoming&&(!peer||!validNonce(nonce)||fragment.get('from')!==source)){say('Не удалось подтвердить источник. Вернитесь на старый адрес и повторите перенос.');return;}
 try{release=await lockStorage();existing=await storage.readMigrationSnapshot();}
 catch(error){release?.();fail(error);if(incoming){try{peer.postMessage(migrationMessage(nonce,'error',{message:error.message}),source);}catch{}}else offer('Повторить',()=>location.reload());return;}
 const reset=()=>{clearInterval(timer);window.removeEventListener('message',onMessage);};
 const send=(type,extra)=>peer.postMessage(migrationMessage(nonce,type,extra),source);
 function complete(type){
  reset();release?.();release=null;action.hidden=true;back.hidden=true;
  if(incoming){say('Готово. Переходим на новый адрес…');try{send(type);}catch{}return;}
  try{send(type);}catch{}
  try{peer?.close();}catch{}
  location.replace('../'+(type==='kept'?'?skip-migration=1':''));
 }
 function retry(message){reset();say(message);if(incoming){try{send('error',{message});}catch{}return;}offer('Открыть старый адрес',start);}
 function start(){
  busy();received=false;choices.replaceChildren();
  nonce=migrationNonce();
  window.addEventListener('message',onMessage);
  const url=new URL('/migration/',source);
  url.hash=new URLSearchParams({target:origin,nonce}).toString();
  try{peer=window.open(url.href,'_blank');}catch{peer=null;}
  if(!peer){retry('Браузер заблокировал новое окно. Разрешите всплывающие окна и повторите.');return;}
  say('В новом окне нажмите «Передать черновики». Если там нет страницы переноса, проверьте опубликованную версию.');
  const started=Date.now();
  timer=setInterval(()=>{if(peer.closed)retry('Окно переноса закрыто. Можно повторить.');else if(Date.now()-started>300000)retry('Истекло время ожидания. Закройте старое окно и повторите.');},500);
 }
 async function onMessage(event){
  if(!matchesMigration(event,peer,source,nonce)||received)return;
  if(event.data.type==='ready'){send('request');return;}
  if(event.data.type==='error'){say(String(event.data.message||'Ошибка чтения. Повторите в старом окне.'));return;}
  if(event.data.type!=='snapshot')return;
  try{
   const snapshot=prepareMigration(event.data.snapshot);received=true;reset();await review(snapshot);
  }catch(error){retry(error.message);}
 }
 async function review(snapshot){
  const available=['current','merge'].filter(key=>snapshot[key]);
  if(!available.length){if(incoming){complete('kept');return;}try{send('empty');}catch{}say('На старом адресе сохранённых черновиков нет.');offer('Проверить снова',start);return;}
  say('Проверяем сохранённые черновики…');
  const {copy,conflicts,identical}=await planMigration(snapshot,existing);
  const transferable=available.filter(key=>!identical[key]);
  const hasConflict=available.some(key=>conflicts[key]);
  // The source confirmation is sufficient for missing and byte-identical drafts.
  if(!hasConflict){await save(copy);return;}
  showReview();
  function showReview(error='',previousSelection=null){
   $('title').textContent='Продолжите работу на новом сайте';
   description.textContent='Перенесите черновики со старого адреса вместе с медиафайлами.';
   choices.replaceChildren();
   const selected=Object.fromEntries(transferable.map(key=>[key,previousSelection?.[key]??true]));
   const summary=document.createElement('div');summary.className='migration-drafts';
   for(const key of available){
    const row=document.createElement('div'),title=document.createElement('strong'),detail=document.createElement('span');
    title.textContent=packName(snapshot[key],key);
    detail.textContent=label[key]+(identical[key]?' · Уже перенесён':'');
    row.append(title,detail);summary.append(row);
   }
   choices.append(summary);
   const warning=document.createElement('p');warning.className='migration-warning';choices.append(warning);
   let details;
   if(transferable.length>1){
    details=document.createElement('details');details.className='migration-options';details.open=Boolean(previousSelection);
    const heading=document.createElement('summary');heading.textContent='Выбрать черновики отдельно';details.append(heading);
    for(const key of transferable){
     const row=document.createElement('label');row.className='migration-choice';
     const input=document.createElement('input');input.type='checkbox';input.checked=selected[key];
     const text=document.createElement('div'),title=document.createElement('strong'),detail=document.createElement('span');
     title.textContent=label[key]+': '+packName(snapshot[key],key);
     detail.textContent=conflicts[key]?'Заменит: '+packName(existing[key],key):'Будет добавлен на новый сайт.';
     text.append(title,detail);row.append(input,text);details.append(row);
     input.onchange=()=>{selected[key]=input.checked;update();};
    }
    choices.append(details);
   }
   const update=()=>{
    const replacing=transferable.filter(key=>selected[key]&&conflicts[key]);
    warning.textContent=replacing.length
     ? 'На новом сайте уже '+(replacing.length===1?'есть другая версия: ':'есть другие версии: ')+replacing.map(key=>'«'+packName(existing[key],key)+'»').join(', ')+'. При переносе '+(replacing.length===1?'она будет заменена.':'они будут заменены.')+' Черновики на старом сайте сохранятся.'
     : 'Черновики на старом сайте сохранятся.';
    action.disabled=!Object.values(selected).some(Boolean);
   };
   say(error);
   offer('Перенести и продолжить',()=>save(selected));
   update();
   back.hidden=false;
   back.textContent='Открыть меню без переноса';
   back.onclick=event=>{event.preventDefault();complete('kept');};
   const note=document.createElement('p');note.className='migration-backup-note';
   note.textContent='Перед заменой можно скачать резервный .siq через меню.';
   choices.append(note);
  }
  async function save(selected){
   busy();back.hidden=true;choices.replaceChildren();
   say('Сохраняем черновики на новом адресе…');
   try{
    if(Object.values(selected).some(Boolean))await storage.writeMigrationSnapshot(snapshot,selected);
    complete('saved');
   }catch{
    if(hasConflict)showReview('Не удалось сохранить черновики. Прежние данные не изменены. Проверьте свободное место и повторите.',selected);
    else{say('Не удалось сохранить черновики. Прежние данные не изменены. Проверьте свободное место и повторите.');offer('Повторить перенос',()=>save(copy));back.hidden=false;}
   }
  }
 }

 if(incoming){
  say('Ожидаем черновики со старого адреса…');back.textContent='Отмена';back.onclick=event=>{event.preventDefault();try{send('error',{message:'Перенос отменён. Исходные данные не изменены.'});}catch{}window.close();};
  window.addEventListener('message',onMessage);try{send('ready');}catch{retry('Не удалось связаться со старым адресом.');}
 }else offer('Открыть старый адрес',start);
}

if(fragment.has('target'))sourcePage();
else if(migrationSource(origin))receiverPage(migrationSource(origin),fragment.has('from'));
else {description.textContent='Перенос доступен на новом адресе редактора.';say('Откройте sigamemaker.cc или настроенный preview-адрес.');}
