// Run with Node + jsdom 29. The simulated IPC never touches user files.
const fs = require("node:fs");
const assert = require("node:assert/strict");
const { JSDOM } = require("jsdom");
const read = p => fs.readFileSync(p, "utf8");
const words = l => JSON.stringify({lang:l,table:l==="en"?{}:JSON.parse(read("lang/"+l+".json")),en:JSON.parse(read("lang/en.json"))}).replaceAll("<","\\u003c");
const page = read("ui/index.html").replace("@SCRIPT@",()=>read("ui/words.js")+read("ui/app.js")).replace("@WORDS@",()=>words("en")).replace("@CSS@",()=>read("ui/themes.css")+read("ui/app.css")).replace("@SCENE@",()=>read("assets/scene.svg"));
let through=0;
function launch() {
  const messages=[];
  const {window:w}=new JSDOM(page, {runScripts:"dangerously",beforeParse(w){
    w.ipc={postMessage:s=>messages.push(JSON.parse(s))};
    if(!w.HTMLDialogElement.prototype.showModal){
      w.HTMLDialogElement.prototype.showModal=function(){this.open=true;};
      w.HTMLDialogElement.prototype.close=function(){this.open=false;};
    }
  }});
  w.receive({init:["BLAKE3","SHA-256"],add:[]});
  // One line for each window that came through all its checks, for the test program to count.
  const close=w.close.bind(w);
  w.close=()=>{close();console.log("ok   window "+(++through));};
  const by=id=>w.document.getElementById(id);
  assert.equal(by("shell").value,"off");
  return {w,by,messages};
}
{
  // The installed Hikyaku asks in Explorer. One that isn't installed only knows Ctrl + V while it is open.
  const {w,by,messages}=launch();
  assert.ok(by("whenInstalled").hidden&&!by("whenPortable").hidden);
  w.receive({explorer:{way:"windows",menu:false}});
  assert.ok(!by("whenInstalled").hidden&&by("whenPortable").hidden);
  assert.equal(by("inExplorer").value,"windows");
  by("inExplorer").value="ask";by("inExplorer").onchange();
  assert.deepEqual(messages.at(-1),{cmd:"explorer in",way:"ask",menu:false});
  by("inMenu").checked=true;by("inMenu").onchange();
  assert.deepEqual(messages.at(-1),{cmd:"explorer in",way:"ask",menu:true});
  // It couldn't be done: the switch goes back.
  w.receive({explorer:{way:"windows",menu:false}});
  assert.ok(by("inExplorer").value==="windows"&&!by("inMenu").checked);
  w.close();
}
{
  // Pasted in Explorer: it starts at once, with a check, whatever was chosen in the window before.
  const files=["D:\\in\\a.txt","D:\\in\\b"];
  for(const [what,mode] of [["copy","copy"],["move","move"]]){
    const {w,by,messages}=launch();
    w.receive({init:["BLAKE3","SHA-256"],add:[],explorer:{way:"ask",menu:true},settings:true,
      choices:{algorithm:"SHA-256",conflict:"replace",originals:"delete"},request:{what,files,dest:"E:\\to"}});
    const started=messages.filter(m=>m.cmd==="start");
    assert.equal(started.length,1);
    const j=started[0].job;
    assert.deepEqual([j.sources,j.destination,j.mode,j.algorithm,j.conflict,j.originals],[files,"E:\\to",mode,"BLAKE3","ask","bin"]);
    assert.ok(!by("settings").open);
    w.close();
  }
  // "Copy with Hikyaku to…": the folder is asked for, nothing starts.
  const {w,messages}=launch();
  w.receive({init:["BLAKE3"],add:[],request:{what:"move to",files,dest:""}});
  assert.ok(!messages.some(m=>m.cmd==="start"));
  assert.deepEqual(messages.at(-1),{cmd:"pick",kind:"destination"});
  w.close();
}
const fixture={paste:["D:\\input\\test.txt"],dest:"D:\\out"};
{
  const {w,by,messages}=launch();
  let now=0;
  w.performance.now=()=>now;
  by("shell").value="auto";
  w.receive({...fixture,cut:false,auto:true});
  w.receive({accepted:true,policy:"ask"});
  const stats={phase:["example","Copying"],bytes:10,total:100,checked:0,
    count:1,success:0,skipped:0,failed:0,workers:1,size:0,reused:0,work:[10,200]};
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
  w.receive({count:1,collisions:[{source:fixture.paste[0],target:"existing",incoming:32,existing:27}],moving:false});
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
{
  // What is left of the time, and what moves: from a quick start over a drive that freezes to many small files.
  const {w,by}=launch();
  let now=0;
  w.performance.now=()=>now;
  w.receive({add:fixture.paste,dest:fixture.dest});
  by("go").click();
  const GiB=2**30, whole=200*GiB;
  let done=0, files=0;
  const tick=(more,fewer={})=>{
    now+=200; done+=more;
    w.receive({generation:1,stats:{phase:["D:\\a","Copying"],bytes:done/2,checked:done/2,total:100*GiB,count:20000,success:files,
      skipped:0,failed:0,size:0,reused:0,work:[done+files*2**21,whole],silent:false,eased:false,...fewer}});
  };
  const eta=()=>by("eta").textContent;
  for(let i=0;i<50;i++) tick(GiB/5);
  assert.equal(eta(),"3m 10s left");
  // Nothing moves: no time at all, whatever the numbers say, and no old speed.
  tick(0);
  assert.match(eta(),/^3m \d+s left$/);
  for(let i=0;i<100;i++) tick(0,{silent:true});
  assert.equal(eta(),"Waiting for the drive");
  assert.equal(by("speed").textContent,"—");
  assert.match(by("phase").textContent,/isn’t answering\. Hikyaku waits/);
  // It answers again. Its silence counts: 20 of 30 seconds were nothing.
  tick(GiB/5,{eased:true});
  assert.match(eta(),/^9m \d+s left$/);
  assert.match(by("phase").textContent,/Fewer files at once/);
  assert.notEqual(by("speed").textContent,"—");
  // Hardly any bytes, but 2,000 files a second, and the graph shows them.
  for(let i=0;i<50;i++){files+=400;tick(1000);}
  assert.match(by("phase").textContent,/^Many small files · [\d,]+ per second$/);
  const height=id=>Number(by(id).getAttribute("d").split(",").at(-1));
  assert(height("line")>83 && height("each")<10,"bytes at the bottom, files at the top");
  // As good as nothing isn't millions of hours.
  for(let i=0;i<400;i++) tick(10);
  assert.equal(eta(),"More than a day left");
  for(let i=0;i<400;i++) tick(0);
  assert.equal(eta(),"");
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
    w.receive({count:1,collisions:[{source:fixture.paste[0],target:"D:\\out\\test.txt",incoming:32,existing:27}],moving:cut});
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
  // Nothing is lost by this move: the originals go to the Recycle Bin.
  assert.equal(messages.filter(v=>v.cmd==="start").length,1);
  assert.equal(messages.find(v=>v.cmd==="start").job.originals,"bin");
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
  assert.equal(start.job.algorithm,"Off");
  w.close();
}
{
  const {w,by,messages}=launch();
  w.receive({jobs:[{id:"123-2.job",closed:true,checkable:1,job:{sources:fixture.paste,destination:fixture.dest,algorithm:"SHA-256",workers:1,conflict:"both",mode:"move"},files:1,completed:1}]});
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
    assert.deepEqual(messages.at(-1),{cmd:"refreshUpdates"});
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
    assert.deepEqual(messages.at(-1),{cmd:"prefs",reminders:false});
    by("autoCheck").click();
    assert.deepEqual(messages.at(-1),{cmd:"prefs",automatic:false});
    w.receive({updates:{...updates,checked:1e18,latest:"0.3.0",stale:true}});
    assert.match(by("releaseStatus").textContent,/expired/);
    assert.equal(by("lastCheck").textContent,"");
    assert(by("viewRelease").hidden);
    assert.equal(by("updatesOpen").textContent,"Check for updates");
    w.receive({updates:{...updates,automatic:false,reminders:false,storageError:"Unrecognized settings"}});
    assert.match(by("settingsWarning").textContent,/paused/);
    assert(!by("settingsWarning").hidden);
    assert(by("autoCheck").disabled && by("remind").disabled);
    assert(!by("checkNow").disabled);
  w.receive({updates:{...updates,error:"Offline"}});
    assert(by("settingsWarning").hidden);
    assert(!by("autoCheck").disabled && !by("remind").disabled);
  assert.equal(by("releaseStatus").textContent,"Offline");
  by("updatesClose").click();
  assert(!by("updates").open);
  w.close();
}
{
  const {w,by,messages}=launch();
  w.document.querySelector('[data-mode="test"]').click();
  w.receive({add:["D:\\input"]});
  by("importList").click();
  assert.deepEqual(messages.at(-1),{cmd:"pick",kind:"manifest"});
  w.receive({manifest:"D:\\checksums.sha256"});
  assert.equal(by("algorithm").value,"SHA-256");
  assert.equal(by("listName").textContent,"checksums.sha256");
  assert(by("expected").hidden);
  by("go").click();
  const start=messages.find(v=>v.cmd==="start");
  assert.equal(start.job.mode,"test");
  assert.equal(start.manifest,"D:\\checksums.sha256");
  w.receive({done:true,clean:true,exportable:true});
  by("report").click();
  assert(!by("exportList").hidden);
  by("exportList").click();
  assert.deepEqual(messages.at(-1),{cmd:"manifestSave",algorithm:"SHA-256"});
  by("details").close();
  by("again").click();
  assert(!by("expected").hidden && by("listName").hidden);
  w.close();
}
{
  const {w,by,messages}=launch();
  w.receive({jobs:[{id:"124-1.job",revision:"resume-rev",job:{sources:fixture.paste,destination:fixture.dest,algorithm:"BLAKE3",workers:1,conflict:"replace",mode:"copy"},files:1,completed:0}]});
  by("joblist").querySelector("button").click();
  assert.match(by("explain").textContent,/files you approved/);
  by("approve").click();
  const start=messages.find(v=>v.cmd==="start");
  assert.equal(start.resume,"124-1.job");
  assert.equal(start.revision,"resume-rev");
  assert.equal(start.job.conflict,"ask");
  w.close();
}
{
  // An entry leaves the list only after a question, and only that one.
  const {w,by,messages}=launch();
  const job={mode:"move",sources:fixture.paste,destination:fixture.dest,workers:2,algorithm:"BLAKE3",conflict:"replace"};
  by("recovery").click();
  w.receive({jobs:[{id:"215-1.job",revision:"a",files:2,completed:1,job},{id:"214-1.job",problem:"Damaged"}],request:messages.at(-1).request});
  const remove=()=>[...by("joblist").querySelectorAll("button")].filter(b=>b.textContent==="Remove");
  remove()[0].click();
  assert.match(by("explain").textContent,/Finished copies and originals stay/);
  by("confirm").close();
  assert(!messages.some(v=>v.cmd==="forget"));
  remove()[0].click();
  by("approve").click();
  assert.deepEqual(messages.at(-1),{cmd:"forget",id:"215-1.job"});
  // Its unfinished copies can't be reached: the entry stays, and only a second yes lets go of it.
  w.receive({leftover:"215-1.job",why:"E: can’t be reached."});
  assert.equal(by("joblist").childElementCount,2);
  assert(by("confirm").open);
  assert.match(by("explain").textContent,/^E: can’t be reached\.[^]*-partial/);
  by("confirm").close();
  assert.deepEqual(messages.at(-1),{cmd:"forget",id:"215-1.job"});
  w.receive({leftover:"215-1.job",why:"E: can’t be reached."});
  by("approve").click();
  assert.deepEqual(messages.at(-1),{cmd:"forget",id:"215-1.job",anyway:true});
  w.receive({forgot:"215-1.job"});
  assert.equal(by("joblist").childElementCount,1);
  remove()[0].click();
  by("approve").click();
  assert.deepEqual(messages.at(-1),{cmd:"forget",id:"214-1.job"});
  w.close();
}
{
  // Deleting for good is always asked, never remembered. The rest is.
  const {w,by,messages}=launch();
  const set=(id,value)=>{by(id).value=value;by(id).onchange();};
  w.receive({add:fixture.paste,dest:fixture.dest});
  assert.equal(by("dest").textContent,fixture.dest);
  assert(by("after").hidden);
  w.document.querySelector('[data-mode="move"]').click();
  assert(!by("after").hidden);
  set("originals","keep");
  set("conflict","skip");
  const kept=messages.filter(v=>v.cmd==="choices").at(-1).choices;
  assert.deepEqual(kept,{algorithm:"BLAKE3",conflict:"skip",originals:"keep",workers:"0"});
  set("originals","delete");
  assert.equal(messages.filter(v=>v.cmd==="choices").at(-1).choices.originals,"keep");
  by("go").click();
  assert(by("confirm").open);
  assert(!messages.some(v=>v.cmd==="start"));
  assert.match(by("explain").textContent,/deleted for good/);
  // Another transfer starts from Explorer: the question goes, and can't be answered later.
  const late=by("approve").onclick;
  w.receive({...fixture,cut:false,auto:false});
  by("choose").click();
  w.receive({accepted:true,policy:"ask"});
  assert(!by("confirm").open);
  late();
  assert.equal(messages.filter(v=>v.cmd==="start").length,1);
  assert.equal(messages.find(v=>v.cmd==="start").job.originals,"bin");
  w.close();
}
{
  // Damaged or unsafe saved choices change nothing.
  const {w,by}=launch();
  w.receive({init:["BLAKE3"],theme:"nothing",add:[],choices:{algorithm:"Off",conflict:"replace",originals:"delete",workers:"-1",extra:1}});
  assert.equal(w.document.body.className,"pine");
  assert.equal(by("conflict").value,"ask");
  assert.equal(by("originals").value,"bin");
  assert.equal(by("algorithm").value,"BLAKE3");
  assert.equal(by("workers").value,"0");
  w.close();
}
{
  // Failures first, in parts, and tried again.
  const {w,by,messages}=launch();
  w.receive({add:fixture.paste,dest:fixture.dest});
  by("go").click();
  w.receive({done:true,clean:false});
  w.receive({generation:1,stats:{phase:["",""],bytes:9,total:10,checked:9,count:3,success:1,skipped:1,failed:1,
    size:3,reused:0,work:[18,20],problem:"b.txt: Another program has it open",farewell:null}});
  assert.equal(by("percent").textContent,"100.0%");
  assert.equal(by("headline").textContent,"Needs attention");
  assert.match(by("path").textContent,/b\.txt/);
  by("report").click();
  let ask=messages.at(-1);
  assert.deepEqual([ask.cmd,ask.kind,ask.offset],["rows","failed",0]);
  w.receive({rows:[{source:"C:\\old",status:"Failed",detail:"stale"}],offset:0,kind:"all",more:false,request:ask.request-1});
  assert(!by("items").textContent.includes("stale"));
  w.receive({rows:[{source:"C:\\b<b>.txt",target:"",status:"Failed",hash:"",detail:"Open elsewhere"}],offset:0,kind:"failed",more:true,request:ask.request});
  assert.match(by("items").textContent,/Failed · b<b>\.txt/);
  assert(!by("more").hidden);
  by("more").click();
  assert.equal(messages.at(-1).offset,1);
  by("details").close();
  assert(!by("retry").hidden);
  by("retry").click();
  assert.deepEqual(messages.at(-1),{cmd:"retry"});
  w.receive({retry:{id:"9-1.job",revision:"r"}});
  const again=messages.filter(v=>v.cmd==="start").at(-1);
  assert.equal(again.resume,"9-1.job");
  assert.equal(again.revision,"r");
  w.receive({done:true,clean:true});
  w.receive({retry:null});
  assert.equal(messages.filter(v=>v.cmd==="start").length,2);
  w.close();
}
for(const result of ["pass","stop","hold","skipped","error"]) {
  const {w,by,messages}=launch();
  const starts=()=>messages.filter(v=>v.cmd==="start");
  for (const [i,name] of ["first","second","third"].entries()) {
    w.receive({add:["D:\\in\\"+name]});
    w.receive({dest:"D:\\out\\"+name});
    by("workers").value=i?"2":"48";
    by("algorithm").value=i===1 ? "SHA-256" : "BLAKE3";
    by("enqueue").click();
  }
  assert.equal(starts().length,0);
  assert.deepEqual(messages.filter(v=>v.cmd==="waiting").at(-1),{cmd:"waiting",count:3});
  w.receive({confirmExit:true});
  assert(by("confirm").open);
  by("confirm").close();
  by("queueOpen").click();
  by("queueRows").querySelector('[aria-label="Down · copy 1"]').click();
  assert.equal(w.document.activeElement.getAttribute("aria-label"),"Down · copy 2");
  by("queueRows").querySelector('[aria-label="Remove · copy 3"]').click();
  assert.equal(w.document.activeElement.getAttribute("aria-label"),"Remove · copy 2");
  assert.equal(by("queueRows").children.length,2);
  by("runQueue").click();
  assert.equal(starts().length,1);
  assert.equal(starts()[0].job.sources[0],"D:\\in\\second");
  assert.equal(starts()[0].job.workers,2);
  assert.equal(starts()[0].job.algorithm,"SHA-256");
  if(result==="hold"){
    by("queueProgress").click();
    by("holdQueue").click();
    by("queueClose").click();
  } else if(result==="stop"){
    by("cancel").click();
    by("approve").click();
  }
  w.receive({done:true,clean:result!=="skipped",error:result==="error"?"Lost access":null});
  if(result==="pass"){
    assert.equal(starts().length,2);
    const headline=by("headline").textContent;
    w.receive({generation:1,stats:{phase:["","stale"]}});
    assert.equal(by("headline").textContent,headline);
  } else {
    assert.equal(starts().length,1);
    by("queueProgress").click();
    assert.equal(by("queueRows").children.length,1);
    by("runQueue").click();
  }
  assert.equal(starts()[1].job.destination,"D:\\out\\first");
  assert.equal(starts()[1].job.workers,48);
  assert(!starts()[1].fromExplorer);
  w.close();
}
{
  const {w,by,messages}=launch();
  w.receive({add:fixture.paste});
  w.receive({dest:fixture.dest});
  by("algorithm").value="Off";
  by("enqueue").click();
  by("algorithm").value="BLAKE3";
  by("conflict").value="newer";
  by("enqueue").click();
  w.document.querySelector('[data-mode="move"]').click();
  assert(by("enqueue").hidden);
  by("enqueue").click();
  by("queueOpen").click();
  assert.equal(by("queueRows").children.length,0);
  assert(!messages.some(v=>v.cmd==="start"));
  w.close();
}
{
  const {w,by,messages}=launch();
  const row=(n)=>({id:n+"-1.job",revision:"rev-"+n,closed:true,checkable:1,files:1,completed:1,job:{
    mode:"copy",algorithm:"BLAKE3",workers:1,conflict:"skip",
    sources:["C:\\incoming\\first.txt","C:\\incoming\\second-"+n+".txt"],destination:"D:\\output"}});
  by("recovery").click();
  const stale=messages.at(-1);
  assert.equal(stale.cmd,"jobs");
  by("jobs").close();
  w.receive({jobs:[row(100)],request:stale.request});
  assert(!by("jobs").open);
  by("recovery").click();
  const active=messages.at(-1);
  w.receive({jobs:[row(100)],request:stale.request});
  assert.equal(by("joblist").childElementCount,0);
  w.receive({historyError:"Access denied",request:active.request});
  assert.equal(by("olderJobs").textContent,"Retry");
  by("olderJobs").click();
  assert.equal(messages.at(-1).before,null);
  w.receive({jobs:[row(10),{id:"8-1.job",problem:"<img src=x>"}],request:messages.at(-1).request,older:"10-1.job"});
  assert.equal(by("joblist").querySelector("img"),null);
  by("jobType").value="problem";
  by("jobType").onchange();
  assert.equal(by("joblist").querySelectorAll(".item:not([hidden])").length,1);
  by("jobType").value="closed";
  by("jobSearch").value="SECOND-7";
  by("jobSearch").oninput();
  assert.match(by("jobStatus").textContent,/No matches/);
  by("olderJobs").click();
  const older=messages.at(-1);
  assert.equal(older.before,"10-1.job");
  w.receive({jobs:[row(10),row(7)],request:older.request});
  assert.equal(by("joblist").childElementCount,3);
  assert.equal(by("joblist").querySelectorAll(".item:not([hidden])").length,1);
  assert(by("olderJobs").hidden);
  by("jobAction2").click();
  assert.match(by("explain").textContent,/second-7/);
  by("confirm").close();
  assert(by("jobs").open);
  assert.equal(by("jobSearch").value,"SECOND-7");
  assert(messages.every(m=>m.cmd!=="start"&&m.cmd!=="recheck"));
  by("jobAction2").click();
  by("approve").click();
  assert(!by("jobs").open);
  assert.equal(messages.find(m=>m.cmd==="recheck").resume,"7-1.job");
  assert.equal(messages.find(m=>m.cmd==="recheck").revision,"rev-7");
  w.close();
}
console.log("Window tests passed: manifests, copy queue, pause and stop, updates and reminders, read-only recheck, automatic copy and cut, all conflict actions, stale clipboard, manual confirmation, recovery.");
require("./languages.cjs").run().catch(e => { console.error(e); process.exitCode = 1; });
