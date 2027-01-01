'use strict';
const speechPopup=$('#speechPopup'),speechQuery=$('#speechQuery');
let speechTarget=null,expandedLanguages=false,activeOption=null;
const speechNames=new Map();
const variants={
  'ar-Levantine':['Левантийский','Levantine'],'ar-Gulf':['Персидский залив','Gulf'],
  'ku-Kurmanji':['Курманджи','Kurmanji'],'ku-Sorani':['Сорани','Sorani'],
  'no-Bokmål':['Букмол','Bokmål'],'no-Nynorsk':['Нюнорск','Nynorsk'],
  'uz-Latin-Russian':['Латиница и русский','Latin and Russian']
};
const displays=new Map();
function display(code,locale){
  const key=locale+'/'+code;
  if(speechNames.has(key))return speechNames.get(key);
  const base=code.split(/[-_]/)[0],variant=variants[code];
  let label=code;
  try{
    if(!displays.has(locale))displays.set(locale,new Intl.DisplayNames(locale,{type:'language',languageDisplay:'standard'}));
    label=displays.get(locale).of(variant?base:code.replace('_','-'));
    if(variant)label+=' · '+variant[locale==='ru'?0:1];
    if(locale==='ru')label=label[0].toUpperCase()+label.slice(1);
  }catch{}
  speechNames.set(key,label);
  return label;
}
function speechName(code){
  return ({en:'English',ru:'Русский',uk:'Українська'})[code]||display(code,language);
}
function availableSpeech(model,code){
  const info=inventory[model];
  return info?.languages.includes(code)||info?.packs.some(p=>p.installed&&p.codes.includes(code));
}
function speechKeyName(){return cfg.model==='giga'?'gigaLanguage':'speechLanguage'}
function speechLanguage(settings=cfg){
  const code=settings[speechKeyName()];
  return availableSpeech(cfg.model,code)?code:'ru';
}
function renderSpeech(){
  const quick=$('#speechQuick'),code=speechLanguage();
  quick.hidden=!ready()||!prefs.hidden||busy||!!transfer&&!transfer.pack;
  $('#speechQuick span').textContent=code.split(/[-_]/)[0].toUpperCase();
  quick.ariaLabel=quick.dataset.tip=tr('Сменить язык речи')+' · '+speechName(code);
  const current=speechLanguage(draft);
  $('#speechName').textContent=current==='en'?'English':display(current,language);
  $('#speechField').disabled=!ready()||!!transfer&&!transfer.pack;
}
function closeSpeech(focus=false){
  const target=speechTarget;
  if(!target)return;
  speechTarget=null;activeOption=null;
  speechPopup.hidden=true;
  speechQuery.ariaExpanded=target.ariaExpanded='false';
  speechQuery.removeAttribute('aria-activedescendant');
  if(focus)target.focus({preventScroll:true});
}
function openSpeech(target){
  if(speechTarget===target){closeSpeech(true);return}
  if(!ready()||busy||dialog||answer||transfer&&!transfer.pack)return;
  closeDevice();closeModels();hideTip();
  speechTarget=target;expandedLanguages=false;
  speechPopup.hidden=false;
  target.ariaExpanded=speechQuery.ariaExpanded='true';
  speechPopup.classList.toggle('inPrefs',target.id==='speechField');
  speechPopup.style.top=Math.round(target.getBoundingClientRect().bottom+5)+'px';
  speechQuery.value='';
  drawLanguages();
  (transfer?.pack?$('#packProgress'):speechQuery).focus({preventScroll:true});
}
function matchText(value){
  return value.trim().toLowerCase().normalize('NFD').replace(/\p{M}/gu,'').replace(/[_-]/g,' ');
}
function matchesSpeech(code,query){
  if(!query)return true;
  return [code,speechName(code),display(code,'en'),display(code,'ru'),display(code,code.split(/[-_]/)[0])]
    .some(label=>matchText(label).includes(query));
}
function setActive(button){
  activeOption?.classList.remove('active');
  activeOption=button||null;
  if(!button){speechQuery.removeAttribute('aria-activedescendant');return}
  button.classList.add('active');
  speechQuery.setAttribute('aria-activedescendant',button.id);
  if(button.closest('#speechRows'))button.scrollIntoView({block:'nearest'});
}
function drawLanguages(){
  const info=inventory[cfg.model],query=matchText(speechQuery.value);
  const pins=$('#speechPins'),rows=$('#speechRows'),more=$('#moreSpeech');
  pins.replaceChildren();rows.replaceChildren();setActive(null);
  const selected=speechLanguage(speechTarget.id==='speechField'?draft:cfg);
  const options=info.languages.map(code=>({code}));
  for(const pack of info.packs)if(expandedLanguages||pack.installed){
    for(const code of pack.codes)options.push({code,pack});
  }
  const collator=new Intl.Collator(language);
  const filtered=options.slice(2).filter(({code})=>matchesSpeech(code,query));
  filtered.sort((a,b)=>Number(!!a.pack&&!a.pack.installed)-Number(!!b.pack&&!b.pack.installed)
    ||collator.compare(speechName(a.code),speechName(b.code)));
  let first;
  for(const {code,pack} of [...options.slice(0,2),...filtered]){
    const pinned=code==='en'||code==='ru',download=pack&&!pack.installed;
    const name=speechName(code),b=el('button','speechOption');
    b.dataset.speech=code;b.id='lang-'+code;b.tabIndex=-1;
    b.setAttribute('role','option');b.ariaSelected=String(selected===code);
    b.append(el('span','',name));
    if(download)b.append(el('small','',sizeLabel(pack.size)),glyph('download'));
    else if(selected===code)b.append(glyph('check'));
    if(!first&&matchesSpeech(code,query))first=b;
    b.onclick=()=>chooseSpeech(code,pack);
    if(pinned){pins.append(b);continue}
    const line=el('div','speechLine');line.append(b);
    if(pack?.installed){
      const remove=el('button','forgetPack');
      remove.dataset.tip=remove.ariaLabel=tr('Удалить языковой пакет')+' · '+sizeLabel(pack.size);
      remove.append(glyph('trash-2'));
      remove.onclick=()=>chooseSpeech(code,pack,true);
      line.append(remove);
    }
    rows.append(line);
  }
  more.hidden=expandedLanguages||!info.packs.some(p=>!p.installed);
  if(!first)rows.append(el('div','noSpeech',tr('Нет совпадений')));
  rows.hidden=!rows.childElementCount;
  rows.scrollTop=0;
  if(query)setActive(first);
  renderPackProgress();
}
function renderPackProgress(){
  const working=!!transfer?.pack;
  $('#packProgress').hidden=!working;
  $('#speechFind').hidden=$('#speechList').hidden=working;
  if(!working)return;
  $('#speechQuick span').textContent=(transfer.percent||0)+'%';
  $('#moreSpeech').hidden=true;
  $('#packProgress span').textContent=speechName(transfer.code)+' · '+(transfer.remove?tr('Удаление…'):(transfer.percent||0)+'%');
  $('#packProgress').disabled=transfer.remove||transfer.cancelling;
}
async function chooseSpeech(code,pack,remove=false){
  if(transfer||!speechTarget||answer)return;
  const target=speechTarget,fromSettings=target.id==='speechField';
  closeSpeech(true);hideTip();
  if(pack&&(remove||!pack.installed)){
    const label=tr(remove?'Удалить языковой пакет':'Скачать языковой пакет');
    const summary=pack.codes.map(speechName).join(', ');
    const title=label+' · '+sizeLabel(pack.size)+'? '+(summary.length>105?speechName(code)+' · '+pack.codes.length:summary);
    if(!await confirmAction(title,tr(remove?'Удалить':'Скачать'))){
      if(target.getClientRects().length&&document.hasFocus())openSpeech(target);
      return;
    }
    const task={id:pack.id,code,pack,remove,percent:0,cancelling:false};
    transfer=task;renderModels();renderUpdates();openSpeech(target);
    let error;
    try{await invoke('manage_model',{model:pack.id,remove})}catch(e){error=String(e)}
    finally{
      closeSpeech();transfer=null;await refreshModels();renderUpdates();
    }
    if(task.quit)return invoke('quit');
    if(error){if(error!=='cancelled')notice(error,true);return}
    if(remove){
      if(fromSettings&&!availableSpeech('tiny',draft.speechLanguage))draft.speechLanguage='ru';
      renderSpeech();return;
    }
    if((fromSettings&&prefs.hidden)||!availableSpeech(cfg.model,code))return;
  }
  if(fromSettings)draft[speechKeyName()]=code;
  else{cfg[speechKeyName()]=code;persist()}
  renderSpeech();
}
function speechKey(e){
  if(e.key==='Tab'){
    const stops=[speechQuery,...speechPopup.querySelectorAll('button:not([tabindex="-1"]):enabled')].filter(n=>n.getClientRects().length);
    const index=stops.indexOf(e.target)+(e.shiftKey?-1:1);
    if(stops[index]){e.preventDefault();stops[index].focus()}
    else closeSpeech(true);
    return;
  }
  if(e.isComposing||transfer||e.target!==speechQuery)return;
  const choices=[...speechPopup.querySelectorAll('[data-speech]')];
  if(e.key==='Enter'){
    e.preventDefault();(activeOption||(!speechQuery.value&&choices.find(b=>b.ariaSelected==='true')))?.click();return;
  }
  if(!['ArrowDown','ArrowUp'].includes(e.key))return;
  e.preventDefault();
  const i=choices.indexOf(activeOption),step=e.key==='ArrowDown'?1:-1;
  setActive(choices[i<0?(step===1?0:choices.length-1):(i+step+choices.length)%choices.length]);
}
for(const target of [$('#speechQuick'),$('#speechField')]){
  target.onclick=()=>openSpeech(target);
  target.onkeydown=e=>{
    if(e.key==='ArrowDown'){e.preventDefault();e.stopPropagation();openSpeech(target)}
  };
}
speechQuery.oninput=drawLanguages;
$('#moreSpeech').onclick=()=>{expandedLanguages=true;drawLanguages();speechQuery.focus()};
$('#packProgress').onclick=()=>{
  if(!transfer?.pack||transfer.remove)return;
  transfer.cancelling=true;renderPackProgress();invoke('cancel_download');
};
document.addEventListener('pointerdown',e=>{
  if(!e.target.closest('#speechQuick,#speechField,#speechPopup'))closeSpeech();
});
window.addEventListener('blur',()=>closeSpeech());
