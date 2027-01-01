'use strict';
const $=q=>document.querySelector(q), $$=q=>[...document.querySelectorAll(q)];
const {core:{invoke},event:{listen},webviewWindow:{getCurrentWebviewWindow}}=window.__TAURI__;
function icon(el,id){
  el.dataset.icon=id;
  el.innerHTML='<svg viewBox="0 0 24 24" aria-hidden="true">'+icons[id]+'</svg>';
}
$$('[data-icon]').forEach(x=>icon(x,x.dataset.icon));
$$('button[data-tip]').forEach(x=>x.setAttribute('aria-label',x.dataset.tip));
const panel=$('#panel'), studio=$('#studio'), prefs=$('#prefs'), editor=$('#editor'), preview=$('#preview'), wave=$('#wave');
let cfg={language:'ru',speechLanguage:'ru',autoUpdates:true,model:'tiny',threads:2,fileThreads:4,standard:true,custom:'',device:'',auto:false,pinned:false,theme:"iris",keys:{},correction:true,learning:true,windowTitle:false,sourceApps:false,sourceWindows:false,sourceTabs:false,sourceCaret:false,learned:[]};
try{Object.assign(cfg,JSON.parse(localStorage.getItem('sona-v1')||'{}'))}catch{}
if(!localStorage.getItem('sona-v1')&&navigator.language.toLowerCase().startsWith('en'))cfg.language='en';
useLanguage(cfg.language);
const names={tiny:'TinyASR',giga:'GigaAM v4'};
function persist(){localStorage.setItem('sona-v1',JSON.stringify(cfg))}
let mode='idle',busy=false,paused=false,finishing=false,dialog=false,result=null,lastFile=null;
let held=null;
const floating=()=>Boolean(held?.external);
let tempThreads=cfg.threads,closeTimer,copyTimer,trace=[],havePreview=false;
const fmt=t=>[...(t>=3600?[Math.floor(t/3600)]:[]),Math.floor(t/60)%60,Math.floor(t)%60].map(v=>String(v).padStart(2,'0')).join(':');
const basename=s=>s.split(/[\\/]/).pop();
const banner=$('#notice');
function notice(message,error=false,title=''){
  clearTimeout(closeTimer);
  const inline=mode==='idle'&&prefs.hidden&&!dialog&&$('#trayMenu').hidden;
  if(inline)studio.prepend(banner);
  else panel.querySelector('header').after(banner);
  const body=el('div','message');
  if(title)body.append(el('strong','',title));
  body.append(el('span','',messageText(message)));
  const close=el('button','tool');
  close.ariaLabel=tr('Закрыть сообщение');close.append(glyph('x'));close.onclick=()=>banner.hidden=true;
  banner.replaceChildren(glyph(title?'mic-off':error?'circle-alert':'check'),body,close);
  banner.classList.toggle('error',error);
  banner.classList.toggle('inline',inline);
  banner.hidden=false;
  if(!error||inline)closeTimer=setTimeout(()=>banner.hidden=true,error?7000:2300);
}
new MutationObserver(changes=>{
  if(changes.some(c=>(c.oldValue!==null)!==banner.hidden))resize();
}).observe(banner,{attributes:true,attributeOldValue:true,attributeFilter:['hidden']});
window.addEventListener('unhandledrejection',event=>notice(event.reason,true));
function draw(){
  if(!prefs.hidden||mode==='result')return;
  let d=window.devicePixelRatio,w=wave.clientWidth,h=wave.clientHeight;
  if(!w||!h)return;
  if(wave.width!==Math.round(w*d)||wave.height!==Math.round(h*d)){
    wave.width=Math.round(w*d);wave.height=Math.round(h*d)
  }
  const c=wave.getContext('2d');c.setTransform(d,0,0,d,0,0);c.clearRect(0,0,w,h);
  const mini=panel.classList.contains('mini'),count=mini?29:91,pad=mini?5:floating()?2:16,step=(w-pad*2)/(count-1),mid=h*.50;
  const skin=getComputedStyle(panel);
  const tick=skin.getPropertyValue("--tick");
  const color=skin.getPropertyValue('--signal');
  for(let i=0;i<count;i++){
    const a=busy?levels[91-count+i]||0:0;
    const mark=(i%5===0);
    const line=busy?2+Math.min(1,a)*(h-(mini||floating()?5:9)):mark?8:4;
    c.fillStyle=a>.024?color:tick;
    c.fillRect(Math.round(pad+i*step)-1,Math.round(mid-line/2),2,Math.round(line));
  }
}
new ResizeObserver(draw).observe(wave);
function setMode(m){
  mode=m;panel.dataset.mode=m;
  $('#inputQuick').hidden=m!=='idle';
  $('#bar').hidden=m!=='file';
  $('#mini').hidden=m!=='live';
  panel.classList.toggle('floating',floating());
  compact(m==='live'&&cfg.mini&&!floating());
  $('#initial').hidden=m!=='idle';$('#live').hidden=m!=='live';$('#processing').hidden=m!=='file';$('#result').hidden=m!=='result';
  $('.paper').hidden=m==='idle';preview.hidden=m==='result';editor.hidden=m!=='result';
  $('#settings').disabled=busy;$('#model').disabled=busy||!prefs.hidden;
  renderSpeech();
  $('#hide').dataset.tip=m==='live'?tr('Завершить запись и скрыть в трей'):tr('Скрыть в трей');
  $('#hide').setAttribute('aria-label',$('#hide').dataset.tip);
  panel.classList.toggle('paused',paused);
  if(m==='idle'){renderSetup();$('#label').textContent=tr('Готово к записи');$('time').textContent='00:00'}
  resize();
}
function compact(on){
  panel.classList.toggle('mini',Boolean(on));
  const b=$('#mini');
  b.dataset.tip=on?tr('Показать текст'):tr('Мини-панель');
  b.setAttribute('aria-label',b.dataset.tip);
  icon($('#mini i'),on?'maximize-2':'minimize-2');
}
$('#mini').onclick=()=>{
  cfg.mini=!cfg.mini;
  compact(cfg.mini);persist();resize();
};
function resize(){
  if(floating())return;
  const extra=banner.hidden||banner.classList.contains('inline')?0:banner.offsetHeight+12;
  const height=(prefs.hidden?({idle:236,live:cfg.mini?62:277,file:277,result:336})[mode]:426)+extra;
  if(!$('#trayMenu').hidden){invoke('resize',{height:248});return}
  if(dialog){invoke('resize',{height:472+extra});return}
  invoke('resize',{height});requestAnimationFrame(draw);
}
async function pin(on){
  await invoke('pin',{value:on});
  cfg.pinned=on;persist();$('#pin').classList.toggle('on',on);$('#pin').setAttribute('aria-pressed',String(on));
}
$('#pin').onclick=()=>pin(!cfg.pinned);
$('#hide').onclick=()=>invoke('hide_panel');
function showResult(r){
  result=r;
  result.base=r.text;
  $('#learnedHint').hidden=true;
  editor.value=r.text;
  resultLabels(r);
  $('#retry').hidden=!r.file;
  icon($('#copy i'),'copy');$('#copy span').textContent=tr('Копировать');
  setMode('result');editor.oninput();
}
function resultLabels(r){
  $('#source').textContent=r.file?names[r.model]+' · '+basename(r.file):names[r.model];
  $('#source').dataset.tip=r.file||tr('Диктовка');
  $('#stats').textContent=fmt(r.seconds)+' · '+(r.file?r.elapsed.toFixed(2).replace('.',language==='ru'?',':'.')+tr(' с'):r.text.split(/\s+/).filter(Boolean).length+tr(' сл.'));
}
editor.oninput=()=>{
  if(!result)return;
  result.text=editor.value;
  $('#copy').disabled=$('#save').disabled=!editor.value.trim();
};
function restore(){
  held=null;
  busy=finishing=paused=false;
  if(result)showResult(result);else setMode('idle');
}
function reset(){
  learnEdits();
  resetMotion();
  result=null;editor.value='';lastFile=null;
  $('#stable').textContent=$('#tentative').textContent='';$('#notice').hidden=true;
  setMode('idle');
}
function pauseStyle(){
  panel.classList.toggle('paused',paused);
  const button=$('#pause');
  button.dataset.tip=paused?tr('Продолжить'):tr('Пауза');button.setAttribute('aria-label',button.dataset.tip);
  icon($('#pause i'),paused?'play':'pause');
  $('#label').textContent=paused?tr('Пауза'):floating()?tr('Диктовка'):tr('Идёт запись');
}
async function start(file=null,hold=null){
  if(dialog||busy||answer||!prefs.hidden)return;
  if(!ready()||transfer){if(!hold?.external)openModels();return}
  learnEdits();
  closeDevice();closeModels();hideTip();
  held=hold;
  $('#notice').hidden=true;busy=true;paused=finishing=havePreview=false;lastFile=file;
  resetMotion();
  $('#stable').textContent='';$('#tentative').textContent=file?tr('Подготовка записи…'):tr('Говорите, здесь появится текст…');
  $('time').textContent='00:00';$('#bar div').style.transform='scaleX(0)';$('#drop').hidden=true;
  $$('#live button,#cancel').forEach(b=>b.disabled=false);pauseStyle();
  $('#label').textContent=file?basename(file):tr('Подключение микрофона…');
  setMode(file?'file':'live');
  const {model,threads,custom,standard,device}=cfg;
  const job={model,threads:file?cfg.fileThreads:threads,custom,standard,device,file,
    sources:{apps:cfg.correction&&cfg.sourceApps,windows:cfg.correction&&cfg.sourceWindows,
      tabs:cfg.correction&&cfg.sourceTabs,caret:cfg.correction&&cfg.sourceCaret&&!!hold?.external},
    profile:{speechLanguage:speechLanguage(),enabled:cfg.correction,windowTitle:cfg.correction&&cfg.windowTitle&&!!hold?.external,
      learned:cfg.correction?cfg.learned:[]}};
  try{
    if(hold){
      const started=await invoke('start_hold',{id:hold.id,job});
      if(!started&&held===hold)restore();
    }else await invoke('start',{job});
  }
  catch(e){restore();await refreshModels();notice(e,true)}
}
function choose(){if(!ready()||transfer)openModels();else openFiles(false)}
async function finish(cancel=false,hidden=false){
  if(!busy||finishing)return;
  finishing=true;$$('#live button,#cancel').forEach(b=>b.disabled=true);
  $('#label').textContent=cancel?tr('Отмена…'):tr('Завершаю…');
  if(!hidden)await invoke('control',{action:cancel?'cancel':'stop'});
}
function toggle(){
  if(capture){assignKey(cfg.keys.record);return}
  if(!$('#confirm').hidden)return;
  if(!$('#trayMenu').hidden)tray(false);
  if(dialog||!prefs.hidden||mode==='file')return;
  if(busy)finish();else start();
}
$('#pause').onclick=async()=>{
  if(await invoke('control',{action:paused?'resume':'pause'})&&busy&&!finishing){paused=!paused;pauseStyle()}
};
$('#finish').onclick=()=>finish();$('#cancel').onclick=$('#abort').onclick=()=>finish(true);
$('#record').onclick=()=>start();$('#file').onclick=choose;$('#again').onclick=reset;
$('#retry').onclick=()=>start(result.file);
$('#save').onclick=()=>openFiles(true);
async function copy(){
  const r=result;
  await invoke('copy_text',{text:editor.value});
  if(result!==r)return;
  icon($('#copy i'),'clipboard-check');$('#copy span').textContent=tr('Скопировано');
  clearTimeout(copyTimer);copyTimer=setTimeout(()=>{icon($('#copy i'),'copy');$('#copy span').textContent=tr('Копировать')},1800);
}
$('#copy').onclick=copy;
document.addEventListener('contextmenu',e=>e.preventDefault());
const events={
  'update-progress':percent=>{updateProgress=percent;renderUpdates()},
  'model-progress':payload=>updateDownload(payload),
  'hold-down'([id,external]){
    if(capture){assignKey(cfg.keys.record);return}
    if(held||answer||mode==='file'||dialog||!prefs.hidden)return;
    if(!$('#trayMenu').hidden)tray(false);
    if(busy){finish();return}
    start(null,{id,external});
  },
  'hold-up'(id){if(held?.id===id)finish(false,true)},
  capturing(){if(!finishing)pauseStyle()},
  level([secs,rms]){
    if(!busy||paused||finishing)return;
    $('time').textContent=fmt(secs);
    trace.copyWithin(0,1);trace[90]=Math.min(1,Math.sqrt(Math.max(0,rms-.00035))*4.2);queueWave();
  },
  progress([pos,total,envelope]){
    if(!busy||finishing)return;
    if(envelope?.length){
      for(let i=0;i<91;i++)trace[i]=envelope[Math.floor(i*envelope.length/91)]/255;
      queueWave();
    }
    $('#bar').hidden=!total;if(total)$('#bar div').style.transform='scaleX('+Math.min(1,pos/total)+')';
    $('time').textContent=total?Math.min(99,Math.floor(100*pos/total))+'%':fmt(pos);
    if(!havePreview)$('#tentative').textContent=tr('Распознаю речь…');
  },
  words([text,stable]){
    if(!busy||(!text&&!havePreview))return;
    renderWords(text,stable);
    havePreview=true;
  },
  complete([seconds,elapsed,cancelled,error,token,delivery]){
    if(!busy||(token&&token!==held?.id))return;
    const external=floating(),text=finalText();
    busy=paused=finishing=false;held=null;
    if(cancelled||!text){
      restore();
      if(!cancelled){
        if(error){refreshModels();notice(error,true)}
        else notice(lastFile?tr('Проверьте звуковую дорожку файла.'):tr('Проверьте микрофон и громкость записи.'),true,tr('Речь не распознана'));
      }
      return;
    }
    showResult({text,seconds,elapsed,file:lastFile,model:cfg.model});
    if(!external)revealLastWords();
    if(error)notice(tr('Получена часть текста. ')+messageText(error),true);
    else if(delivery)notice(delivery,true);
    else if(!external&&!lastFile&&cfg.auto)copy();
  },
  tuck(){
    if(updating)return;
    if(mode==='live')finish(false,true);
    if(answer)answer(false);
    clearTransient();
    if(!$('#trayMenu').hidden)tray(false);
    if(dialog)closeFiles();
    if(!prefs.hidden)settings(false);
  },
  tray(open){if(!updating)tray(open)},
  toggle,choose
};
async function init(){
  await Promise.all(Object.entries(events).map(([name,cb])=>listen(name,e=>cb(e.payload))));
  await getCurrentWebviewWindow().onDragDropEvent(({payload})=>{
    if(updating||busy||answer||dialog||!prefs.hidden||!$('#trayMenu').hidden)return;
    $('#drop').hidden=!['enter','over'].includes(payload.type);
    if(payload.type==='drop'&&payload.paths.length){
      if(payload.paths.length===1)start(payload.paths[0]);else notice(tr('Перетащите один файл'),true)
    }
  });
  await refreshModels();if(cfg.pinned)await pin(true);
  await document.fonts.ready;
  await invoke('present');
  startUpdates();
  if(ready())await registerKeys();
  draw();
}
document.addEventListener('DOMContentLoaded',()=>init().catch(async e=>{await invoke('present');notice(e,true)}));
