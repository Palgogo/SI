// SI measures distance in units of image height, multiplying the horizontal delta by the stored ratio.
export const pointRadius=q=>Math.max(.02,q.pointDeviation??.05);
export function pointImage(q){
 const index=q.steps.findIndex(s=>s.type==='answer'),s=q.steps[index-1];
 return s?.type==='image'&&(!s.placement||s.placement==='screen')?s:null;
}
export function pointAnswerError(q){
 if(q.answerType!=='point')return '';
 const image=pointImage(q);
 if(!image)return 'Последним шагом перед ответом должно быть изображение';
 if(!image.mediaId)return 'Загрузите изображение для указания точки';
 const point=image.point;
 if(!point||![point.x,point.y].every(n=>Number.isFinite(n)&&n>=0&&n<=1))return 'Укажите правильную точку на изображении';
 if(!Number.isFinite(point.ratio)||point.ratio<=0)return 'Укажите точку заново, чтобы уточнить пропорции изображения';
 if(!Number.isFinite(q.pointDeviation)||q.pointDeviation<0)return 'Укажите допустимый радиус';
 return '';
}
export function pointAt(x,y,width,height){
 const clamp=n=>Math.max(0,Math.min(1,n));
 return {x:clamp(x),y:clamp(y),ratio:width/height};
}
export function readPoint(q,answer,rawDeviation){
 const decimal=value=>/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(value.trim())?Number(value):NaN;
 const parts=answer.split(',').map(decimal);
 if(parts.length!==2&&parts.length!==3)throw Error('Для точки нужны координаты X, Y и необязательное соотношение сторон.');
 const image=pointImage(q);
 if(!image)throw Error('Для указания точки нужно изображение перед ответом игроков.');
 const [x,y,ratio=1]=parts;
 image.point={x,y,ratio};
 q.pointDeviation=decimal(rawDeviation);
 q.answerType='point';
 q.answer='';
 const error=pointAnswerError(q);if(error)throw Error(error);
}
export function pointValue(q){
 const {x,y,ratio}=pointImage(q).point;
 return [x,y,ratio].join(',');
}
export function pointMarker(point,radius){
 if(!point)return '';
 const {x,y,ratio}=point;
 return `<span class="studio-point-zone" aria-hidden="true" style="left:${100*x}%;top:${100*y}%;width:${200*radius/ratio}%;height:${200*radius}%"></span>`;
}
