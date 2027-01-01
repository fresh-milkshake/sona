'use strict';
const reduced=matchMedia('(prefers-reduced-motion: reduce)');
const levels=new Float32Array(91);
const stable=$('#stable'),tentative=$('#tentative');
let pendingFrame=0,lastPaint=-100,followFrame=0,previous='',parts=[],recent=null;
let revealTimer=0,revealUntil=0,autoScroll=true;
function resetMotion(){
  cancelAnimationFrame(pendingFrame);cancelAnimationFrame(followFrame);
  pendingFrame=followFrame=revealUntil=0;
  levels.fill(0);trace=new Float32Array(91);
  previous='';parts=[];recent=null;autoScroll=true;endReveal();
}
function queueWave(){
  if(!pendingFrame&&!document.hidden)pendingFrame=requestAnimationFrame(paintWave);
}
function paintWave(now){
  pendingFrame=0;
  if(!busy||document.hidden||paused)return;
  if(now-lastPaint<32)return queueWave();
  lastPaint=now;
  let moving=false;
  for(let i=0;i<91;i++){
    const change=trace[i]-levels[i];
    if(reduced.matches||Math.abs(change)<.024)levels[i]=trace[i];
    else{levels[i]+=change*.56;moving=true}
  }
  draw();
  if(moving&&!finishing)queueWave();
}
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&busy)queueWave()});
preview.addEventListener('scroll',()=>{
  autoScroll=floating()||preview.scrollHeight-preview.scrollTop-preview.clientHeight<35;
},{passive:true});
function showLatest(){
  followFrame=0;
  if(!autoScroll||!busy)return;
  if(floating())preview.scrollLeft=preview.scrollWidth;
  else preview.scrollTop=preview.scrollHeight;
}
function renderWords(text,committed){
  if(text===previous&&!committed)return;
  const before=previous;
  previous=committed?'':text;
  let root=tentative;
  if(committed){
    tentative.replaceChildren();
    if(!text)return;
    if(recent)recent.textContent=recent.textContent;
    if(parts.length)stable.append(' ');
    parts.push(text);
    root=recent=el('span');stable.append(root);
    // Keep a bounded live view. The complete transcript comes from parts.
    while(stable.childNodes.length>127){stable.firstChild.remove();stable.firstChild.remove()}
  }
  const animate=!reduced.matches&&!document.hidden&&!panel.classList.contains('mini');
  if(!animate||before===text)root.textContent=text;
  else{
    // Match complete tokens, leaving corrected and newly appended words to fade in.
    const words=text.match(/\s+|\S+/gu)||[],old=before.match(/\s+|\S+/gu)||[];
    let offset=0;
    while(offset<words.length&&words[offset]===old[offset])offset++;
    offset=Math.max(offset,words.length-27);
    const run=document.createDocumentFragment();
    if(offset)run.append(words.slice(0,offset).join(''));
    let n=0;
    for(let i=offset;i<words.length;i++){
      if(/^\s/u.test(words[i])){run.append(words[i]);continue}
      const span=el('span','fresh',words[i]);
      span.style.animationDelay=(n++*10)+'ms';
      run.append(span);
    }
    root.replaceChildren(run);
    if(n)revealUntil=performance.now()+120+(n-1)*10;
  }
  if(!followFrame&&autoScroll)followFrame=requestAnimationFrame(showLatest);
}
function finalText(){return parts.join(' ').trim()}
function endReveal(){
  clearTimeout(revealTimer);
  panel.classList.remove('reveal');
}
function revealLastWords(){
  // Very short files may deliver their only phrase together with completion.
  // Leave the words visible during their fade. Controls already work.
  const remaining=revealUntil-performance.now();
  if(remaining<=0||parts.length!==1||document.hidden||reduced.matches)return;
  panel.classList.add('reveal');
  revealTimer=setTimeout(endReveal,Math.min(255,remaining+15));
}
editor.addEventListener('focus',endReveal);
editor.addEventListener('pointerdown',endReveal);
