import {unzipSync} from './vendor/fflate.js';
import {archiveDiagnosticWarnings,compatibilityNotice} from './import-archive-diagnostics.js';
export {inspectArchiveDiagnostics} from './import-archive-diagnostics.js';
const escape=value=>String(value??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const safeCount=value=>Number.isSafeInteger(value)&&value>=0?value:0;
const array=value=>Array.isArray(value)?value:[];

// Count the imported copy, not the original archive. Cleared items remain on the
// board, but their contents are disclosed separately in the review summary.
export function summarizeImport(result){
 const rounds=array(result?.pack?.rounds),themes=rounds.flatMap(round=>array(round?.themes));
 const media=result?.media;
 return {rounds:rounds.length,themes:themes.length,questions:themes.reduce((count,theme)=>count+array(theme?.questions).length,0),media:safeCount(media?.size??media?.length)};
}
// Read the central directory only; the importer performs all actual validation.
// A malformed archive still follows the original import error path. This optional
// diagnostic never inflates additional media or turns a valid import into a failure.
export function countArchiveMediaEntries(bytes){
 let count=0,entries=0;
 try{
  unzipSync(bytes,{filter:file=>{
   if(++entries>10000)throw Error('Archive entries limit');
   const path=file.name.replace(/\\/g,'/').replace(/^\.\//,'').split('/').map(part=>{try{return decodeURIComponent(part);}catch{return part;}}).join('/');
   if(/^(images|audio|video)\//i.test(path)&&!path.endsWith('/'))count++;
   return false;
  }});
  return count;
 }catch{return null;}
}
export function archiveMediaWarning(result,sourceMediaCount){
 if(!Number.isSafeInteger(sourceMediaCount)||sourceMediaCount<0)return null;
 const omitted=sourceMediaCount-summarizeImport(result).media;
 return omitted>0?`Медиафайлов в исходном архиве: ${sourceMediaCount}. Не перенесено в черновик: ${omitted} (не используются вопросами или очищены при проверке). Они остаются в исходном файле.`:null;
}
// Compatibility choices before creating a draft. Routine rewriting of generated
// container/editor details is still disclosed, but does not force an extra
// confirmation when reimporting a pack exported by this editor.
export function importCompatibilityWarnings(result,archiveDiagnostics){
 return [archiveMediaWarning(result,archiveDiagnostics?.sourceMediaCount),...archiveDiagnosticWarnings(archiveDiagnostics,{includeAdvisory:false})].filter(Boolean);
}
function importSummaryHTML(result){
 const {rounds,themes,questions,media}=summarizeImport(result);
 return `<dl class="import-summary" aria-label="Содержимое импортируемого черновика"><div><dt>Раунды</dt><dd>${rounds}</dd></div><div><dt>Темы</dt><dd>${themes}</dd></div><div><dt>Вопросы</dt><dd>${questions}</dd></div><div><dt>Медиафайлы</dt><dd>${media}</dd></div></dl>`;
}
export function importReviewWarnings(summary){
 const repaired=safeCount(summary?.repairedQuestions),questions=safeCount(summary?.clearedQuestions),rounds=safeCount(summary?.clearedRounds);
 return [repaired&&`Исправлено вопросов: ${repaired}. Проверьте изменённые правила.`,questions&&`Очищено вопросов: ${questions}. Их места на табло сохранены.`,rounds&&`Очищено раундов: ${rounds}. Темы и места вопросов сохранены.`].filter(Boolean);
}
function issuesOf(error){
 const issues=array(error?.issues).filter(issue=>issue&&typeof issue==='object');
 return issues.length?issues:[{location:'Файл',message:error?.message||'Не удалось прочитать файл.'}];
}
export function importReportHTML(error,filename,{interactive=false,revision=0,notice='',outcome=''}={}){
 const issues=issuesOf(error);
 return `<p class="dialog-description">Не удалось открыть «${escape(filename)}». Найдено причин: ${issues.length}.</p>${notice?`<p class="import-review-notice ${outcome==='failure'?'is-failure':'is-success'}" role="status">${escape(notice)}</p>`:''}${notice?`<p class="dialog-description">Осталось ошибок импорта: ${issues.length}.</p>`:''}<ol class="import-problems" aria-label="Причины отказа импорта">${issues.map((issue,index)=>`<li data-problem-key="${escape(JSON.stringify([issue.target?.key||issue.location,issue.code,issue.message]))}"><strong>${escape(issue.location)}</strong><p>${escape(issue.message)}</p>${interactive?`<div class="import-problem-actions"><button type="button" class="primary import-repair-button" data-action="import-repair" data-index="${index}" data-revision="${escape(revision)}">Исправить</button><button type="button" class="secondary import-clear-button" data-action="import-clear" data-index="${index}" data-revision="${escape(revision)}" ${issue.target?'':`disabled title="Не удалось определить вопрос или раунд"`}>Очистить</button><span>${issue.target?.kind==='question'?'Очистка удалит содержимое вопроса':issue.target?.kind==='round'?'Очистка удалит содержимое всех вопросов раунда':'Структура пака недоступна'}</span></div>`:''}</li>`).join('')}</ol><p class="dialog-description">Существующие черновики не заменены. ${interactive?'Исправляйте или очищайте проблемы по одной. После устранения всех ошибок появится кнопка «Открыть пак»: новая копия сохранится как отдельный черновик. Очистка оставляет пустые вопросы для заполнения; исходный файл не меняется.':'Проверьте исходный файл и повторите импорт.'}</p>`;
}

export function importReadyHTML(state,filename){
 const cleared=safeCount(state.summary?.clearedQuestions)||safeCount(state.summary?.clearedRounds),warnings=[...importReviewWarnings(state.summary),archiveMediaWarning(state.result,state.sourceMediaCount??state.archiveDiagnostics?.sourceMediaCount),...archiveDiagnosticWarnings(state.archiveDiagnostics)].filter(Boolean);
 return `<p class="dialog-description">«${escape(filename)}»</p><section class="import-review-notice is-success" role="status"><strong>Проблем импорта больше нет</strong><p>${escape(state.notice||'Пак проверен и готов к открытию.')}</p></section><p class="dialog-description import-ready-description">Проверка пройдена. Теперь можно открыть пак в редакторе.</p>${importSummaryHTML(state.result)}${warnings.length?`<ul class="import-summary-warnings" aria-label="Изменения при импорте">${warnings.map(warning=>`<li>${escape(warning)}</li>`).join('')}</ul>`:''}${cleared?'<p class="dialog-description">Очищенные вопросы остались пустыми. Их нужно заполнить перед экспортом.</p>':''}<p class="dialog-description import-compatibility-notice">${escape(compatibilityNotice)}</p><p class="dialog-description">Открытие создаст отдельный черновик. Существующие черновики и исходный файл не изменятся.</p>`;
}

const stages={
 reading:{number:1,title:'Читаем файл',detail:'Загружаем архив в память браузера.'},
 validating:{number:2,title:'Проверяем содержимое',detail:'Проверяем структуру пака, типы вопросов и медиа.'},
 review:{number:2,title:'Нужна проверка импорта',detail:'Откройте отчёт с причинами и выберите, как их обработать.'},
 uploading:{number:3,title:'Сохраняем медиа на NUC',detail:'Загружаем новые файлы; существующие не дублируем.'},
 saving:{number:4,title:'Создаём черновик',detail:'Записываем проверенный пак на сервер. Не закрывайте страницу.'}
};
function installStyles(){
 if(document.querySelector('link[data-import-status-style]'))return;
 const link=document.createElement('link');link.rel='stylesheet';link.href=new URL('./import-status.css',import.meta.url).href;link.dataset.importStatusStyle='';document.head.append(link);
}
function node(tag,className,text){const value=document.createElement(tag);if(className)value.className=className;if(text!==undefined)value.textContent=text;return value;}

// Kept outside #app: rendering the editor or another package never erases a
// pending upload, and an asynchronous completion cannot modify a newer report.
// This UI never changes imported data. The caller reports actual durable success.
export function createImportStatus(filename){
 installStyles();
 document.querySelectorAll('[data-import-status]').forEach(item=>item.remove());
 const card=node('section','import-status');card.dataset.importStatus='';card.setAttribute('aria-label','Отчёт об импорте пака');card.dataset.phase='reading';
 const heading=node('div','import-status-heading');
 const label=node('div','import-status-label','Импорт пака');
 const dismiss=node('button','import-status-dismiss','×');dismiss.type='button';dismiss.setAttribute('aria-label','Закрыть отчёт импорта');dismiss.hidden=true;dismiss.addEventListener('click',()=>dispose());heading.append(label,dismiss);card.append(heading);
 const name=node('p','import-status-name',String(filename??''));card.append(name);
 const live=node('div','import-status-live');live.setAttribute('role','status');live.setAttribute('aria-live','polite');live.setAttribute('aria-atomic','true');
 const stage=node('p','import-status-title'),detail=node('p','import-status-detail');live.append(stage,detail);card.append(live);
 const progress=node('progress','import-status-progress');progress.max=4;progress.setAttribute('aria-label','Ход импорта');card.append(progress);
 const summary=node('div','import-status-summary');summary.hidden=true;card.append(summary);document.body.append(card);
 let terminal=false,disposed=false;
 const active=()=>!disposed&&card.isConnected&&!terminal;
 function hideProgress(){progress.hidden=true;progress.removeAttribute('value');}
 function update(phase,{done,total,detail:message}={}){
  if(!active()||!Object.hasOwn(stages,phase))return;
  const item=stages[phase];card.dataset.phase=phase;stage.textContent=`${item.number} / 4 · ${item.title}`;
  const validTotal=Number.isSafeInteger(total)&&total>=0,validDone=Number.isSafeInteger(done)&&done>=0;
  const count=phase==='review'&&validTotal?`Причин: ${total}. `:phase==='uploading'&&validTotal?`Файлы: ${validDone?Math.min(done,total):0} / ${total}. `:'';
  detail.textContent=count+(message?String(message):item.detail);
  progress.hidden=phase==='review';
  if(phase==='uploading'&&validTotal){progress.max=total||1;progress.value=total?Math.min(validDone?done:0,total):1;progress.setAttribute('aria-label','Количество сохранённых медиафайлов');}
  else{progress.max=4;progress.removeAttribute('value');progress.setAttribute('aria-label','Ход импорта');}
 }
 function complete(result,{summary:reviewSummary,sourceMediaCount,archiveDiagnostics,warnings=[]}={}){
  if(!active())return;
  terminal=true;card.dataset.phase='complete';dismiss.hidden=false;hideProgress();
  stage.textContent='Пак сохранён на NUC';detail.textContent='Открыт новый черновик. Другие паки и исходный файл не изменены.';
  summary.hidden=false;summary.innerHTML=importSummaryHTML(result);
  const items=[...importReviewWarnings(reviewSummary),archiveMediaWarning(result,sourceMediaCount??archiveDiagnostics?.sourceMediaCount),...archiveDiagnosticWarnings(archiveDiagnostics),...array(warnings).map(String)].filter(Boolean);
  if(items.length){const warningTitle=node('p','import-status-warning-title','Проверьте изменения');const list=node('ul','import-summary-warnings');list.setAttribute('aria-label','Изменения при импорте');for(const item of items)list.append(node('li','',item));summary.append(warningTitle,list);}
  summary.append(node('p','import-compatibility-notice',compatibilityNotice));
 }
 function fail(error){
  if(!active())return;
  terminal=true;card.dataset.phase='failed';dismiss.hidden=false;hideProgress();const issues=issuesOf(error);
  stage.textContent='Не удалось открыть пак';detail.textContent=`Причин: ${issues.length}. Проверьте отчёт об ошибках. Существующие паки не заменены.`;
  summary.hidden=false;const list=node('ul','import-summary-warnings');list.setAttribute('aria-label','Причины ошибки импорта');
  // The dialog contains the full review; keep the persistent card compact, but
  // never turn a single real failure into a generic success or empty message.
  for(const issue of issues.slice(0,3))list.append(node('li','',`${issue?.location?`${issue.location}: `:''}${issue?.message||'Не удалось прочитать файл.'}`));
  if(issues.length>3)list.append(node('li','',`Ещё причин: ${issues.length-3}. См. полный отчёт.`));summary.append(list);
 }
 function dispose(){if(disposed)return;disposed=true;card.remove();}
 update('reading');return {update,complete,fail,dispose};
}
