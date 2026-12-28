import {writeFile} from 'node:fs/promises';
import {deflateSync} from 'node:zlib';
import {initial,question,step,uid} from '../web/model.js';
import {exportSIQ} from '../web/siq.js';
// Valid original neutral 1x1 RGBA PNGs with distinct pixels (no third-party media).
function crc32(bytes){let crc=0xffffffff;for(const byte of bytes){crc^=byte;for(let i=0;i<8;i++)crc=(crc>>>1)^((crc&1)?0xedb88320:0);}return (crc^0xffffffff)>>>0;}
function chunk(type,data){const label=Buffer.from(type),body=Buffer.concat([label,data]),size=Buffer.alloc(4),crc=Buffer.alloc(4);size.writeUInt32BE(data.length);crc.writeUInt32BE(crc32(body));return Buffer.concat([size,body,crc]);}
function png(i){const header=Buffer.alloc(13);header.writeUInt32BE(1,0);header.writeUInt32BE(1,4);header[8]=8;header[9]=6;return Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]),chunk('IHDR',header),chunk('IDAT',deflateSync(Buffer.from([0,i&255,(i>>>8)&255,85,255]))),chunk('IEND',Buffer.alloc(0))]);}
const pack=initial(false);pack.name='Neutral large network QA';pack.rounds=[];const media=new Map();let n=0;
for(let r=1;r<=11;r++){
 const round={id:uid(),name:'Round '+r,type:'standard',themes:[]};
 for(let t=1;t<=5;t++){
  const theme={id:uid(),name:'Theme '+t,questions:[]};
  for(let i=1;i<=5;i++){
   const q=question(i*100,'Test question '+(n/2+1),'Original test answer');
   for(const stage of ['question','answer']){
    const s=step('image');s.mediaId=uid();s.filename=stage+'-'+(++n)+'.png';media.set(s.mediaId,new Blob([png(n)],{type:'image/png'}));
    if(stage==='question')q.steps.splice(1,0,s);else q.steps.push(s);
   }
   theme.questions.push(q);
  }
  round.themes.push(theme);
 }
 pack.rounds.push(round);
}
await writeFile(process.argv[2],await exportSIQ(pack,media));
console.log('Neutral fixture:',n,'distinct media files');
