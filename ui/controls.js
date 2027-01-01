'use strict';
const themes=['iris','blue','plum'],tabs=['general','keysPage','dict','memoryPage','appPage'];
const defaultKeys={record:'Ctrl+Alt+Space',pause:'Ctrl+Shift+KeyP',mini:'Ctrl+Shift+KeyM',file:'Ctrl+KeyO',save:'Ctrl+KeyS'};
const actions={record:'Удерживать для ввода',pause:'Пауза и продолжение',mini:'Мини-панель',file:'Открыть файл',save:'Сохранить текст'};
cfg.keys={...defaultKeys,...cfg.keys};
if(!themes.includes(cfg.theme))cfg.theme='iris';
let capture=null,draft={},currentTab=0,registered=false,deviceTarget=null,listId=0,tipTimer,answer=null;
const el=(tag,cls='',str='')=>{const e=document.createElement(tag);e.className=cls;e.textContent=str;return e};
function glyph(id){const i=el('i');icon(i,id);return i}
function slide(group,index){
  group.style.setProperty('--at',index);
  [...group.children].forEach((b,i)=>{
    b.classList.toggle('on',i===index);
    b.setAttribute(b.getAttribute('role')==='tab'?'aria-selected':'aria-pressed',String(i===index));
  });
}
function skin(id){
  document.documentElement.dataset.skin=id;slide($('#themes'),themes.indexOf(id));draw();
}
function threads(n){tempThreads=n;slide($('#threads'),n-1)}
function tab(n){
  stopCapture();closeDevice();currentTab=n;slide($('.tabs'),n);
  tabs.forEach((id,i)=>$('#'+id).hidden=i!==n);
  $('#notice').hidden=true;
}
$$('.tabs button').forEach((b,n)=>{b.onclick=()=>tab(n);b.setAttribute('aria-controls',tabs[n])});
$$('#threads button').forEach((b,n)=>b.onclick=()=>threads(n+1));
$$('#fileThreads button').forEach((b,n)=>b.onclick=()=>{draft.fileThreads=n+1;slide($('#fileThreads'),n)});
$$('#themes button').forEach(b=>b.onclick=()=>{draft.theme=b.dataset.theme;skin(draft.theme)});
$$('#speechLanguages button').forEach((b,n)=>b.onclick=()=>{
  draft.speechLanguage=b.dataset.speech;
  slide($('#speechLanguages'),n);
});
function setSwitch(b,v){b.setAttribute('aria-checked',String(v))}
$$('.switch').forEach(b=>b.onclick=()=>setSwitch(b,b.getAttribute('aria-checked')!=='true'));
$$('.slider').forEach(group=>group.onkeydown=e=>{
  if(!['ArrowLeft','ArrowRight'].includes(e.key))return;
  e.preventDefault();
  const buttons=[...group.children],i=buttons.indexOf(e.target);
  const target=buttons[(i+(e.key==='ArrowRight'?1:-1)+buttons.length)%buttons.length];
  target.focus();target.click();
});
function settings(show){
  if(updating||busy||dialog)return;
  clearTransient();
  prefs.hidden=!show;studio.hidden=show;$('#settings').classList.toggle('on',show);$('#model').disabled=show;
  if(show){
    learnEdits();
    draft={language:cfg.language,speechLanguage:cfg.speechLanguage,theme:cfg.theme,device:cfg.device,keys:{...cfg.keys},fileThreads:cfg.fileThreads,learned:cfg.learned.slice()};
    slide($('#fileThreads'),cfg.fileThreads-1);
    loadMemory();
    setSwitch($('#autoUpdates'),cfg.autoUpdates);
    slide($('#languages'),language==='en'?1:0);
    $('#speechLanguages').hidden=cfg.model==='giga';
    $('#gigaLanguage').hidden=cfg.model!=='giga';
    slide($('#speechLanguages'),speechLanguage()==='en'?1:0);
    renderUpdates();
    if(availableVersion)currentTab=4;
    tab(currentTab);threads(cfg.threads);skin(cfg.theme);setSwitch($('#auto'),cfg.auto);setSwitch($('#standard'),cfg.standard);
    $('#custom').value=cfg.custom;renderKeys();deviceLabel();
  }else{if(language!==cfg.language)previewLanguage(cfg.language);skin(cfg.theme);$('#settings').focus({preventScroll:true})}
  renderSpeech();
  resize();
}
$('#settings').onclick=()=>settings(prefs.hidden);$('#back').onclick=()=>settings(false);
$('#apply').onclick=()=>saveSettings(true);
async function saveSettings(close){
  if(capture){notice(tr('Нажмите сочетание или Esc'));return}
  const vals={...draft,autoUpdates:$('#autoUpdates').ariaChecked==='true',...memoryOptions(),threads:tempThreads,custom:$('#custom').value.trim(),standard:$('#standard').ariaChecked==='true',auto:$('#auto').ariaChecked==='true'};
  const btn=$('#apply');btn.disabled=true;
  try{
    try{await invoke('validate',{custom:vals.custom,standard:vals.standard})}catch(e){tab(2);throw e}
    if(ready()&&(vals.keys.record!==cfg.keys.record||!registered)){
      try{await invoke('bind',{combo:vals.keys.record});registered=true}
      catch(e){tab(1);throw e}
    }
    const changed=vals.autoUpdates!==cfg.autoUpdates;
    Object.assign(cfg,vals);persist();deviceLabel();renderHint();
    if(changed)scheduleUpdates();
    if(close)settings(false);
    return true;
  }catch(e){notice(e,true)}finally{btn.disabled=false}
};
function deviceLabel(){
  $('#deviceName').textContent=draft.device||tr('Системный по умолчанию');
  $('#inputQuick span').textContent=cfg.device||tr('Системный микрофон');
}
function closeDevice(){
  listId++;$('#devices').hidden=true;deviceTarget=null;
  $('#device').ariaExpanded=$('#inputQuick').ariaExpanded='false';
}
async function deviceMenu(button){
  if(deviceTarget===button){closeDevice();return}
  closeModels();closeDevice();deviceTarget=button;
  const id=++listId,box=$('#devices'),quick=button.id==='inputQuick';
  box.style.top=quick?'':(button.getBoundingClientRect().bottom+4)+'px';
  box.classList.toggle('quick',quick);button.ariaExpanded='true';box.hidden=false;
  box.replaceChildren(el('div','empty',tr('Поиск микрофонов…')));
  const current=quick?cfg.device:draft.device;
  let devices=[];
  try{devices=await invoke('devices')}catch{notice(tr('Не удалось получить список микрофонов'),true)}
  if(id!==listId)return;
  box.replaceChildren();
  for(const name of new Set(['',...devices,...(current?[current]:[])])){
    const b=el('button');b.setAttribute('role','option');b.ariaSelected=String(current===name);
    b.disabled=!!name&&!devices.includes(name);
    b.append(glyph('mic'),el('span','',name?(b.disabled?tr('Недоступен · '):'')+name:tr('Системный по умолчанию')),glyph('check'));
    b.onclick=()=>{
      if(quick){cfg.device=name;persist()}else draft.device=name;
      deviceLabel();closeDevice();button.focus({preventScroll:true});
    };
    box.append(b);
  }
  const selected=box.querySelector('[aria-selected=true]:enabled')||box.querySelector('button');
  selected.focus({preventScroll:true});box.scrollTop=Math.max(0,selected.offsetTop-48);
}
for(const button of [$('#device'),$('#inputQuick')])button.onclick=()=>deviceMenu(button);
document.addEventListener('pointerdown',e=>{
  if(!e.target.closest('#devices,#device,#inputQuick'))closeDevice();
  if(capture&&!e.target.closest('#bindings'))stopCapture();
  hideTip();
});
window.addEventListener('blur',()=>{closeDevice();stopCapture();hideTip()});
function keyCaps(target,combo){
  target.replaceChildren();
  if(!combo){target.textContent=tr('Не задано');return}
  const legends={Space:tr('Пробел'),Backquote:'`',Comma:',',Period:'.',Slash:'/',Minus:'-',Equal:'=',BracketLeft:'[',BracketRight:']',Backslash:'\\',Semicolon:';',Quote:"'",PageDown:'PgDn',PageUp:'PgUp'};
  for(const part of combo.split('+'))target.append(el('kbd','',legends[part]||part.replace(/^Key|^Digit/,'')));
}
function renderHint(){
  const hint=$('#keys');
  keyCaps(hint,cfg.keys.record);hint.hidden=!registered||!cfg.keys.record;
  $('#record').classList.toggle('long',cfg.keys.record.length>15);
  $('#record').ariaLabel=tr('Записать')+(hint.hidden?'':' '+cfg.keys.record);
}
async function registerKeys(){
  try{await invoke('bind',{combo:cfg.keys.record});registered=true}
  catch{registered=false;notice(tr('Горячая клавиша занята. Измените её в настройках.'),true)}
  renderHint();
}
function renderKeys(){
  for(const b of $$('#bindings button')){
    const name=b.dataset.action,active=capture===name;
    b.firstElementChild.textContent=tr(actions[name]);
    b.classList.toggle('capturing',active);
    const out=b.lastElementChild;
    if(active)out.textContent=tr('Нажмите клавиши');
    else keyCaps(out,draft.keys[name]);
  }
  $('#keyHelp').textContent=capture?tr('Esc — отмена, Backspace — убрать'):'';
}
function stopCapture(){
  if(!capture)return;
  capture=null;renderKeys();
}
for(const [id,title] of Object.entries(actions)){
  const b=el('button','row binding');b.dataset.action=id;b.append(el('span','',tr(title)),el('span','keyCombo'));
  b.onclick=()=>{capture=capture===id?null:id;renderKeys();$('#notice').hidden=true};
  $('#bindings').append(b);
}
$('#defaults').onclick=()=>{draft.keys={...defaultKeys};capture=null;renderKeys()};
function physicalKey(e){
  if(e.code && !['Unidentified','Process'].includes(e.code))return e.code;
  // WebView2 can omit the scan code for virtual and accessibility keyboards.
  const v=e.keyCode;
  if(v>=65&&v<=90)return 'Key'+String.fromCharCode(v);
  if(v>=48&&v<=57)return 'Digit'+String.fromCharCode(v);
  if(v>=112&&v<=123)return 'F'+(v-111);
  if(/^[a-zA-Z]$/.test(e.key))return 'Key'+e.key.toUpperCase();
  if(/^[0-9]$/.test(e.key))return 'Digit'+e.key;
  return ({32:'Space',186:'Semicolon',187:'Equal',188:'Comma',189:'Minus',190:'Period',191:'Slash',192:'Backquote',219:'BracketLeft',220:'Backslash',221:'BracketRight',222:'Quote'})[v]||(e.key===' '?'Space':e.key);
}
function comboFor(e){
  if(e.metaKey)return '';
  const c=physicalKey(e);
  if(!/^(Key[A-Z]|Digit[0-9]|Space|F([1-9]|1[0-2])|Enter|Home|End|PageUp|PageDown|Insert|Backquote|Comma|Period|Slash|Minus|Equal|BracketLeft|BracketRight|Backslash|Semicolon|Quote)$/.test(c))return '';
  const mods=[e.ctrlKey?'Ctrl':'',e.altKey?'Alt':'',e.shiftKey?'Shift':''].filter(Boolean);
  if(!e.ctrlKey&&!e.altKey&&!/^F\d/.test(c))return '';
  return [...mods,c].join('+');
}
function assignKey(combo){
  if(!capture)return;
  if(combo&&Object.entries(draft.keys).some(([k,v])=>k!==capture&&v===combo)){
    $('#keyHelp').textContent=tr('Уже назначено другому действию');return
  }
  draft.keys[capture]=combo;stopCapture();
}
function hideTip(){clearTimeout(tipTimer);$('#tooltip').hidden=true}
function tipFor(b){
  hideTip();
  if(!b||b.disabled)return;
  tipTimer=setTimeout(()=>{
    if(!b.getClientRects().length)return;
    const t=$('#tooltip'),r=b.getBoundingClientRect();
    t.hidden=false;t.textContent=b.dataset.tip;
    t.style.left=Math.max(6,Math.min(innerWidth-t.offsetWidth-6,r.x+(r.width-t.offsetWidth)/2))+'px';
    t.style.top=(r.bottom+36<innerHeight?r.bottom+6:Math.max(3,r.y-t.offsetHeight-6))+'px';
  },540)
}
document.addEventListener('pointerover',e=>tipFor(e.target.closest('[data-tip]')));
document.addEventListener('pointerout',hideTip);
document.addEventListener('focusin',e=>{if(e.target.matches(':focus-visible'))tipFor(e.target.closest('[data-tip]'))});
document.addEventListener('focusout',hideTip);
// Dedicated regions start a move only. No implicit maximize command on double click.
document.addEventListener('mousedown',e=>{
  if(e.button!==0||!e.target.closest('[data-drag]')||e.target.closest('button,input,textarea'))return;
  e.preventDefault();if(e.detail!==1)return;
  getCurrentWebviewWindow().startDragging().catch(()=>{});
});
function clearTransient(){
  closeDevice();closeModels();stopCapture();hideTip();$('#drop').hidden=true;$('#notice').hidden=true;
}
function confirmAction(label,action){
  $('#confirm span').textContent=label;$('#yes').textContent=action;
  $('#confirm').hidden=false;$('#no').focus();
  return new Promise(resolve=>{answer=ok=>{answer=null;$('#confirm').hidden=true;resolve(ok)}});
}
$('#no').onclick=()=>answer?.(false);$('#yes').onclick=()=>answer?.(true);
function tray(open){
  if(answer)answer(false);
  const keepWarning=!open&&!banner.hidden&&banner.classList.contains('error');
  clearTransient();
  if(keepWarning)banner.hidden=false;
  $('#trayMenu').hidden=!open;
  panel.classList.toggle('tray',open);
  $('#trayRecord span').textContent=busy&&mode==='live'?tr('Завершить диктовку'):tr('Начать диктовку');
  $('#trayRecord').disabled=dialog||mode==='file'||!prefs.hidden;
  $('#trayFile').disabled=busy||dialog||!prefs.hidden||!ready()||!!transfer;
  if(!busy&&(!ready()||transfer))$('#trayRecord span').textContent=tr('Управление моделями');
  $('#trayMenu').inert=!open;
  for(const item of $$('header,#studio,#prefs,#files'))item.inert=open;
  resize();
}
$('#trayOpen').onclick=$('#dismissTray').onclick=()=>tray(false);
$('#trayRecord').onclick=()=>{tray(false);toggle()};
$('#trayFile').onclick=()=>{tray(false);choose()};
$('#trayExit').onclick=async()=>{
  if(transfer){
    if(await confirmAction(tr('Прервать установку модели и выйти из Sona?'),tr('Выйти'))){
      if(!transfer)return invoke('quit');
      transfer.quit=true;
      await invoke('cancel_download');
    }
    return;
  }
  if(!(busy||result)||await confirmAction(busy?tr('Прервать распознавание и выйти?'):tr('Выйти из Sona? Текст в окне будет закрыт.'),tr('Выйти')))invoke('quit');
};
document.addEventListener('keydown',e=>{
  if(updating){e.preventDefault();return}
  hideTip();
  if(answer){
    if(e.key==='Escape'){e.preventDefault();answer(false)}
    else if(e.key==='Tab'){e.preventDefault();(document.activeElement===$('#yes')?$('#no'):$('#yes')).focus()}
    return;
  }
  if(capture){
    e.preventDefault();if(e.repeat)return;
    if(e.key==='Escape'||e.key==='Tab'){stopCapture();return}
    if(physicalKey(e)==='Backspace'){assignKey('');return}
    if(/^(Alt|Shift|Control|Meta)/.test(physicalKey(e)))return;
    const combo=comboFor(e);
    if(!combo||['Alt+F4','Alt+Space','Ctrl+Alt+Delete','F12'].includes(combo))$('#keyHelp').textContent=tr('Попробуйте Ctrl или Alt и букву');
    else assignKey(combo);
    return;
  }
  if(e.key==='Escape'){
    e.preventDefault();
    if(!$('#trayMenu').hidden)tray(false);
    else if(!$('#devices').hidden){const b=deviceTarget;closeDevice();b?.focus()}
    else if(!$('#models').hidden){closeModels();$('#model').focus()}
    else if(dialog)closeFiles();
      else if(!prefs.hidden&&currentTab===3&&!$('#contextSources').hidden)sourcesView(false);
    else if(!prefs.hidden)settings(false);
    else if(busy){if(mode==='live')finish()}
    else invoke('hide_panel');
    return;
  }
  const popup=$$('.popup').find(x=>!x.hidden);
  if(popup){
    if(['ArrowUp','ArrowDown','Home','End'].includes(e.key)){
      e.preventDefault();
      const bs=[...popup.querySelectorAll('button:enabled')],n=bs.length;
      const i=bs.indexOf(document.activeElement);
      if(n)bs[e.key==='Home'?0:e.key==='End'?n-1:(i+(e.key==='ArrowDown'?1:-1)+n)%n].focus();
      return;
    }
    if(e.key==='Tab'){closeDevice();closeModels()}
  }
  const combo=comboFor(e);
  if(combo&&prefs.hidden&&!dialog&&$('#trayMenu').hidden){
    const action=Object.keys(actions).find(id=>cfg.keys[id]===combo);
    if(action&&action!=='record'){
      e.preventDefault();if(e.repeat)return;
      if(action==='file')choose();
      if(action==='save'&&mode==='result')$('#save').click();
      if(mode==='live'&&(action==='pause'||action==='mini'))$('#'+action).click();
      return;
    }
  }
  if(e.key==='F5'||(e.ctrlKey&&['KeyR','KeyP','Equal','Minus','Digit0'].includes(e.code)))e.preventDefault();
});
skin(cfg.theme);deviceLabel();renderHint();
