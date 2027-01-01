'use strict';
let availableVersion='',installedVersion='',updateTimer,checkTimer;
let checking=false,updating=false,updateState='',updateProgress=0;

function previewLanguage(value){
  draft.language=value;
  useLanguage(value);
  slide($('#languages'),language==='en'?1:0);
  hideTip();banner.hidden=true;
  renderSpeech();renderKeys();renderHint();deviceLabel();renderMemory();lockOptions();
  if(!transfer)renderModels();
  if(mode==='idle')$('#label').textContent=tr('Готово к записи');
  if(result){
    resultLabels(result);
    clearTimeout(copyTimer);icon($('#copy i'),'copy');
    $('#copy span').textContent=tr('Копировать');
    if(!$('#learnedHint').hidden)$('#learnedHint').textContent=tr('Память · ')+cfg.learned.length;
  }
  renderUpdates();
}
for(const button of $$('#languages button'))button.onclick=()=>previewLanguage(button.dataset.language);

function renderUpdates(){
  const button=$('#updateButton'),status=$('#updateStatus'),has=!!availableVersion;
  $('#appVersion').textContent=installedVersion?'Sona '+installedVersion:'Sona';
  $('#settings').classList.toggle('hasUpdate',has);
  $('#appTab').classList.toggle('hasUpdate',has);
  $('#settings').dataset.tip=has?tr('Новая версия Sona')+' · '+availableVersion:tr('Настройки и словарь');
  $('#settings').ariaLabel=$('#settings').dataset.tip;
  status.classList.toggle('error',updateState==='error');
  status.textContent=updating?(updateProgress===100?tr('Проверка подписи…'):tr('Загрузка ')+updateProgress+'%')
    :checking?tr('Проверяю обновления…')
    :has?tr('Доступна версия ')+availableVersion
    :updateState==='current'?tr('Установлена последняя версия')
    :updateState==='error'?tr('Не удалось проверить обновления. Проверьте подключение к GitHub.')
    :$('#autoUpdates').ariaChecked==='true'?tr('Проверка при запуске и каждые 12 часов'):tr('Только по запросу');
  button.disabled=checking||updating||!!transfer;
  button.classList.toggle('primary',has);
  button.classList.toggle('secondary',!has);
  icon(button.querySelector('i'),has?'download':'rotate-ccw');
  button.querySelector('span').textContent=updating?tr('Установка…'):has?tr('Установить и перезапустить')
    :updateState==='error'?tr('Повторить проверку'):tr('Проверить обновления');
}

async function checkUpdates(manual){
  if(checking||updating||(!manual&&!cfg.autoUpdates))return;
  checking=true;renderUpdates();
  try{
    const version=await invoke('check_update');
    if(!manual&&!cfg.autoUpdates)return;
    availableVersion=typeof version==='string'?version:'';
    updateState='current';
  }catch(e){
    if(manual){updateState='error';notice(e,true)}
  }finally{checking=false;renderUpdates()}
}
function scheduleUpdates(){
  clearTimeout(checkTimer);clearInterval(updateTimer);
  if(!cfg.autoUpdates)return;
  checkTimer=setTimeout(()=>checkUpdates(false),2000);
  updateTimer=setInterval(()=>checkUpdates(false),12*60*60*1000);
}
function startUpdates(){
  invoke('app_version').then(v=>{installedVersion=v;renderUpdates()});
  scheduleUpdates()
}
$('#autoUpdates').addEventListener('click',renderUpdates);

$('#updateButton').onclick=async()=>{
  banner.hidden=true;
  if(!availableVersion)return checkUpdates(true);
  if(busy||transfer||updating||answer)return;
  const question=tr('Обновить Sona до версии ')+availableVersion+tr('? Приложение перезапустится.')
    +(result?' '+tr('Текст в редакторе будет закрыт.'):'');
  if(!await confirmAction(question,tr('Обновить')))return;
  if(!await saveSettings(false))return;
  updating=true;updateProgress=0;
  panel.inert=true;renderUpdates();
  try{await invoke('install_update',{version:availableVersion})}
  catch(error){
    updating=false;panel.inert=false;
    availableVersion='';updateState='';
    renderUpdates();notice(error,true)
  }
};
