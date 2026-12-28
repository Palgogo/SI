// The workspace server owns locking, target revision checks, blob existence,
// persistence and history. This pure helper never mutates any input snapshot.
import {createHash} from 'node:crypto';
import {isDeepStrictEqual} from 'node:util';
import {answerFormat,catSettings,catSettingsError,isAnswerInteger,questionType,questionTypes,roundOrderError,selectOption,validQuestionPrice} from './web/model.js';
import {pointAnswerError,pointImage} from './web/point.js';

const MAX_OPS=128, MAX_TEXT=1024*1024, MAX_ID=256;
const SHA256=/^[a-f0-9]{64}$/, ROUND_TYPES=['standard','interlude','final'];
export class WorkspaceOperationError extends Error {
  constructor(code,message,status=400,operationIndex=null) {
    super(message); this.name='WorkspaceOperationError'; this.code=code; this.status=status; this.operationIndex=operationIndex;
  }
}
function fail(code,message,status=400){throw new WorkspaceOperationError(code,message,status);}
const own=(v,k)=>Object.hasOwn(v,k);
const record=v=>Boolean(v&&typeof v==='object'&&!Array.isArray(v)&&[Object.prototype,null].includes(Object.getPrototypeOf(v)));
const clone=v=>structuredClone(v);
const validId=v=>typeof v==='string'&&v.length>0&&v.length<=MAX_ID&&!/[\x00-\x1f\x7f]/.test(v);
const validRevision=v=>Number.isSafeInteger(v)&&v>=0;
const validDuration=v=>Number.isInteger(v)&&v>=0&&v<=35999;
const validText=v=>typeof v==='string'&&v.length<=MAX_TEXT;
function requireId(v,field){if(!validId(v))fail('invalid_field','Invalid '+field);return v;}
function exactKeys(v,required,optional=[],code='invalid_operation'){
  if(!record(v)||required.some(k=>!own(v,k))||Object.keys(v).some(k=>!required.includes(k)&&!optional.includes(k)))fail(code,'Missing or unsupported fields');
}
function fields(v,allowed){exactKeys(v,[],allowed,'invalid_field');if(!Object.keys(v).length)fail('invalid_field','No fields to update');}
function requireText(v,field){if(!validText(v))fail('invalid_field',field+' must be a string no longer than 1 MiB');}
function validateSnapshot(doc){
  if(!record(doc)||!validId(doc.id)||!validRevision(doc.revision)||!own(doc,'current')||!own(doc,'media')||!own(doc,'merge'))fail('invalid_model','Invalid workspace draft');
}
function indexMedia(entries){
  if(!Array.isArray(entries))fail('invalid_model','Invalid draft media index');
  const media=new Map();
  for(const entry of entries){
    if(!Array.isArray(entry)||entry.length!==2||!validId(entry[0])||media.has(entry[0])||
       !record(entry[1])||!own(entry[1],'__quizBlob')||typeof entry[1].__quizBlob!=='string'||!SHA256.test(entry[1].__quizBlob)||
       !own(entry[1],'type')||typeof entry[1].type!=='string'||entry[1].type.length>200)
      fail('invalid_model','Invalid or duplicate media identifier');
    media.set(entry[0],entry[1]);
  }
  return media;
}
function questionSteps(q){
  if(!Array.isArray(q.steps)||(own(q,'customRevealSteps')&&!Array.isArray(q.customRevealSteps)))fail('invalid_model','Invalid question steps');
  return [...q.steps,...(q.customRevealSteps||[])];
}
// Only editor object IDs are remapped; opaque metadata is copied verbatim.
function walkEntity(kind,item,visit){
  if(!record(item))fail('invalid_model','Invalid editor object');
  visit(kind,item);
  if(kind==='round'){
    if(!Array.isArray(item.themes))fail('invalid_model','Invalid round themes');
    for(const t of item.themes)walkEntity('theme',t,visit);
  }else if(kind==='theme'){
    if(!Array.isArray(item.questions))fail('invalid_model','Invalid theme questions');
    for(const q of item.questions)walkEntity('question',q,visit);
  }else if(kind==='question'){
    for(const s of questionSteps(item))walkEntity('step',s,visit);
  }
}
function indexPack(pack){
  if(!record(pack)||!validId(pack.id)||!Array.isArray(pack.rounds))fail('invalid_model','Draft does not contain an editor pack');
  const ids=new Set([pack.id]),rounds=new Map(),themes=new Map(),questions=new Map();
  const add=item=>{
    if(!record(item)||!validId(item.id)||ids.has(item.id))fail('invalid_model','Missing or duplicate editor object identifier');
    ids.add(item.id);
  };
  for(const round of pack.rounds){
    add(round);
    if(!ROUND_TYPES.includes(round.type)||!Array.isArray(round.themes))fail('invalid_model','Invalid round type or themes');
    rounds.set(round.id,{round});
    for(const theme of round.themes){
      add(theme);
      if(!Array.isArray(theme.questions))fail('invalid_model','Invalid theme questions');
      themes.set(theme.id,{round,theme});
      for(const question of theme.questions){
        add(question);questions.set(question.id,{round,theme,question});
        for(const step of questionSteps(question))add(step);
      }
    }
  }
  if(roundOrderError(pack.rounds))fail('incompatible_round','Final must be the only final round and must be last',409);
  return {ids,rounds,themes,questions};
}
function lookup(index,id,label){
  requireId(id,label+'Id');if(!index.has(id))fail('not_found',label+' not found',404);return index.get(id);
}
function validateQuestionContext(question,round){
  const type=questionType(question);
  if(typeof type!=='string'||!own(questionTypes,type))fail('invalid_field','Unsupported question type');
  if(round.type==='final'&&type!=='simple')fail('incompatible_round','Final questions use the ordinary question type',409);
  if(round.type!=='final'&&!validQuestionPrice(question.price))fail('invalid_field','Question price must be an integer from 0 to 2147483647');
  if(round.type==='interlude'&&(!validQuestionPrice(round.questionPrice)||question.price!==round.questionPrice))
    fail('incompatible_round','Interlude questions must keep the round price',409);
  if(type==='bagcat'&&catSettingsError(catSettings(question)))fail('invalid_field','Invalid secret-question settings');
}
// Drafts may be incomplete while edited. Validate structural constraints, not
// every unrelated clue or answer's export readiness.
function validateRound(round,{copied=false}={}){
  if(round.type==='final'&&round.themes.some(t=>copied?t.questions.length!==1:t.questions.length>1))
    fail('incompatible_round','A final theme may contain only one question',409);
  if(round.type==='interlude'&&!validQuestionPrice(round.questionPrice))fail('incompatible_round','Invalid interlude price',409);
  for(const t of round.themes)for(const q of t.questions)validateQuestionContext(q,round);
}
// Traverse all authored values, including dormant custom reveal data and any
// future nested media references. Unknown fields are retained, never flattened.
function visitMediaIds(root,visit){
  const stack=[{value:root,depth:0}];let nodes=0;
  while(stack.length){
    const {value,depth}=stack.pop();
    if(++nodes>1_000_000||depth>100)fail('invalid_model','Draft exceeds nesting or node limit');
    if(!value||typeof value!=='object')continue;
    if(own(value,'mediaId')&&value.mediaId!==null&&value.mediaId!==''&&value.mediaId!==undefined){
      if(!validId(value.mediaId))fail('invalid_model','Invalid referenced media identifier');
      visit(value,value.mediaId);
    }
    for(const child of Object.values(value))stack.push({value:child,depth:depth+1});
  }
}
function validateReferences(pack,media){
  visitMediaIds(pack,(_value,id)=>{if(!media.has(id))fail('missing_media','Referenced media is missing from the draft',409);});
}
// Deterministic collision-safe UUIDs make dry-run/apply agree at the same
// revisions. A successful transaction changes the target revision.
function makeAllocator(doc,used){
  return (operationIndex,kind,sourceId,sourceRevision,original)=>{
    for(let salt=0;salt<1024;salt++){
      const digest=createHash('sha256').update(JSON.stringify([doc.id,doc.revision,operationIndex,kind,sourceId,sourceRevision,original,salt])).digest();
      digest[6]=(digest[6]&15)|80;digest[8]=(digest[8]&63)|128;
      const hex=digest.subarray(0,16).toString('hex');
      const id=[hex.slice(0,8),hex.slice(8,12),hex.slice(12,16),hex.slice(16,20),hex.slice(20)].join('-');
      if(!used.has(id)){used.add(id);return id;}
    }
    fail('id_collision','Could not allocate a fresh identifier',409);
  };
}
function ancestryInfo(pack,parents){
  const authors=[],sources=[];
  if(own(pack,'author')&&typeof pack.author!=='string')fail('invalid_model','Invalid source package author');
  if(typeof pack.author==='string'&&pack.author.trim())authors.push(pack.author);
  for(const parent of [pack,...parents]){
    const info=parent.info;if(!info)continue;
    if(!record(info))fail('invalid_model','Invalid source attribution');
    for(const [key,list] of [['authors',authors],['sources',sources]]){
      if(!own(info,key))continue;
      if(!Array.isArray(info[key])||info[key].some(v=>typeof v!=='string'))fail('invalid_model','Invalid source attribution');
      list.push(...info[key]);
    }
  }
  return {authors,sources};
}
function preserveAncestry(item,kind,provenance){
  if(!provenance.authors.length&&!provenance.sources.length)return;
  if(item.info!==undefined&&!record(item.info))fail('invalid_model','Invalid copied attribution');
  const info=item.info||{};
  const add=(key,values)=>{
    if(!values.length)return;
    if(own(info,key)&&(!Array.isArray(info[key])||info[key].some(v=>typeof v!=='string')))fail('invalid_model','Invalid copied attribution');
    const existing=info[key]||[];
    info[key]=[...existing,...new Set(values.filter(v=>!existing.includes(v)))];
  };
  add('authors',provenance.authors);
  if(kind==='question'&&provenance.sources.length){
    // If the user edited source text, q.source is authoritative in export.
    // Keep the old info list rather than reviving stale attribution.
    if(own(info,'sources')&&(!Array.isArray(info.sources)||info.sources.some(v=>typeof v!=='string')))fail('invalid_model','Invalid copied attribution');
    const saved=info.sources||[],current=item.source??'';
    if(typeof current!=='string')fail('invalid_model','Invalid copied question source');
    if(current===saved.join('\n')){
      add('sources',provenance.sources);item.source=info.sources.join('\n');
    }else{
      const existing=current?[current]:[];
      item.source=[...existing,...new Set(provenance.sources.filter(v=>!existing.includes(v)&&!current.split('\n').includes(v)))].join('\n');
    }
  }else add('sources',provenance.sources);
  item.info=info;
}
function sourceSnapshot(target,operation,getDraft){
  requireId(operation.sourceDraftId,'sourceDraftId');
  if(!validRevision(operation.sourceRevision))fail('invalid_field','Invalid sourceRevision');
  if(operation.sourceDraftId===target.id)fail('invalid_field','Cross-pack copy requires a separate source draft');
  const source=getDraft(operation.sourceDraftId);
  if(!source)fail('not_found','Source draft not found',404);
  validateSnapshot(source);
  if(source.id!==operation.sourceDraftId)fail('invalid_model','Source draft identity mismatch');
  if(source.revision!==operation.sourceRevision)fail('stale_source','Source draft changed; reload its revision',409);
  return {doc:source,index:indexPack(source.current),media:indexMedia(source.media)};
}
function copyEntity({target,operation,operationIndex,getDraft,index,media,allocate}){
  const source=sourceSnapshot(target,operation,getDraft);
  let kind,item,parents,sourceRound,targetRound,destination,insert;
  if(operation.op==='copyQuestion'){
    kind='question';
    const from=lookup(source.index.questions,operation.questionId,'question'),to=lookup(index.themes,operation.targetThemeId,'target theme');
    item=from.question;parents=[from.round,from.theme];sourceRound=from.round;targetRound=to.round;destination=to.theme.id;
    if(targetRound.type==='final'&&to.theme.questions.length!==0)fail('incompatible_round','Target final theme already contains a question',409);
    insert=copy=>to.theme.questions.push(copy);
  }else if(operation.op==='copyTheme'){
    kind='theme';
    const from=lookup(source.index.themes,operation.themeId,'theme'),to=lookup(index.rounds,operation.targetRoundId,'target round');
    item=from.theme;parents=[from.round];sourceRound=from.round;targetRound=to.round;destination=targetRound.id;
    if(targetRound.type==='final'&&item.questions.length!==1)fail('incompatible_round','A copied final theme must contain exactly one question',409);
    insert=copy=>targetRound.themes.push(copy);
  }else{
    kind='round';
    const from=lookup(source.index.rounds,operation.roundId,'round');
    item=from.round;parents=[];sourceRound=item;destination=target.current.id;
    if(item.type==='final'&&target.current.rounds.some(r=>r.type==='final'))fail('incompatible_round','Target draft already contains a final round',409);
    validateRound(item,{copied:true});
    insert=copy=>{const final=target.current.rounds.findIndex(r=>r.type==='final');target.current.rounds.splice(final<0?target.current.rounds.length:final,0,copy);};
  }
  if(targetRound){
    if(sourceRound.type!==targetRound.type)fail('incompatible_round','Copy requires matching round types',409);
    if(targetRound.type==='interlude'&&sourceRound.questionPrice!==targetRound.questionPrice)fail('incompatible_round','Interlude prices differ; copy would change authored prices',409);
    walkEntity(kind,item,(entityKind,node)=>{
      if(entityKind==='question'){validateQuestionContext(node,sourceRound);validateQuestionContext(node,targetRound);}
    });
  }
  const copy=clone(item),ids=[],mediaChanges=[],remappedMedia=new Map();
  const newId=(kind,old)=>allocate(operationIndex,kind,source.doc.id,source.doc.revision,old);
  walkEntity(kind,copy,(entityKind,node)=>{
    const oldId=node.id;node.id=newId(entityKind,oldId);ids.push({kind:entityKind,oldId,newId:node.id});
  });
  visitMediaIds(copy,(value,oldId)=>{
    if(!source.media.has(oldId))fail('missing_media','Source copy references missing media',409);
    if(!remappedMedia.has(oldId)){
      const id=newId('media',oldId),ref=clone(source.media.get(oldId));
      remappedMedia.set(oldId,id);media.set(id,ref);mediaChanges.push({oldId,newId:id,hash:ref.__quizBlob});
    }
    value.mediaId=remappedMedia.get(oldId);
  });
  preserveAncestry(copy,kind,ancestryInfo(source.doc.current,parents));
  insert(copy);
  if(targetRound)validateRound(targetRound);
  return {op:operation.op,sourceDraftId:source.doc.id,sourceRevision:source.doc.revision,sourceId:item.id,targetId:copy.id,destinationId:destination,ids,media:mediaChanges};
}

const QUESTION_FIELDS=['type','price','answer','alternatives','wrong','comment','source','cat','correctOption','answerDeviation','pointDeviation','completionMode'];
const STEP_FIELDS=['value','duration','wait','placement','caption','point'];
function patchCat(question,patch){
  fields(patch,['theme','selectionMode','showBeforeTransfer','price']);
  const previous=catSettings(question);
  if(!record(previous)||!record(previous.price))fail('invalid_model','Invalid existing secret-question settings');
  const cat=clone(previous);
  if(own(patch,'theme'))requireText(patch.theme,'cat.theme');
  if(own(patch,'selectionMode')&&!['any','exceptCurrent'].includes(patch.selectionMode))fail('invalid_field','Invalid cat.selectionMode');
  if(own(patch,'showBeforeTransfer')&&typeof patch.showBeforeTransfer!=='boolean')fail('invalid_field','cat.showBeforeTransfer must be boolean');
  if(own(patch,'price')){
    fields(patch.price,['minimum','maximum','step']);
    for(const value of Object.values(patch.price))if(!validQuestionPrice(value))fail('invalid_field','Invalid cat price');
    cat.price={...cat.price,...patch.price};
  }
  for(const key of ['theme','selectionMode','showBeforeTransfer'])if(own(patch,key))cat[key]=patch[key];
  if(catSettingsError(cat))fail('invalid_field','Invalid secret-question settings');
  question.cat=cat;
}
function diff(before,after){
  return [...new Set([...Object.keys(before),...Object.keys(after)])]
    .filter(field=>own(before,field)!==own(after,field)||!isDeepStrictEqual(before[field],after[field]))
    .map(field=>({field,beforeExists:own(before,field),before:own(before,field)?clone(before[field]):null,
      afterExists:own(after,field),after:own(after,field)?clone(after[field]):null}));
}
function patchQuestion(index,operation){
  fields(operation.fields,QUESTION_FIELDS);
  const {round,question}=lookup(index.questions,operation.questionId,'question');
  const before=clone(question),patch=operation.fields;
  if(own(patch,'type')){
    if(typeof patch.type!=='string'||!own(questionTypes,patch.type))fail('invalid_field','Unsupported question type');
    question.type=patch.type;
  }
  if(own(patch,'price')){
    if(!validQuestionPrice(patch.price))fail('invalid_field','Invalid question price');
    if(round.type==='final'&&patch.price!==0)fail('incompatible_round','Final questions use hidden stakes, not a face value',409);
    question.price=patch.price;
  }
  if(own(patch,'cat')){
    if(questionType(question)!=='bagcat')fail('invalid_field','cat requires a secret question');
    patchCat(question,patch.cat);
  }
  if(own(patch,'completionMode')){
    if(questionType(question)!=='forAll'||!['all','firstCorrect'].includes(patch.completionMode))fail('invalid_field','completionMode requires a forAll question');
    if(patch.completionMode==='all')delete question.completionMode;else question.completionMode=patch.completionMode;
  }
  const format=answerFormat(question);
  if(own(patch,'correctOption')){
    if(format!=='select'||!Array.isArray(question.options)||!validId(patch.correctOption))fail('invalid_field','correctOption requires an existing select label');
    if(question.options.some(o=>!record(o)||typeof o.label!=='string'||typeof o.text!=='string'))fail('invalid_model','Invalid existing select options');
    const matches=question.options.map((o,i)=>o.label===patch.correctOption?i:-1).filter(i=>i!==-1);
    if(matches.length!==1||!question.options[matches[0]].text.trim())fail('invalid_field','Select label is missing, ambiguous or empty');
    selectOption(question,matches[0]);
  }
  if(own(patch,'answer')){
    requireText(patch.answer,'answer');
    if(format==='select'||format==='point')fail('invalid_field','Edit the correct option or point, not the derived answer');
    if(format==='number'&&!isAnswerInteger(patch.answer))fail('invalid_field','Invalid numeric answer');
    question.answer=patch.answer;
  }
  for(const key of ['alternatives','wrong','comment','source']){
    if(!own(patch,key))continue;
    requireText(patch[key],key);
    if(['alternatives','wrong'].includes(key)&&format!=='text'&&patch[key]!=='')fail('invalid_field',key+' requires a text answer');
    question[key]=patch[key];
  }
  if(own(patch,'answerDeviation')){
    if(format!=='number'||typeof patch.answerDeviation!=='string'||!isAnswerInteger(patch.answerDeviation,0))fail('invalid_field','answerDeviation requires a nonnegative integer string for a number answer');
    question.answerDeviation=patch.answerDeviation;
  }
  if(own(patch,'pointDeviation')){
    if(format!=='point'||!Number.isFinite(patch.pointDeviation)||patch.pointDeviation<0)fail('invalid_field','pointDeviation requires a nonnegative finite point radius');
    question.pointDeviation=patch.pointDeviation;
  }
  validateQuestionContext(question,round);
  if(round.type==='final'||round.type==='interlude')validateRound(round);
  return {op:operation.op,questionId:question.id,fields:diff(before,question)};
}
function patchStep(index,operation){
  fields(operation.fields,STEP_FIELDS);
  const {question}=lookup(index.questions,operation.questionId,'question');
  requireId(operation.stepId,'stepId');
  const step=questionSteps(question).find(st=>st.id===operation.stepId);
  if(!step)fail('not_found','Step not found in this question',404);
  const before=clone(step),patch=operation.fields;
  if(own(patch,'value')){
    requireText(patch.value,'value');
    if(step.type!=='text')fail('invalid_field','Only text steps have editable text');
    step.value=patch.value;
  }
  if(own(patch,'caption')){
    requireText(patch.caption,'caption');
    if(step.type!=='image')fail('invalid_field','Only images have captions');
    step.caption=patch.caption;
  }
  if(own(patch,'duration')){
    if(!validDuration(patch.duration))fail('invalid_field','Duration must be an integer from 0 to 35999 seconds');
    step.duration=patch.duration;
  }
  if(own(patch,'wait')){
    if(step.type==='answer'||typeof patch.wait!=='boolean')fail('invalid_field','wait requires a content step and boolean value');
    step.wait=patch.wait;
  }
  if(own(patch,'placement')){
    const allowed=step.type==='text'?['screen','replic']:step.type==='audio'?['screen','background']:['image','video'].includes(step.type)?['screen']:[];
    if(!allowed.includes(patch.placement))fail('invalid_field','Invalid placement for this step');
    step.placement=patch.placement;
  }
  if(own(patch,'point')){
    exactKeys(patch.point,['x','y','ratio'],[],'invalid_field');
    const {x,y,ratio}=patch.point;
    if(question.answerType!=='point'||pointImage(question)!==step||
      ![x,y].every(n=>Number.isFinite(n)&&n>=0&&n<=1)||!Number.isFinite(ratio)||ratio<=0)
      fail('invalid_field','point requires normalized coordinates on the point-answer image');
    if(step.point!==undefined&&!record(step.point))fail('invalid_model','Invalid existing point');
    step.point={...(step.point||{}),x,y,ratio};
    if(pointAnswerError(question))fail('invalid_field','Invalid point-answer settings');
  }
  if(step.type==='image'&&step.caption!==undefined&&typeof step.caption!=='string')fail('invalid_model','Invalid existing image caption');
  if(step.type==='image'&&step.caption?.trim()&&step.duration===1)fail('invalid_field','A captioned image needs at least two seconds or zero for default timing');
  return {op:operation.op,questionId:question.id,stepId:step.id,fields:diff(before,step)};
}
function patchAnswerDuration(index,operation){
  const {question}=lookup(index.questions,operation.questionId,'question');
  const markers=question.steps.filter(s=>s.type==='answer');
  if(markers.length!==1)fail('invalid_field','Answer duration requires exactly one answer marker');
  const marker=markers[0],before=clone(marker);
  if(!validDuration(operation.duration))fail('invalid_field','Duration must be an integer from 0 to 35999 seconds');
  marker.duration=operation.duration;
  return {op:operation.op,questionId:question.id,stepId:marker.id,fields:diff(before,marker)};
}
// Metadata edits are deliberately narrow: changing round types or pricing
// would require rebuilding game semantics, and is not an implicit side effect.
function patchMetadata(pack,index,operation){
  let item,idKey,allowed;
  if(operation.op==='setPack'){
    requireId(operation.packId,'packId');
    if(operation.packId!==pack.id)fail('not_found','Pack not found in this draft',404);
    item=pack;idKey='packId';allowed=['name','author','description','difficulty','language'];
  }else if(operation.op==='setRound'){
    item=lookup(index.rounds,operation.roundId,'round').round;idKey='roundId';allowed=['name'];
  }else{
    item=lookup(index.themes,operation.themeId,'theme').theme;idKey='themeId';allowed=['name'];
  }
  fields(operation.fields,allowed);
  const before={};
  for(const [key,value] of Object.entries(operation.fields)){
    if(key==='difficulty'){
      if(!Number.isInteger(value)||value<1||value>10)fail('invalid_field','Difficulty must be an integer from 1 to 10');
    }else requireText(value,key);
    if(own(item,key))before[key]=clone(item[key]);
    item[key]=value;
  }
  const after=Object.fromEntries(Object.keys(operation.fields).map(key=>[key,item[key]]));
  return {op:operation.op,[idKey]:item.id,fields:diff(before,after)};
}
const OP_FIELDS={
  setQuestion:['questionId','fields'],setStep:['questionId','stepId','fields'],
  setAnswerDuration:['questionId','duration'],
  copyQuestion:['sourceDraftId','sourceRevision','questionId','targetThemeId'],
  copyTheme:['sourceDraftId','sourceRevision','themeId','targetRoundId'],
  copyRound:['sourceDraftId','sourceRevision','roundId'],
  setPack:['packId','fields'],setTheme:['themeId','fields'],setRound:['roundId','fields'],
};
/** Return a proposed target doc and private changes, without I/O.
 * @param {{target: object, operations: object[], getDraft: (id:string)=>object|null}} args
 */
export function applyWorkspaceOperations({target,operations,getDraft}){
  validateSnapshot(target);
  if(!Array.isArray(operations)||!operations.length||operations.length>MAX_OPS||typeof getDraft!=='function')
    fail('invalid_operation','Provide one to 128 operations and a source draft resolver');
  const working=clone(target);
  let index=indexPack(working.current);
  const media=indexMedia(working.media);
  validateReferences(working.current,media);
  const used=new Set([...index.ids,...media.keys()]),allocate=makeAllocator(working,used);
  const changes=[];
  for(const [operationIndex,operation] of operations.entries()){
    try{
      if(!record(operation)||typeof operation.op!=='string'||!own(OP_FIELDS,operation.op))fail('invalid_operation','Unsupported operation');
      exactKeys(operation,['op',...OP_FIELDS[operation.op]]);
      let change;
      if(operation.op==='setQuestion')change=patchQuestion(index,operation);
      else if(operation.op==='setStep')change=patchStep(index,operation);
      else if(operation.op==='setAnswerDuration')change=patchAnswerDuration(index,operation);
      else if(['setPack','setRound','setTheme'].includes(operation.op))change=patchMetadata(working.current,index,operation);
      else{
        change=copyEntity({target:working,operation,operationIndex,getDraft,index,media,allocate});
        index=indexPack(working.current);
      }
      changes.push({operationIndex,...change});
    }catch(error){
      if(error instanceof WorkspaceOperationError&&error.operationIndex===null)error.operationIndex=operationIndex;
      throw error;
    }
  }
  validateReferences(working.current,media);
  return {current:working.current,media:[...media],merge:working.merge,changes};
}
