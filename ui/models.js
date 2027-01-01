'use strict';
const menu=$('#models');
const descriptions={tiny:'Русский и английский',giga:'Связная русская речь'};
let inventory={}, transfer=null;
const ready=()=>!!inventory[cfg.model]?.installed;
const sizeLabel=bytes=>Math.round(bytes/1048576)+tr(' МиБ');

function speechLanguage(){
  return cfg.model==='tiny'&&cfg.speechLanguage==='en'?'en':'ru';
}
function renderSpeech(){
  const quick=$('#speechQuick');
  quick.hidden=!ready()||cfg.model!=='tiny'||!!transfer||!prefs.hidden||busy;
  const en=speechLanguage()==='en';
  quick.textContent=en?'EN':'RU';
  quick.ariaLabel=quick.dataset.tip=en?tr('Речь на английском · переключить на русский'):tr('Речь на русском · переключить на английский');
}
$('#speechQuick').onclick=()=>{
  if(busy||dialog||transfer||!prefs.hidden||cfg.model!=='tiny')return;
  hideTip();closeModels();closeDevice();
  cfg.speechLanguage=speechLanguage()==='en'?'ru':'en';
  persist();renderSpeech();
};

function closeModels(){
  menu.hidden=true;
  $('#model').ariaExpanded='false';
}
function openModels(){
  if(busy||dialog||answer||!prefs.hidden)return;
  closeDevice();hideTip();
  menu.hidden=false;
  $('#model').ariaExpanded='true';
  const focus=menu.querySelector('[aria-checked=true]:enabled')||menu.querySelector('button:enabled');
  focus?.focus({preventScroll:true});
}
$('#model').onclick=()=>menu.hidden?openModels():closeModels();
$('#getModel').onclick=openModels;
document.addEventListener('pointerdown',e=>{if(!e.target.closest('#model,#models,#getModel'))closeModels()});
window.addEventListener('blur',closeModels);

function renderSetup(){
  const show=mode==='idle'&&(!ready()||!!transfer);
  $('#setup').hidden=!show;
  $('.meter').hidden=show;
  $('#getModel').hidden=!show;
  $('#file').hidden=$('#record').hidden=show;
  if(!show)return;
  $('#setup strong').textContent=transfer?(transfer.remove?tr('Удаление '):tr('Загрузка '))+names[transfer.id]:tr('Установите модель');
  $('#setup span').textContent=transfer?tr('Подготовка…'):tr('После загрузки можно диктовать и расшифровывать файлы без интернета.');
  $('#setup .transfer').hidden=!transfer||transfer.remove;
  $('#setup .transfer div').style.transform='scaleX(0)';
  $('#getModel span').textContent=transfer?tr('Управление моделями'):tr('Выбрать модель');
}

function renderModels(){
  $('#model span').textContent=ready()?names[cfg.model]:tr('Модели');
  renderSpeech();
  menu.replaceChildren();
  for(const [id,info] of Object.entries(inventory)){
    const row=el('div','modelRow');
    const active=transfer?.id===id;
    const select=el('button','modelPick');
    select.dataset.model=id;
    const title=el('span','modelTitle',names[id]);
    if(info.installed){
      select.setAttribute('role','menuitemradio');
      select.ariaChecked=String(id===cfg.model);
      if(id===cfg.model)title.append(glyph('check'));
    }else{
      select.setAttribute('role','menuitem');
      select.ariaLabel=tr('Скачать ')+names[id]+', '+sizeLabel(info.size);
    }
    const label=el('span');
    label.append(title,el('small','',active?(transfer.remove?tr('Удаление…'):tr('Подключение…')):tr(descriptions[id])));
    select.append(glyph(id==='tiny'?'zap':'brain-circuit'),label,el('span','modelSize',sizeLabel(info.size)));
    select.disabled=!!transfer;
    select.onclick=()=>{
      if(!info.installed)return manage(id,false);
      cfg.model=id;persist();renderModels();closeModels();$('#model').focus();
    };
    const action=el('button','modelAction');
    action.setAttribute('role','menuitem');
    action.disabled=!!transfer&&(!active||transfer.remove||transfer.cancelling);
    const verb=active&&!transfer.remove?tr('Отменить загрузку'):info.installed?tr('Удалить'):tr('Скачать');
    action.ariaLabel=action.dataset.tip=verb+' '+names[id];
    action.append(glyph(active&&!transfer.remove?'x':info.installed?'trash-2':'download'));
    action.onclick=async()=>{
      hideTip();
      if(active){
        transfer.cancelling=true;
        action.disabled=true;
        row.querySelector('small').textContent=tr('Отмена…');
        return invoke('cancel_download');
      }
      if(info.installed){
        closeModels();
        if(!await confirmAction(tr('Удалить ')+names[id]+tr(' и освободить ')+sizeLabel(info.size)+tr('? Настройки и словарь сохранятся.'),tr('Удалить'))){
          openModels();return;
        }
      }
      return manage(id,info.installed);
    };
    row.append(select,action);
    if(active&&!transfer.remove){
      const bar=el('div','transfer');
      bar.append(el('div'));row.append(bar);
    }
    menu.append(row);
  }
  renderSetup();
}

function updateDownload([id,done,total]){
  if(transfer?.id!==id||transfer.cancelling||!total)return;
  const fraction=Math.min(done/total,1);
  const label=done===total?tr('Проверка…'):Math.floor(fraction*100)+'%  ·  '+sizeLabel(done)+tr(' из ')+sizeLabel(total);
  $('#setup span').textContent=label;
  const small=menu.querySelector('[data-model='+id+'] small');
  if(small)small.textContent=label;
  for(const bar of $$('.transfer div'))bar.style.transform='scaleX('+fraction+')';
}

async function refreshModels(preferred){
  const [tiny,giga]=await invoke('model_status');
  inventory={tiny,giga};
  const next=inventory[preferred]?.installed?preferred:ready()?cfg.model:Object.keys(inventory).find(k=>inventory[k].installed);
  if(next&&next!==cfg.model){cfg.model=next;persist()}
  renderModels();
}

async function manage(id,remove){
  if(transfer||busy)return;
  hideTip();banner.hidden=true;
  const task={id,remove};
  transfer=task;renderModels();renderUpdates();
  menu.querySelector('.modelAction:enabled')?.focus({preventScroll:true});
  let error;
  try{
    await invoke('manage_model',{model:id,remove});
  }catch(e){error=String(e)}
  finally{
    transfer=null;renderUpdates();
    await refreshModels(!error&&!remove?id:null);
  }
  if(task.quit)return invoke('quit');
  if(error&&error!=='cancelled'){closeModels();notice(error,true);return}
  if(!error&&!remove)closeModels();
  if(!menu.hidden)openModels();
  if(!$('#trayMenu').hidden&&!answer)tray(true);
  if(ready()&&!registered)await registerKeys();
  if(!ready()&&registered){await invoke('bind',{combo:''});registered=false;renderHint()}
}
