// Run with Node + jsdom 29. The simulated IPC never touches user files.
const fs = require("node:fs");
const assert = require("node:assert/strict");
const { JSDOM } = require("jsdom");
const read = p => fs.readFileSync(p, "utf8");
const page = read("ui/index.html").replace("@SCRIPT@",()=>read("ui/app.js")).replace("@CSS@",()=>read("ui/app.css")).replace("@SCENE@",()=>read("assets/scene.svg"));
function launch() {
  const messages=[];
  const {window:w}=new JSDOM(page, {runScripts:"dangerously",beforeParse(w){
    w.ipc={postMessage:s=>messages.push(JSON.parse(s))};
    if(!w.HTMLDialogElement.prototype.showModal){
      w.HTMLDialogElement.prototype.showModal=function(){this.open=true;};
      w.HTMLDialogElement.prototype.close=function(){this.open=false;};
    }
  }});
  w.receive({init:["BLAKE3","SHA-256"],args:[],cores:32});
  const by=id=>w.document.getElementById(id);
  assert.equal(by("shell").value,"off");
  return {w,by,messages};
}
const fixture={paste:["D:\\input\\test.txt"],dest:"D:\\out"};
{
  const {w,by,messages}=launch();
  let now=0;
  w.performance.now=()=>now;
  by("shell").value="auto";
  w.receive({...fixture,cut:false,auto:true});
  w.receive({accepted:true,policy:"ask"});
  const stats={phase:["example","Copying"],offset:0,rows:[],bytes:10,total:100,checked:0,
    count:1,success:0,skipped:0,failed:0,workers:1,size:0,reused:0};
  now=1000;
  by("pause").click();
  assert.deepEqual(messages.at(-1),{cmd:"pause",on:true});
  now+=60000;
  w.receive({stats});
  assert.equal(by("headline").textContent,"Paused");
  by("pause").click();
  assert.deepEqual(messages.at(-1),{cmd:"pause",on:false});
  now+=1000;
  by("pause").click();
  by("cancel").click();
  by("approve").click();
  assert.equal(messages.at(-1).cmd,"cancel");
  w.receive({collisions:[{source:fixture.paste[0],target:"existing",incoming:32,existing:27}],moving:false});
  assert(!by("conflicts").open);
  assert.deepEqual(messages.at(-1),{cmd:"resolve",choice:"cancel"});
  now+=5000;
  w.receive({stats});
  assert.equal(by("headline").textContent,"Stopping…");
  assert(by("pause").disabled && by("cancel").disabled);
  w.receive({done:true,error:"Stopped"});
  w.receive({stats});
  assert.equal(by("headline").textContent,"Transfer stopped");
  assert.equal(by("eta").textContent,"in 2.00 s");
  assert.notEqual(by("percent").textContent,"100.0%");
  w.close();
}
for (const cut of [false,true]) {
  for(const choice of ["replace","both","skip","cancel"]){
    const {w,by,messages}=launch();
    by("shell").value="auto";
    by("shell").dispatchEvent(new w.Event("change"));
    w.receive({...fixture,cut,auto:true});
    assert.equal(by("chooser").open,false);
    assert.equal(messages.at(-1).cmd,"accept");
    w.receive({accepted:true,policy:"ask"});
    const start=messages.find(v=>v.cmd==="start");
    assert.equal(start.job.mode,cut?"move":"copy");
    assert.equal(start.fromExplorer,true);
    assert.equal(start.job.conflict,"ask");
    assert.equal(start.job.algorithm,"BLAKE3");
    assert.equal(by("confirm").open,false);
    w.receive({collisions:[{source:fixture.paste[0],target:"D:\\out\\test.txt",incoming:32,existing:27}],moving:cut});
    assert.equal(by("conflicts").open,true);
    w.document.querySelector('[data-choice="'+choice+'"]').click();
    assert.deepEqual(messages.at(-1),{cmd:"resolve",choice});
    w.close();
  }
}
{
  const {w,by,messages}=launch();
  by("shell").value="auto";
  w.receive({...fixture,cut:true,auto:true});
  w.receive({accepted:false,policy:"ask"});
  assert(!messages.some(v=>v.cmd==="start"));
  w.receive({...fixture,cut:true,auto:false});
  assert.equal(by("chooser").open,true);
  by("choose").click();
  w.receive({accepted:true,policy:"ask"});
  assert.equal(by("confirm").open,true);
  assert(!messages.some(v=>v.cmd==="start"));
  w.close();
}
{
  const {w,by,messages}=launch();
  w.receive({jobs:[{id:"123-1.job",job:{sources:fixture.paste,destination:fixture.dest,algorithm:"Off",workers:0,conflict:"skip",mode:"copy"},files:5,completed:2}]});
  by("joblist").querySelector("button").click();
  assert.equal(by("confirm").open,true);
  by("approve").click();
  const start=messages.find(v=>v.cmd==="start");
  assert.equal(start.resume,"123-1.job");
  assert.equal(start.fromExplorer,false);
  assert.equal(start.job.algorithm,"BLAKE3");
  w.close();
}
{
  const {w,by,messages}=launch();
  w.receive({jobs:[{id:"123-2.job",recheck:true,job:{sources:fixture.paste,destination:fixture.dest,algorithm:"SHA-256",workers:1,conflict:"both",mode:"move"},files:1,completed:1}]});
  const action=by("joblist").querySelector("button");
  assert.equal(action.textContent,"Recheck");
  action.click();
  assert.equal(by("confirm").open,true);
  assert(!messages.some(v=>v.cmd==="recheck"));
  by("approve").click();
  const check=messages.find(v=>v.cmd==="recheck");
  assert.equal(check.resume,"123-2.job");
  assert.equal(check.job.mode,"test");
  assert.equal(check.job.algorithm,"SHA-256");
  assert(!messages.some(v=>v.cmd==="start"));
  w.close();
}
{
  const {w,by,messages}=launch();
  const updates={automatic:true,reminders:true,version:"0.2.0",latest:"",checked:172800,busy:false,newer:false};
  w.receive({updates});
  by("gear").click();
  by("updatesOpen").click();
  assert.equal(by("updates").open,true);
  assert.match(by("releaseStatus").textContent,/No public/);
  assert(by("viewRelease").hidden);
  by("previewReminder").click();
  assert.deepEqual(messages.at(-1),{cmd:"previewReminder"});
  assert(by("remind").checked);
  by("checkNow").click();
  assert.deepEqual(messages.at(-1),{cmd:"check"});
  w.receive({updates:{...updates,busy:true}});
  assert(by("checkNow").disabled);
  w.receive({updates:{...updates,newer:true,latest:"0.3.0"}});
  assert(!by("viewRelease").hidden);
  assert.match(by("releaseStatus").textContent,/0.3.0/);
  by("viewRelease").click();
  assert.deepEqual(messages.at(-1),{cmd:"releases"});
  by("remind").click();
  assert.deepEqual(messages.at(-1),{cmd:"prefs",automatic:true,reminders:false});
  w.receive({updates:{...updates,error:"Offline"}});
  assert.equal(by("releaseStatus").textContent,"Offline");
  by("updatesClose").click();
  assert(!by("updates").open);
  w.close();
}
console.log("Window tests passed: pause and stop, updates and reminders, read-only recheck, automatic copy and cut, all conflict actions, stale clipboard, manual confirmation, recovery.");
