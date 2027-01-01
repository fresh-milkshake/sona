const {chromium}=require("playwright-core");
const {pathToFileURL}=require('url');
(async()=>{
const browser=await chromium.launch({executablePath:"C:/Program Files/Google/Chrome/Application/chrome.exe",headless:true});
const page=await browser.newPage({locale:'ru-RU',viewport:{width:408,height:236},deviceScaleFactor:1.75});
page.setDefaultTimeout(5000); const assert=require("node:assert/strict");const errors=[];page.on('pageerror',e=>errors.push(String(e)));
await page.exposeFunction('resizeMock',height=>page.setViewportSize({width:height===62?344:408,height}));
await page.addInitScript(()=>{
window.models=JSON.parse(sessionStorage.getItem("mockModels"))||[{size:40461808,installed:false},{size:252602871,installed:false}];
window.cb={};window.calls=[];window.__TAURI__={core:{invoke:async(key,args={})=>{window.calls.push({key,args});
if(key==='app_version')return '1.8.0';
if(key==='check_update')return window.available||null;
if(key==='install_update')throw 'Обновление не прошло проверку подписи или формата.';
if(key==='model_status')return structuredClone(window.models);
if(key==='manage_model'){
  const item=window.models[args.model==='tiny'?0:1];
  if(window.deferDownload)await new Promise((ok,fail)=>window.stopDownload=()=>fail('cancelled'));
  item.installed=!args.remove;
  sessionStorage.setItem('mockModels',JSON.stringify(window.models));
}
if(key==='cancel_download')window.stopDownload();
if(key==='places')return ['Загрузки','Рабочий стол','Документы','Музыка','Домой','C:','D:'].map((name,i)=>({name,icon:['download','monitor','file-text','music','house','hard-drive','hard-drive'][i],path:'D:\\Тест'}));
if(key==='list_dir')return {location:args.path,up:'D:\\',items:['Подкасты','Записи','Доклад о новых технологиях.ogg','Диктовка.m4a','Voice message 01.oga'].map((name,i)=>({name,folder:i<2,path:args.path+'\\'+name,size:3643278}))};
if(key==='bind'&&args.combo==='Ctrl+KeyK')throw 'Занято';
if(key==='save_txt')return args.replace;
if(key==="resize")return window.resizeMock(args.height);if(key==="devices")return ["USB Microphone","Вход 2"];return true}},event:{listen:async(name,cb)=>window.cb[name]=payload=>cb({payload})},webviewWindow:{getCurrentWebviewWindow:()=>({startDragging:async()=>window.calls.push({key:"drag"}),onDragDropEvent:()=>true})}}
});
await page.goto(pathToFileURL(require('path').resolve(__dirname,'../ui/index.html')).href);
const shot=async n=>{await page.waitForTimeout(300);await page.screenshot({path:n+'.png',omitBackground:true})};

const q=x=>page.locator(x), click=x=>q(x).click(), press=x=>page.keyboard.press(x);
const key=async(id,combo)=>{await click('[data-action='+id+']');await press(combo)};
const state=()=>page.evaluate(()=>({mode,config:cfg,dialog,theme:document.documentElement.dataset.skin}));
await shot('setup');
assert(await q('#getModel').isVisible());
await page.evaluate(()=>cb['hold-down']([1,true]));
assert(!await page.evaluate(()=>calls.some(c=>c.key==='start_hold')));
await click('#getModel');await shot('available');
await click('[data-model=tiny]');
await q('#record').waitFor();
await page.evaluate(()=>{window.deferDownload=true});
await click('#model');await shot('models');
await click('[data-model=giga]');await page.evaluate(()=>cb['model-progress'](['giga',120000000,252602871]));
await shot('downloading');
assert.match(await q('[data-model=giga] small').innerText(),/47%/);
await click('.modelRow:last-child .modelAction');
await page.evaluate(()=>window.deferDownload=false);
await click('[data-model=giga]');await q('#record').waitFor();
assert.equal((await state()).config.model,'giga');
await click('#model');await shot('installed');
await click('.modelRow:last-child .modelAction');await shot('delete');await click('#no');
assert.equal((await state()).config.model,'giga');
await click('.modelRow:last-child .modelAction');await click('#yes');
await q('#model span').getByText('TinyASR').waitFor();
assert.equal((await state()).config.model,'tiny');
await click('#model');await click('.modelRow:first-child .modelAction');await click('#yes');
await q('#getModel').waitFor();await click('#getModel');await click('[data-model=tiny]');
await q('#record').waitFor();
await shot('idle');
// UI language and update controls must work independently of the recognition language.
await click('#settings');await click('#appTab');await shot('app-ru');
assert.equal(await q('#autoUpdates').getAttribute('aria-checked'),'true');
await click('[data-language=en]');await shot('app-en');
assert.equal(await q('html').getAttribute('lang'),'en');
assert.equal(await q('#apply').innerText(),'Save');
await click('#back');
assert.equal(await q('html').getAttribute('lang'),'ru');
await click('#settings');await click('#appTab');await click('[data-language=en]');
await click('#autoUpdates');await click('#apply');
await page.reload();await q('#record').waitFor();
await page.waitForTimeout(2250);
assert.equal(await page.evaluate(()=>calls.filter(x=>x.key==='check_update').length),0);
assert.equal(await q('html').getAttribute('lang'),'en');
const assertEnglish=async()=>{
  const labels=await page.evaluate(()=>{
    const strings=[document.body.innerText];
    for(const n of document.querySelectorAll('[data-tip],[aria-label],[placeholder]')){
      if(!n.getClientRects().length)continue;
      strings.push(n.getAttribute('aria-label')||'',n.dataset.tip||'',n.getAttribute('placeholder')||'');
    }
    return strings.flatMap(s=>s.split('\n')).filter(v=>/[а-яё]/i.test(v))
  });
  assert.deepEqual(labels,[])
};
await assertEnglish();await shot('panel-en');
await click('#file');await q('.entry').first().waitFor();
assert.equal(await q('#fileAccept').innerText(),'Open');
assert.equal(await q('#places button').first().getAttribute('aria-label'),'Downloads');
await click('#fileBack');
await page.evaluate(async()=>{
  await start('C:/Audio/Recording.ogg');
  cb.progress([134,480,Array.from({length:91},(_,i)=>255*(.6+.4*Math.sin(i/5))*(.5+.45*Math.sin(i*1.7)))]);
  cb.words(['Мы проверили, как звучит запись с микрофона. На графике видны паузы между словами.',true]);
});
await shot('transcription-en');
await page.evaluate(()=>cb.complete([480,21.5,false,'',0,'']));
assert.match(await q('#stats').innerText(),/21.50 s/);
assert.match(await q('#editor').inputValue(),/Мы проверили/);
await click('#again');
await click('#model');await assertEnglish();await shot('models-en');await press('Escape');
await click('#settings');
for(const tab of ['general','keys','dict','memory','app']){
  await click('#'+tab+'Tab');await assertEnglish();await shot(tab+'-en');
  assert(await page.evaluate(()=>[...document.querySelectorAll('#prefs .page:not([hidden])')].every(p=>p.scrollHeight<=p.clientHeight+1)),tab);
  if(tab==='memory'){await click('#openSources');await assertEnglish();await click('#closeSources')}
}
await click('#updateButton');await page.waitForTimeout(180);
assert.match(await q('#updateStatus').innerText(),/up to date/);
await page.evaluate(()=>window.available='1.10.0');
await click('#updateButton');await shot('available-en');
assert.match(await q('#updateStatus').innerText(),/1\.10\.0/);
await click('#updateButton');await click('#no');
assert(!await page.evaluate(()=>calls.some(c=>c.key==='install_update')));
await click('#updateButton');await click('#yes');await page.waitForTimeout(220);
assert.match(await q('#notice').innerText(),/signature/);
await click('#notice button');await click('#autoUpdates');await click('#apply');await page.reload();await q('#record').waitFor();
await page.waitForFunction(()=>calls.some(c=>c.key==='check_update'));
await click('#record');await page.evaluate(()=>cb.complete([0,0,false,'Микрофон недоступен',0,'']));
assert.match(await q('#notice').innerText(),/Microphone unavailable/);
await click('#notice button');await page.evaluate(()=>cb.tray(true));await assertEnglish();await click('#trayOpen');
await click('#settings');await click('#appTab');await click('[data-language=ru]');await click('#apply');
await page.reload();await q('#record').waitFor();
assert.equal(await q('html').getAttribute('lang'),'ru');
// Learning starts empty, applies on the next job, and never needs access to a
// third-party text field. These names are independent of any evaluation audio.
assert.deepEqual(await page.evaluate(()=>changes('Новый ней ро открыт','Новый Neyro открыт')),[{from:'ней ро',to:'Neyro',cues:['новый','открыт']}]);
assert.equal(await page.evaluate(()=>{let a=changes('Установи квазарик','Установи Quazarix');return mergeEdits(mergeEdits([],a),a)[0].hits}),2);
assert.deepEqual(await page.evaluate(()=>changes('Обычная фраза','Обычная фраза с новым концом')),[]);
assert.deepEqual(await page.evaluate(()=>changes('Пароль будет указан','Пароль abc123456 указан')),[]);
assert.deepEqual(await page.evaluate(()=>changes('Адрес фирмы здесь','Адрес a@b.test здесь')),[]);
await click('#record');
assert.equal(await page.evaluate(()=>calls.filter(x=>x.key==='start').at(-1).args.job.threads),2);
await page.evaluate(()=>{cb.words(['Установи квазарик сегодня.',true]);cb.complete([4,4,false,''])});
await q('#editor').fill('Установи Quazarix сегодня.');await press('Tab');
const remembered=[{from:'квазарик',to:'Quazarix',hits:1,cues:['установи']}];
assert.deepEqual((await state()).config.learned,remembered);
await click('#learnedHint');await shot('learn');
await click('#openSources');await shot('sources');
assert(await page.evaluate(()=>{let b=document.querySelector('#contextSources');return b.scrollHeight<=b.clientHeight+1}));
assert.equal(await page.evaluate(()=>document.querySelectorAll('#contextSources [aria-checked=true]').length),0);
await click('#sourceWindows');await click('#sourceTabs');await click('#sourceApps');await click('#sourceCaret');
await press('Escape');await click('#back');
assert.equal((await state()).config.sourceTabs,false);
await click('#settings');await click('#openSources');await click('#sourceCaret');
await click('#windowTitle');await click('#apply');
await page.reload();await page.waitForTimeout(300);
assert.equal((await state()).config.learned.length,1);
await page.evaluate(()=>cb['hold-down']([37,true]));
assert.deepEqual(await page.evaluate(()=>calls.find(x=>x.key==='start_hold').args.job.profile),
  {enabled:true,windowTitle:true,learned:remembered});
assert.deepEqual(await page.evaluate(()=>calls.find(x=>x.key==='start_hold').args.job.sources),
  {apps:false,windows:false,tabs:false,caret:true});
await page.evaluate(()=>{cb['hold-up'](37);cb.complete([0,0,true,'',37,''])});
await click('#settings');await click('#memoryTab');await click('#memoryList .tool');await click('#back');
assert.equal((await state()).config.learned.length,1);
await click('#settings');await click('#clearMemory');await click('#yes');await click('#openSources');await click('#windowTitle');await click('#sourceCaret');await click('#apply');
assert.equal((await state()).config.learned.length,0);
await click('#settings');await click('#generalTab');await shot('prefs13');await click('#fileThreads button:nth-child(3)');await click('#apply');
await page.evaluate(()=>start('C:/Audio/Тест.ogg'));
assert.equal(await page.evaluate(()=>calls.filter(x=>x.key==='start').at(-1).args.job.threads),3);
await page.evaluate(()=>cb.complete([0,0,true,'']));
await page.waitForTimeout(200);
await click('#record');await page.evaluate(()=>cb.complete([0,0,false,'',0,'']));await shot('silence');
assert(await q('#notice strong').isVisible());assert(!await q('.meter').isVisible());
await click('#notice button');
await page.evaluate(()=>{cfg.auto=true;calls.length=0;cb['hold-down']([38,true])});
await page.setViewportSize({width:352,height:88});
await page.evaluate(()=>{
 cb.capturing();for(let i=0;i<91;i++)cb.level([i/15,.035*(.42+.4*Math.sin(i/4))*(.6+.5*Math.sin(i*1.6))]);
 cb.words(['Я спросил у ChatGPT про новый проект',false]);
 cb.words(['Я спросил у ChatGPT про горячие клавиши',false]);
});
assert.deepEqual(await q('.fresh').allTextContents(),['горячие','клавиши']);
await shot('hold');assert(await q('#panel.floating').isVisible());assert(!await q('#live').isVisible());
assert.deepEqual(await page.evaluate(()=>calls.map(c=>c.key)),['start_hold']);
await page.evaluate(()=>{cb['hold-up'](38);cb.words(['Я спросил у ChatGPT про горячие клавиши.',true]);cb.complete([6,6.1,false,'',38,''])});
await page.waitForTimeout(170);assert.equal(await q('#editor').inputValue(),'Я спросил у ChatGPT про горячие клавиши.');
assert(!await page.evaluate(()=>calls.some(c=>['copy_text','present','control'].includes(c.key))));
await page.evaluate(()=>{cb['hold-down']([39,true]);cb['hold-up'](39);cb.words(['Осталось в Sona.',true]);cb.complete([2,2,false,'',39,'Фокус изменился. Текст остался в Sona.'])});
await shot('changed');assert(await q('#notice').isVisible());assert.equal(await q('#editor').inputValue(),'Осталось в Sona.');
await click('#again');await page.evaluate(()=>{cfg.auto=false;start('C:/Audio/Разговор.ogg')});
await page.evaluate(()=>{
 cb.progress([0,196]);
 cb.progress([56,196,Array.from({length:91},(_,i)=>Math.round(235*Math.abs(Math.sin(i/10)*Math.cos(i*.89))*Math.abs(Math.cos(i/17))))]);
 cb.words(['Мы проверили, как звучит запись с микрофона.',true]);cb.words(['На графике видны паузы между словами.',true]);
});
await shot('waveform');assert(await page.evaluate(()=>Math.max(...levels)>.5&&Math.min(...levels)<.1));
assert.equal(await q('time').textContent(),'28%');
await page.evaluate(()=>{for(let i=0;i<350;i++)cb.words(['Фрагмент '+i+'.',true])});
assert((await q('.fresh').count())<=14);assert((await q('#stable>span').count())<=64);
await page.evaluate(()=>cb.complete([196,8,false,'',0,'']));
assert.equal((await q('#editor').inputValue()).match(/Фрагмент/g).length,350);
await click('#again');
await page.waitForTimeout(250);
await page.dblclick('.brand');assert.equal(await page.evaluate(()=>calls.filter(c=>c.key==="drag").length),1);
await click('#inputQuick');await shot("quick");await click("#devices button:nth-child(2)");
await click("#settings");await click('#threads button:nth-child(4)');
await page.waitForTimeout(70);
const motion=()=>page.evaluate(()=>getComputedStyle(document.getElementById('threads'),'::before').transform);
const mid=await motion();await page.waitForTimeout(230);console.log('slider',mid,'→',await motion());assert.notEqual(mid,await motion());
await click('[data-theme=plum]');await click('#auto');await click('#keysTab');
await click('[data-action=record]');
await page.evaluate(()=>document.dispatchEvent(new KeyboardEvent('keydown',{key:'F9',keyCode:120,ctrlKey:true,shiftKey:true,bubbles:true})));
assert.equal(await page.evaluate(()=>draft.keys.record),'Ctrl+Shift+F9');
await key('record','Control+o');assert.match(await q('#keyHelp').textContent(),/уже/i);
await press('Escape');await key('record','Control+k');await click('#apply');await page.waitForTimeout(160);
assert.equal((await state()).config.keys.record,'Ctrl+Alt+Space');
await key('record','Control+Shift+KeyH');await key('file','Alt+KeyO');await click('#apply');await shot('plum');
let saved=await state();console.log(saved);assert.equal(saved.config.auto,true);assert.equal(saved.config.threads,4);assert.equal(saved.config.keys.record,'Ctrl+Shift+KeyH');
await page.reload();await page.waitForTimeout(280);assert.deepEqual(await state(),saved);
await click('#settings');await click('[data-theme=blue]');await click('#apply');await shot('blue');
await click('#settings');await click('[data-theme=iris]');await click('#back');assert.equal((await state()).theme,'blue');
await press('Alt+o');await shot('files');await click('.entry:nth-child(3)');await click('#fileAccept');
await page.evaluate(()=>{cb.progress([8,24]);cb.words(['Я вчера спросил у ChatGPT, почему Whisper тормозит на Windows.',true]);cb.complete([24,1.3,false,""])});
await press('Control+s');await shot('export');await click('#fileAccept');await shot('replace');await click('#no');await click('#fileAccept');await click('#yes');
await page.waitForTimeout(100);assert.equal((await state()).dialog,false);
await page.evaluate(()=>cb.tray(true));await shot('tray');await click('#trayExit');await press('Escape');await click('#trayOpen');
await click('#again');await click('#record');await press('Control+Shift+m');await page.waitForTimeout(250);assert.equal(await page.evaluate(()=>innerHeight),62);await press('Control+Shift+p');assert.equal(await page.evaluate(()=>paused),true);await page.evaluate(()=>cb.complete([1,1,true,""]));
await page.emulateMedia({reducedMotion:'reduce'});await click('#settings');assert.equal(await page.evaluate(()=>getComputedStyle(document.querySelector('.slider'),'::before').transitionDuration),'0s');
console.log("errors",errors);await page.setViewportSize({width:360,height:426});await click('#generalTab');await shot('narrow');
assert(await page.evaluate(()=>document.getElementById('panel').scrollWidth<=360));
assert.equal(await page.locator('select,[type=checkbox],[data-tauri-drag-region],progress,[title]').count(),0);
assert.equal(await page.locator('svg').evaluateAll(nodes=>nodes.some(node=>node.textContent.includes('undefined'))),false);
assert.deepEqual(errors,[]);await browser.close();
})().catch(e=>{console.error(e);process.exit(1)});
