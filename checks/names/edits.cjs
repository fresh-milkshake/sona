const fs=require('node:fs'),vm=require('node:vm');

const js=fs.readFileSync(require('node:path').join(__dirname,'../../ui/memory.js'),'utf8');
const sandbox={rows:JSON.parse(fs.readFileSync(0,'utf-8')),answer:[]};
vm.runInNewContext(js.slice(js.indexOf('const clean='),js.indexOf('function learnEdits()'))+
  "let learned=[];for(const row of rows){const edits=changes(row.from,row.to).filter(x=>x.to===row.name); if(edits.length) learned=mergeEdits(learned,edits);}answer=learned",sandbox);
console.log(JSON.stringify(sandbox.answer))
