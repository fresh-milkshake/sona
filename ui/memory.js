'use strict';
const memoryIds=['correction','learning','windowTitle','sourceApps','sourceWindows','sourceTabs','sourceCaret'];
if(!Array.isArray(cfg.learned))cfg.learned=[];
function loadMemory(){
  for(const id of memoryIds)setSwitch($('#'+id),cfg[id]);
  sourcesView(false,false);lockOptions();renderMemory()
}
function memoryOptions(){
  return Object.fromEntries(memoryIds.map(id=>[id,$('#'+id).ariaChecked==='true']))
}
function lockOptions(){
  for(const id of memoryIds.slice(1))$('#'+id).disabled=$('#correction').ariaChecked!=='true';
  $('#openSources').disabled=$('#correction').ariaChecked!=='true';
  const count=memoryIds.slice(2).filter(id=>$('#'+id).ariaChecked==='true').length;
  $('#sourceCount').textContent=count?count+tr(' из 5'):tr('Выключены');
}
function sourcesView(open,focus=true){
  $('#memoryHome').hidden=open;$('#contextSources').hidden=!open;
  if(focus)$(open?'#closeSources':'#openSources').focus({preventScroll:true});
}
$('#openSources').onclick=()=>sourcesView(true);
$('#closeSources').onclick=()=>sourcesView(false);
for(const id of memoryIds)$('#'+id).addEventListener('click',lockOptions);
function renderMemory(){
  const target=$('#memoryList'),items=draft.learned;
  $('#memoryCount').textContent=tr('Локальные замены · ')+items.length;
  $('#clearMemory').hidden=!items.length;
  target.replaceChildren();
  if(!items.length){
    target.append(el('small','empty',tr('Исправь название в тексте Sona и выйди из редактора. Здесь появится замена.')));
    return;
  }
  for(const [index,pair] of items.entries()){
    const row=el('div','change');
    const del=el('button','tool');
    del.append(glyph('x'));del.ariaLabel=tr('Забыть замену ')+pair.from;
    del.onclick=()=>{draft.learned.splice(index,1);renderMemory()};
    row.append(el('span','',pair.from),glyph('chevron-right'),el('span','',pair.to));
    if(pair.hits>1)row.append(el('small','',pair.hits+'×'));
    row.append(del);
    target.append(row);
  }
}
$('#clearMemory').onclick=async()=>{
  if(await confirmAction(tr('Убрать все запомненные замены? Изменения вступят в силу после сохранения.'),tr('Очистить'))){
    draft.learned=[];renderMemory();
  }
};
$('#learnedHint').onclick=()=>{settings(true);tab(3)};
const clean=s=>s.toLocaleLowerCase('ru').replaceAll('ё','е');
function similar(a,b){
  a=clean(a);b=clean(b);
  if(a===b)return true;
  if(Math.abs(a.length-b.length)>1||Math.min(a.length,b.length)<4)return false;
  let i=0;
  while(i<a.length&&a[i]===b[i])i++;
  return a.slice(i+Number(a.length>=b.length))===b.slice(i+Number(b.length>=a.length))
}
function changes(before,after){
  if(!before||!after||before===after||Math.abs(before.length-after.length)>160)return [];
  // Compare whole tokens. Only isolated edits with an unchanged boundary are
  // eligible. Skip paths, addresses, large pastes, insertion and deletion.
  const scan=s=>Array.from(s.matchAll(/[^\s]+/gu),m=>m[0].replace(/^[«“"'([{]+|[»”"')\]},.!?…:;]+$/gu,'')).filter(Boolean);
  const a=scan(before),b=scan(after),out=[];
  for(let i=0,j=0;i<a.length&&j<b.length;){
    if(a[i]===b[j]){i++;j++;continue}
    let best=null;
    for(let n=0;n<=3;n++)for(let m=0;m<=3;m++){
      if(!n&&!m||i+n>a.length||j+m>b.length)continue;
      if(a[i+n]!==b[j+m])continue;
      if(a[i+n]!==undefined&&a[i+n+1]!==b[j+m+1]&&n+m>2)continue;
      if(!best||n+m<best[0]+best[1])best=[n,m];
    }
    if(!best)return [];
    const [n,m]=best,from=a.slice(i,i+n).join(' '),to=b.slice(j,j+m).join(' ');
    i+=n;j+=m;
    const valid=s=>s.length>=3&&s.length<=48&&/^[\p{L}\d _-]+$/u.test(s)&&/\p{L}/u.test(s)&&(s.match(/\d/g)||[]).length<=4&&!/\d{4}/.test(s);
    if(!valid(from)||!valid(to))continue;
    const brand=/[A-Za-z]/.test(to)&&(/[\p{Lu}\d]/u.test(to)||/[а-яё]/i.test(from))||/.\p{Lu}/u.test(to);
    if(!similar(from,to)&&!brand&&!(n>1&&m===1&&clean(from.replaceAll(' ',''))===clean(to)))continue;
    if(n>1&&m>1||n>1&&from.split(' ').some(x=>x.length<2))continue;
    if(m>1&&clean(from)!==clean(to.replaceAll(' ','')))continue;
    if(from.length>to.length*3+2||to.length>from.length*3+2)continue;
    // Keep only nearby ordinary words from the local transcript, never a
    // full sentence, external field, URL, identifier or numeric value.
    const adjacent=[...a.slice(Math.max(0,i-n-4),i-n),...a.slice(i,i+4)];
    const cues=adjacent.filter(s=>/^[а-яё]{4,18}$/iu.test(s)).map(clean)
      .filter(s=>!['этот','того','сегодня','завтра','пожалуйста','здесь','когда','надо','теперь','будет','чтобы','можно','просто'].includes(s));
    out.push({from,to,cues:[...new Set(cues)].slice(0,6)});
    if(out.length>8)return [];
  }
  return out
}
function mergeEdits(memory,updates){
  for(const {from,to,cues} of updates){
    const inverse=memory.some(p=>clean(p.to)===clean(from)&&clean(p.from)===clean(to)&&clean(from)!==clean(to));
    const prior=memory.find(p=>clean(p.from)===clean(from)&&p.to===to);
    memory=memory.filter(p=>clean(p.from)!==clean(from)&&clean(p.from)!==clean(to));
    if(!inverse)memory.unshift({from,to,hits:Math.min(255,(prior?(prior.hits||1):0)+1),
      cues:[...new Set([...cues,...(prior?.cues||[])])].slice(0,6)});
  }
  return memory.slice(0,128)
}
function learnEdits(){
  if(!result||mode!=='result'||result.base===editor.value)return;
  const before=result.base;result.base=editor.value;
  if(!cfg.learning||!cfg.correction)return;
  const updates=changes(before,editor.value);
  if(!updates.length)return;
  cfg.learned=mergeEdits(cfg.learned,updates);
  persist();
  const badge=$('#learnedHint');
  badge.hidden=false;badge.textContent=tr('Память · ')+cfg.learned.length;
}
editor.addEventListener('blur',learnEdits);
window.addEventListener('pagehide',learnEdits);
