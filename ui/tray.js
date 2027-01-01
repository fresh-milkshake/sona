'use strict';
const {core:{invoke},event:{listen}}=window.__TAURI__;
const menu=document.querySelector('#trayMenu');
let disposeTimer;
function scheduleDisposal(){
  clearTimeout(disposeTimer);
  disposeTimer=setTimeout(()=>invoke('tray_action',{action:'dispose'}),45000);
}
function dismiss(action='dismiss'){
  scheduleDisposal();
  return invoke('tray_action',{action});
}
async function showMenu({items,theme,language,point}){
  clearTimeout(disposeTimer);
  document.documentElement.dataset.skin=theme;
  document.documentElement.lang=language;
  menu.replaceChildren();
  for(const [action,icon,label,disabled] of items){
    const b=document.createElement('button');
    b.setAttribute('role','menuitem');
    b.disabled=!!disabled;
    b.id='tray-'+action;
    b.innerHTML='<i><svg viewBox="0 0 24 24" aria-hidden="true">'+icons[icon]+'</svg></i>';
    b.append(label);
    b.onclick=()=>dismiss(action);
    menu.append(b);
  }
  await document.fonts.ready;
  await invoke('position_tray',{point});
}
document.addEventListener('contextmenu',e=>e.preventDefault());
document.addEventListener('keydown',e=>{
  if(e.key==='Escape'){e.preventDefault();dismiss();return}
  if(!['ArrowUp','ArrowDown','Home','End','Tab'].includes(e.key))return;
  e.preventDefault();
  const rows=[...menu.querySelectorAll('button:enabled')],n=rows.length;
  const i=rows.indexOf(document.activeElement);
  const prev=e.key==='ArrowUp'||(e.key==='Tab'&&e.shiftKey);
  rows[e.key==='Home'?0:e.key==='End'?n-1:i<0?(prev?n-1:0):(i+(prev?-1:1)+n)%n]?.focus();
});
window.addEventListener('blur',scheduleDisposal);
listen('tray-refresh',event=>showMenu(event.payload)).then(()=>showMenu(window.initialMenu));
