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
  assert.equal(start.job.algorithm,"BLAKE3");
  w.close();
}
console.log("Window tests passed: automatic copy and cut, all conflict actions, stale clipboard, manual confirmation, recovery.");
