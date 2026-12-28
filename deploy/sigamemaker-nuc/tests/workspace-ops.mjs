import test from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {applyWorkspaceOperations,WorkspaceOperationError} from '../workspace-ops.mjs';
import {question,usedMediaIds} from '../web/model.js';
import {exportSIQ} from '../web/siq.js';
import {unzipSync,strFromU8} from '../web/vendor/fflate.js';

const png=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL6WQAAAABJRU5ErkJggg==','base64');
const hash=bytes=>createHash('sha256').update(bytes).digest('hex');
const imageRef={__quizBlob:hash(png),type:'image/png'},alternateRef={__quizBlob:hash('other-image'),type:'image/png'};
const mediaStep=(id,mediaId,filename='neutral.png')=>({id,type:'image',value:'',duration:0,wait:true,mediaId,filename});
function q(id,price=100,answer='Answer'){
  const item=question(price,'Neutral clue',answer);item.id=id;item.steps[0].id=id+'-text';item.steps[1].id=id+'-answer';return item;
}
const pack=(id,rounds,author='')=>({id:id+'-pack',name:'Neutral QA',author,description:'',difficulty:5,language:'en-US',rounds});
const theme=(id,questions)=>({id,name:id,questions});
const round=(id,themes,type='standard',extra={})=>({id,name:id,type,themes,...extra});
const draft=(id,revision,current,media=[])=>({id,name:id,revision,current,media,merge:{opaque:{source:'retain',extra:[1,2]}}});
function fixture(){
  const existing=q('target-q',100);
  existing.steps.unshift(mediaStep('target-img','shared-media'));
  const target=draft('target',7,pack('target',[
    round('target-r',[theme('target-t',[existing])]),
    round('target-final',[theme('final-empty',[])],'final'),
  ],'Target author'),[['shared-media',alternateRef]]);
  const first=q('source-q',300,'Source answer');
  first.info={authors:['Question author'],sources:['Question source'],extension:'opaque extension'};
  first.source='Question source';first.comment='Keep private comment';
  first.steps.unshift(mediaStep('source-image','shared-media'));first.steps[1].duration=5;first.steps[2].duration=15;
  first.steps.push(mediaStep('reveal-image','shared-media'));first.steps.at(-1).caption='Reveal caption';first.revealMode='custom';
  first.savedOptions=[{label:'A',text:'Dormant A'},{label:'B',text:'Dormant B'}];first.correctOption='B';
  first.editorExtra={unrelatedId:'external-opaque-value',data:[1,2,3]};
  const dormant=q('source-dormant',600);
  dormant.customRevealSteps=[mediaStep('dormant-image','second-media','again.png')];dormant.revealMode='standard';
  const t=theme('source-t',[first,dormant]);t.info={authors:['Theme author'],sources:['Theme source']};
  const r=round('source-r',[t]);r.info={authors:['Round author'],sources:['Round source']};
  const source=draft('source',3,pack('source',[r,
    round('source-final',[theme('source-final-t',[q('source-final-q',0)])],'final'),
  ],'Source pack author'),[
    ['shared-media',imageRef],['second-media',{...imageRef,editorMetadata:{keep:'exact'}}],
  ]);
  return {target,source};
}
const plan=({target,source},operations)=>applyWorkspaceOperations({target,operations,getDraft:id=>id===source.id?source:null});
const pick=(pack,roundId='target-r',themeId='target-t')=>pack.rounds.find(r=>r.id===roundId).themes.find(t=>t.id===themeId);
const copyQ=(questionId='source-q',targetThemeId='target-t',sourceRevision=3)=>({op:'copyQuestion',sourceDraftId:'source',sourceRevision,questionId,targetThemeId});
const copyT=(themeId='source-t',targetRoundId='target-r')=>({op:'copyTheme',sourceDraftId:'source',sourceRevision:3,themeId,targetRoundId});
const copyR=(roundId='source-r')=>({op:'copyRound',sourceDraftId:'source',sourceRevision:3,roundId});
function expectError(fn,code,index=0,status){
  assert.throws(fn,error=>{
    assert.ok(error instanceof WorkspaceOperationError);
    assert.equal(error.code,code);assert.equal(error.operationIndex,index);
    if(status!==undefined)assert.equal(error.status,status);return true;
  });
}

test('targeted fields, text, timers, metadata and type-specific settings preserve unrelated data and produce explicit diffs',()=>{
  const docs=fixture(),before=structuredClone(docs);
  const output=plan(docs,[
    {op:'setQuestion',questionId:'target-q',fields:{type:'bagcat',price:250,answer:'Revised answer',alternatives:'Alt 1\nAlt 2',wrong:'Incorrect',comment:'Updated note',source:'Neutral source',cat:{theme:'New theme',selectionMode:'any',price:{minimum:100,maximum:200,step:100},showBeforeTransfer:true}}},
    {op:'setStep',questionId:'target-q',stepId:'target-q-text',fields:{value:'Revised clue',duration:9,wait:false,placement:'replic'}},
    {op:'setAnswerDuration',questionId:'target-q',duration:15},
    {op:'setQuestion',questionId:'target-q',fields:{type:'forAll',completionMode:'firstCorrect'}},
    {op:'setPack',packId:'target-pack',fields:{name:'New pack name',description:'New description',difficulty:7}},
    {op:'setRound',roundId:'target-r',fields:{name:'New round'}},
    {op:'setTheme',themeId:'target-t',fields:{name:'New theme'}},
  ]);
  const result=pick(output.current).questions[0];
  assert.equal(result.type,'forAll');assert.equal(result.completionMode,'firstCorrect');assert.equal(result.price,250);
  assert.equal(result.answer,'Revised answer');assert.equal(result.cat.price.maximum,200);assert.equal(result.cat.showBeforeTransfer,true);
  assert.deepEqual(result.steps[0],before.target.current.rounds[0].themes[0].questions[0].steps[0]);
  assert.equal(result.steps[1].id,'target-q-text');assert.equal(result.steps[1].value,'Revised clue');
  assert.equal(result.steps[1].placement,'replic');assert.equal(result.steps[1].wait,false);assert.equal(result.steps[1].duration,9);assert.equal(result.steps[2].duration,15);
  assert.equal(output.current.name,'New pack name');assert.equal(output.current.description,'New description');
  assert.equal(output.current.difficulty,7);assert.equal(output.current.author,'Target author');
  assert.equal(output.current.rounds[0].name,'New round');assert.equal(pick(output.current).name,'New theme');
  assert.deepEqual(output.media,before.target.media);assert.deepEqual(output.merge,before.target.merge);assert.deepEqual(docs,before);
  assert.equal(output.changes.length,7);
  assert.deepEqual(output.changes[2],{operationIndex:2,op:'setAnswerDuration',questionId:'target-q',stepId:'target-q-answer',fields:[{field:'duration',beforeExists:true,before:0,afterExists:true,after:15}]});
});
test('copy question uses fresh deterministic IDs and exact shared media references, with no source mutation',async()=>{
  const docs=fixture(),before=structuredClone(docs),operations=[copyQ(),copyQ()];
  const one=plan(docs,operations),two=plan(docs,operations);
  assert.deepEqual(one,two);assert.deepEqual(docs,before);
  const [existing,first,second]=pick(one.current).questions;
  assert.equal(existing.steps[0].mediaId,'shared-media');assert.deepEqual(one.media[0],['shared-media',alternateRef]);
  assert.notEqual(first.id,second.id);assert.notEqual(first.id,'source-q');assert.notEqual(first.steps[0].id,'source-image');
  assert.notEqual(first.steps[0].mediaId,'shared-media');assert.equal(first.steps[0].mediaId,first.steps.at(-1).mediaId);
  assert.notEqual(first.steps[0].mediaId,second.steps[0].mediaId);
  assert.equal(first.steps[1].duration,5);assert.equal(first.steps[2].duration,15);assert.equal(first.steps.at(-1).caption,'Reveal caption');
  assert.equal(first.price,300);assert.equal(first.answer,'Source answer');assert.equal(first.comment,'Keep private comment');
  assert.deepEqual(first.savedOptions,before.source.current.rounds[0].themes[0].questions[0].savedOptions);
  assert.deepEqual(first.editorExtra,before.source.current.rounds[0].themes[0].questions[0].editorExtra);
  assert.equal(first.info.extension,'opaque extension');assert.deepEqual(first.info.authors,['Question author','Source pack author','Round author','Theme author']);
  assert.deepEqual(first.info.sources,['Question source','Round source','Theme source']);assert.equal(first.source,first.info.sources.join('\n'));
  assert.equal(one.current.author,'Target author');assert.equal(one.changes[0].media.length,1);assert.equal(one.changes[0].ids.length,5);
  const refs=new Map(one.media);
  for(const id of [first.steps[0].mediaId,second.steps[0].mediaId])assert.deepEqual(refs.get(id),imageRef);
  // Real archive export verifies exact neutral image bytes, not just IDs.
  const exported=pack('export',[round('r',[theme('t',[first,second])])],one.current.author);
  const blobs=new Map([...usedMediaIds([exported])].map(id=>{
    assert.equal(refs.get(id).__quizBlob,hash(png));return [id,new Blob([png],{type:refs.get(id).type})];
  }));
  const files=unzipSync(await exportSIQ(exported,blobs)),images=Object.keys(files).filter(name=>name.startsWith('Images/'));
  assert.equal(images.length,2);for(const name of images)assert.deepEqual(Buffer.from(files[name]),png);
  const xml=strFromU8(files['content.xml']);
  for(const text of ['Source pack author','Question source','Round source','<param name="answerDuration">15</param>','Reveal caption','price="300"'])assert.ok(xml.includes(text),text);
});
test('copy theme and round preserve nested object metadata and dormant media, insert nonfinal round before final',()=>{
  const docs=fixture(),before=structuredClone(docs),output=plan(docs,[copyT(),copyR()]);
  const copiedTheme=output.current.rounds[0].themes.at(-1);
  assert.notEqual(copiedTheme.id,'source-t');assert.deepEqual(copiedTheme.info.authors,['Theme author','Source pack author','Round author']);
  assert.deepEqual(copiedTheme.info.sources,['Theme source','Round source']);assert.equal(copiedTheme.questions.length,2);
  const dormant=copiedTheme.questions[1].customRevealSteps[0];
  assert.notEqual(dormant.id,'dormant-image');assert.notEqual(dormant.mediaId,'second-media');
  assert.deepEqual(new Map(output.media).get(dormant.mediaId),before.source.media[1][1]);
  const copiedRound=output.current.rounds[1];assert.equal(output.current.rounds.at(-1).id,'target-final');
  assert.notEqual(copiedRound.id,'source-r');assert.deepEqual(copiedRound.info.authors,['Round author','Source pack author']);
  assert.equal(copiedRound.themes[0].questions[0].price,300);assert.deepEqual(docs,before);
});
test('collision allocator avoids candidate UUIDs already present in target IDs or media index',()=>{
  const docs=fixture(),first=plan(docs,[copyQ()]);
  const candidateQuestionId=first.changes[0].targetId,candidateMediaId=first.changes[0].media[0].newId;
  docs.target.current.rounds[0].themes[0].questions[0].id=candidateQuestionId;
  docs.target.media.push([candidateMediaId,alternateRef]);
  const output=plan(docs,[copyQ()]);
  assert.notEqual(output.changes[0].targetId,candidateQuestionId);assert.notEqual(output.changes[0].media[0].newId,candidateMediaId);
  assert.deepEqual(new Map(output.media).get(candidateMediaId),alternateRef);
});
test('stale later source or invalid later field rejects entire batch and leaves inputs untouched',()=>{
  const docs=fixture(),before=structuredClone(docs),first={op:'setQuestion',questionId:'target-q',fields:{answer:'Changed'}};
  expectError(()=>plan(docs,[first,copyQ('source-q','target-t',2)]),'stale_source',1,409);
  expectError(()=>plan(docs,[copyQ(),{...first,fields:{answer:false}}]),'invalid_field',1);
  expectError(()=>plan(docs,[{...copyQ(),sourceDraftId:'target'}]),'invalid_field');
  expectError(()=>plan(docs,[{...copyQ(),sourceDraftId:'absent'}]),'not_found',0,404);
  assert.deepEqual(docs,before);
});
test('missing source media, invalid descriptor, duplicate stable IDs and injection attempts reject',()=>{
  const docs=fixture();docs.source.media=docs.source.media.filter(([id])=>id!=='shared-media');
  expectError(()=>plan(docs,[copyQ()]),'missing_media',0,409);
  docs.source.media.unshift(['shared-media',{__quizBlob:'../unsafe',type:'image/png'}]);
  expectError(()=>plan(docs,[copyQ()]),'invalid_model');
  const duplicate=fixture();duplicate.source.current.rounds[0].themes[0].questions[1].id='source-q';
  expectError(()=>plan(duplicate,[copyQ()]),'invalid_model');
  expectError(()=>plan(fixture(),[{op:'moveQuestion',questionId:'source-q'}]),'invalid_operation');
  expectError(()=>plan(fixture(),[{...copyQ(),surprise:true}]),'invalid_operation');
  const malicious=JSON.parse('{"op":"setQuestion","questionId":"target-q","fields":{"__proto__":{"unsafe":true}}}');
  expectError(()=>plan(fixture(),[malicious]),'invalid_field');assert.equal({}.unsafe,undefined);
});
test('final and interlude constraints reject incompatible operations instead of silently adjusting prices',()=>{
  const docs=fixture();
  expectError(()=>plan(docs,[copyQ('source-q','final-empty')]),'incompatible_round',0,409);
  const finalCopy=copyQ('source-final-q','final-empty');const result=plan(docs,[finalCopy]);
  assert.equal(pick(result.current,'target-final','final-empty').questions.length,1);
  expectError(()=>plan(docs,[finalCopy,finalCopy]),'incompatible_round',1,409);
  expectError(()=>plan(docs,[copyR('source-final')]),'incompatible_round',0,409);
  expectError(()=>plan(docs,[{op:'setQuestion',questionId:'target-q',fields:{type:'bogus'}}]),'invalid_field');
  docs.target.current.rounds.splice(1,0,round('target-break',[theme('target-break-theme',[q('break-q',50)])],'interlude',{questionPrice:50}));
  docs.source.current.rounds.splice(1,0,round('source-break',[theme('source-break-theme',[q('source-break-q',80)])],'interlude',{questionPrice:80}));
  expectError(()=>plan(docs,[copyQ('source-break-q','target-break-theme')]),'incompatible_round',0,409);
  expectError(()=>plan(docs,[copyT('source-break-theme','target-break')]),'incompatible_round',0,409);
  expectError(()=>plan(docs,[{op:'setQuestion',questionId:'break-q',fields:{price:51}}]),'incompatible_round',0,409);
  const withFinal=fixture();withFinal.target.current.rounds.pop();
  const addFinal=plan(withFinal,[copyR('source-final')]);assert.equal(addFinal.current.rounds.at(-1).type,'final');
});
test('typed answer edits use canonical option label, numeric constraints, and point image without converting formats',()=>{
  const docs=fixture(),existing=pick(docs.target.current).questions[0];
  existing.options=[{label:'A',text:'First'},{label:'B',text:'Second'}];existing.correctOption='A';existing.answer='First';
  const select=plan(docs,[{op:'setQuestion',questionId:'target-q',fields:{correctOption:'B'}}]);
  const selected=pick(select.current).questions[0];assert.equal(selected.correctOption,'B');assert.equal(selected.answer,'Second');assert.deepEqual(selected.options,existing.options);
  expectError(()=>plan(docs,[{op:'setQuestion',questionId:'target-q',fields:{answer:'Free text'}}]),'invalid_field');
  expectError(()=>plan(docs,[{op:'setQuestion',questionId:'target-q',fields:{correctOption:'missing'}}]),'invalid_field');
  delete existing.options;existing.answerType='number';existing.answer='12';existing.answerDeviation='0';
  const numeric=plan(docs,[{op:'setQuestion',questionId:'target-q',fields:{answer:'-42',answerDeviation:'2'}}]);
  assert.equal(pick(numeric.current).questions[0].answer,'-42');
  expectError(()=>plan(docs,[{op:'setQuestion',questionId:'target-q',fields:{answer:'1.5'}}]),'invalid_field');
  existing.answerType='point';existing.answer='';existing.pointDeviation=.05;
  const image=existing.steps.shift();existing.steps.splice(existing.steps.length-1,0,image);
  const pointed=plan(docs,[{op:'setStep',questionId:'target-q',stepId:'target-img',fields:{point:{x:.25,y:.75,ratio:1.6}}},{op:'setQuestion',questionId:'target-q',fields:{pointDeviation:.1}}]);
  const result=pick(pointed.current).questions[0];
  assert.deepEqual(result.steps.at(-2).point,{x:.25,y:.75,ratio:1.6});assert.equal(result.pointDeviation,.1);
  expectError(()=>plan(docs,[{op:'setStep',questionId:'target-q',stepId:'target-img',fields:{point:{x:2,y:.5,ratio:1}}}]),'invalid_field');
});
test('step edits reject invalid timing or changing media IDs and preserve unrelated fields',()=>{
  const docs=fixture();
  for(const fields of [{mediaId:'arbitrary'},{duration:-1},{duration:36000},{value:'not text'},{caption:'Caption',duration:1},{placement:'background'}])
    expectError(()=>plan(docs,[{op:'setStep',questionId:'target-q',stepId:'target-img',fields}]),'invalid_field');
  expectError(()=>plan(docs,[{op:'setStep',questionId:'target-q',stepId:'source-image',fields:{duration:5}}]),'not_found',0,404);
  expectError(()=>plan(docs,[{op:'setAnswerDuration',questionId:'target-q',duration:3.5}]),'invalid_field');
  const edited=plan(docs,[{op:'setStep',questionId:'target-q',stepId:'target-img',fields:{caption:'Caption',duration:2}}]);
  assert.equal(pick(edited.current).questions[0].steps[0].mediaId,'shared-media');assert.equal(pick(edited.current).questions[0].steps[0].caption,'Caption');
});
test('metadata edits reject stale object IDs and do not silently reprice or convert rounds',()=>{
  const docs=fixture();
  expectError(()=>plan(docs,[{op:'setPack',packId:'wrong-pack',fields:{description:'New'}}]),'not_found',0,404);
  expectError(()=>plan(docs,[{op:'setPack',packId:'target-pack',fields:{difficulty:11}}]),'invalid_field');
  expectError(()=>plan(docs,[{op:'setRound',roundId:'target-r',fields:{type:'final'}}]),'invalid_field');
  expectError(()=>plan(docs,[{op:'setTheme',themeId:'target-t',fields:{questions:[]}}]),'invalid_field');
});
test('plan bounds and malformed initial target fail before any mutation',()=>{
  const docs=fixture();
  expectError(()=>plan(docs,[]),'invalid_operation',null);expectError(()=>plan(docs,Array(129).fill(copyQ())),'invalid_operation',null);
  const duplicate=fixture();duplicate.target.current.rounds[0].themes[0].questions[0].steps[1].id='target-img';
  expectError(()=>plan(duplicate,[copyQ()]),'invalid_model',null);
  const dangling=fixture();dangling.target.media=[];expectError(()=>plan(dangling,[copyQ()]),'missing_media',null,409);
});
test('explicitly edited source text stays authoritative without reviving dormant imported source metadata',()=>{
  const docs=fixture(),original=docs.source.current.rounds[0].themes[0].questions[0];
  original.source='Updated source by editor';
  const item=pick(plan(docs,[copyQ()]).current).questions.at(-1);
  assert.deepEqual(item.info.sources,['Question source']);
  assert.equal(item.source,'Updated source by editor\nRound source\nTheme source');
  assert.equal(original.source,'Updated source by editor');assert.deepEqual(original.info.sources,['Question source']);
});
