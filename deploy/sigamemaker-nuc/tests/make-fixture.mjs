import {writeFile,readFile,mkdtemp,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {execFileSync} from 'node:child_process';
import {initial,step} from '../web/model.js';
import {exportSIQ} from '../web/siq.js';
const p=initial();p.name='Private QA test';const q=p.rounds[0].themes[0].questions[0];q.answer='Original answer';
const img=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL6WQAAAABJRU5ErkJggg==','base64');
const dir=await mkdtemp(join(tmpdir(),'quiz-fixture-'));
try{
 const mp4=join(dir,'fixture.mp4'),wav=join(dir,'fixture.wav');
 execFileSync('ffmpeg',['-v','error','-f','lavfi','-i','color=c=blue:s=64x64:d=0.5:r=10','-an','-c:v','libx264','-pix_fmt','yuv420p','-y',mp4]);
 execFileSync('ffmpeg',['-v','error','-f','lavfi','-i','anullsrc=r=8000:cl=mono','-t','0.5','-c:a','pcm_s16le','-y',wav]);
 const files=new Map(),types=[['image','png','image/png',img],['video','mp4','video/mp4',await readFile(mp4)],['audio','wav','audio/wav',await readFile(wav)]];
 for(const [type,ext,mime,bytes] of types){
  const before=step(type),after=step(type);
  for(const [s,name] of [[before,'question'],[after,'answer']]){s.mediaId=crypto.randomUUID();s.filename=name+'.'+ext;files.set(s.mediaId,new Blob([bytes],{type:mime}));}
  q.steps.splice(q.steps.findIndex(s=>s.type==='answer'),0,before);q.steps.push(after);
 }
 await writeFile(process.argv[2],await exportSIQ(p,files));
}finally{await rm(dir,{recursive:true,force:true});}
