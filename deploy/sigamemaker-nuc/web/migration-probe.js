// Read-only, narrowly framed endpoint for best-effort recovery. No storage-access
// permission prompt: if a browser partitions or blocks this storage, fall back.
import * as storage from './storage.js';
import {legacyMoveEnabled,allowedMigration,validNonce,migrationMessage,matchesMigration,prepareMigration} from './migration-model.js';
const fragment=new URLSearchParams(location.hash.slice(1)),target=fragment.get('target'),nonce=fragment.get('nonce'),peer=window.parent;
if(peer!==window&&legacyMoveEnabled(location.origin)&&allowedMigration(location.origin,target)&&validNonce(nonce)){
 let started=false;
 const send=(type,extra)=>peer.postMessage(migrationMessage(nonce,type,extra),target);
 window.addEventListener('message',async event=>{
  if(started||!matchesMigration(event,peer,target,nonce)||event.data.type!=='request')return;
  started=true;let release;
  try{
   if(document.hasStorageAccess&&!(await document.hasStorageAccess())){send('unavailable');return;}
   release=await storage.acquireWorkspace({ifAvailable:true});
   await storage.openDB();
   const snapshot=prepareMigration(await storage.readMigrationSnapshot());
   send('snapshot',{snapshot});
  }catch{send('unavailable');}
  finally{release?.();}
 });
 send('ready');
}
