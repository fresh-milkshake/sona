'use strict';
let saving=false,folder=null,selection=null,request=0,locations=[],lastDir='';
const browserView=$('#files'), entries=$('#entries'), pathField=$('#path'), filename=$('#filename');
function closeFiles(){
  request++;dialog=false;browserView.hidden=true;studio.hidden=false;
  $('#settings').disabled=$('#model').disabled=false;
  entries.replaceChildren();$('#notice').hidden=true;panel.classList.remove('browsing');
  resize();
}
async function openFiles(save){
  if(dialog||busy||!prefs.hidden||!$('#trayMenu').hidden)return;
  clearTransient();dialog=true;saving=save;selection=null;folder=null;
  browserView.hidden=false;studio.hidden=true;panel.classList.add('browsing');
  $('#model').disabled=$('#settings').disabled=true;
  $('#exportName').hidden=!saving;$('#allFiles').hidden=saving;
  $('#fileAccept').textContent=saving?tr('Сохранить'):tr('Открыть');
  $('#fileAccept').disabled=true;
  if(saving)filename.value=(result?.file?basename(result.file).replace(/\.[^.]+$/,''):tr('Расшифровка'))+'.txt';
  entries.textContent=tr('Открываю папку…');
  pathField.value='';$('#goUp').disabled=true;resize();
  const id=++request;
  if(!locations.length)locations=await invoke('places');
  if(id!==request)return;
  const list=$('#places');list.replaceChildren();
  for(const place of locations){
    const button=el('button');button.append(glyph(place.icon));
    if(place.icon==='hard-drive')button.append(place.name);
    button.dataset.tip=button.ariaLabel=tr(place.name);
    button.onclick=()=>loadDir(place.path);list.append(button);
  }
  const fallback=locations.find(x=>x.icon===(saving?'file-text':'download'))||locations[0];
  const dest=lastDir||fallback?.path;
  if(dest)await loadDir(dest);else entries.textContent=tr('Введите путь к папке');
}
function bytes(n){
  const i=Math.min(3,Math.max(0,Math.floor(Math.log(n||1)/Math.log(1024))));
  return (n/1024**i).toLocaleString(language,{maximumFractionDigits:1})+' '+[tr('Б'),tr('КБ'),tr('МБ'),tr('ГБ')][i];
}
function chooseEntry(item,b){
  if(item.folder){loadDir(item.path);return}
  entries.querySelector('.selected')?.classList.remove('selected');
  b.classList.add('selected');selection=item.path;
  if(saving)filename.value=item.name;
  $('#fileAccept').disabled=false;
}
async function loadDir(path){
  const id=++request;selection=null;
  $('#fileAccept').disabled=true;$('#goUp').disabled=true;
  $('#notice').hidden=true;pathField.value=path;
  entries.replaceChildren(el('div','empty',tr('Открываю папку…')));
  try{
    const reply=await invoke('list_dir',{path,save:saving,all:$('#allFiles').ariaPressed==='true'});
    if(id!==request)return;
    folder=reply;lastDir=reply.location;
    pathField.value=lastDir;pathField.scrollLeft=pathField.scrollWidth;
    $('#goUp').disabled=!folder.up;$('#fileAccept').disabled=!saving||!filename.value.trim();
    entries.replaceChildren();entries.scrollTop=0;
    if(!reply.items.length){entries.append(el('div','empty',saving?tr('Нет текстовых файлов'):tr('Нет аудио и видео')));return}
    let offset=0;
    function page(){
      entries.querySelector('.more')?.remove();
      const frag=document.createDocumentFragment();
      for(const item of reply.items.slice(offset,offset+120)){
        const b=el('button','entry');b.dataset.tip=item.name;
        b.append(glyph(item.folder?'folder':saving?'file-text':'file-audio-2'),el('span','name',item.name));
        b.append(item.folder?glyph('chevron-right'):el('small','',bytes(item.size)));
        b.onclick=()=>chooseEntry(item,b);
        if(!item.folder&&!saving)b.ondblclick=accept;
        frag.append(b);
      }
      entries.append(frag);offset+=120;
      if(offset<reply.items.length){
        const more=el('button','more',tr('Показать ещё'));more.onclick=page;entries.append(more)
      }
    }
    page();
  }catch(e){if(id===request){folder=null;entries.replaceChildren(el('div','empty',String(e)))}}
}
function go(){
  const path=pathField.value.trim().replace(/^"|"$/g,'').replaceAll('/','\\');
  if(!saving&&/\.(wav|mp3|ogg|oga|opus|flac|aac|m4a|wma|webm|mp4|mkv|mov|avi|m4b|amr|aiff?|mpga|mp2|m4v|caf|ac3|3gp)$/i.test(path)){
    closeFiles();start(path)
  }else loadDir(path);
}
async function accept(){
  const btn=$('#fileAccept');
  if(btn.disabled||!dialog)return;
  if(!saving){if(selection){const path=selection;closeFiles();start(path)}return}
  if(!folder||!filename.value.trim())return;
  const payload={dir:folder.location,name:filename.value.trim(),text:editor.value,replace:false};
  const id=request;
  btn.disabled=true;
  try{
    if(!await invoke('save_txt',payload)){
      if(id!==request||!await confirmAction(tr('Файл с таким именем уже есть. Заменить его?'),tr('Заменить')))return;
      await invoke('save_txt',{...payload,replace:true});
    }
    if(id===request){closeFiles();notice(tr('Текст сохранён'))}
  }catch(e){notice(e,true)}
  finally{if(id===request)btn.disabled=false}
}
$('#fileAccept').onclick=accept;$('#fileBack').onclick=closeFiles;
$('#allFiles').onclick=()=>{
  const b=$('#allFiles'),all=b.ariaPressed!=='true';
  b.classList.toggle('on',all);b.ariaPressed=String(all);b.dataset.tip=all?tr('Только аудио и видео'):tr('Показать все файлы');
  if(folder)loadDir(folder.location);
};
$('#places').onwheel=e=>{if(e.deltaY){e.preventDefault();$('#places').scrollLeft+=e.deltaY}};
$('#go').onclick=go;$('#goUp').onclick=()=>folder?.up&&loadDir(folder.up);
pathField.onfocus=()=>pathField.select();
pathField.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();go()}};
pathField.oninput=()=>$('#fileAccept').disabled=true;
filename.oninput=()=>$('#fileAccept').disabled=!folder||!filename.value.trim();
filename.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();accept()}};
entries.onkeydown=e=>{
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){
    e.preventDefault();(e.key==='ArrowDown'?e.target.nextElementSibling:e.target.previousElementSibling)?.focus();
  }else if(e.key==='Enter'&&e.target.classList.contains('selected')){e.preventDefault();accept()}
};
