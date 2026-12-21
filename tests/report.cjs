// Exercise every offline chart control and compare its numbers with the raw log.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const {JSDOM} = require("jsdom");
const read = file => fs.readFileSync(file,"utf8");
function check(log,report,workloads) {
  const rows = read(log).trim().split(/\r?\n/).map(line => JSON.parse(line));
  assert.equal(rows.length,workloads.length*25);
  const {window:w} = new JSDOM(read(report),{runScripts:"dangerously"});
  const d = w.document;
  const metric = d.getElementById("metric");
  assert.equal(d.querySelectorAll("script[src],link[href],img[src]").length,0);
  for(const mode of ["copy","verify","audit"]) {
    d.querySelector('[data-mode="'+mode+'"]').click();
    assert.equal(metric.disabled,mode==="audit");
    const engines=mode==="verify"?["BLAKE3","tera-verify"]:["Off","shell","tera"];
    const fields=mode==="audit"?["seconds"]:["seconds","wall","cpu_seconds","peak_working_set"];
    for(const [i,field] of fields.entries()){
      metric.selectedIndex=i;
      metric.dispatchEvent(new w.Event("change"));
      const sections=d.querySelectorAll("section");
      assert.equal(sections.length,workloads.length);
      for(const [j,key] of workloads.entries()){
        const lines=sections[j].querySelectorAll(".line");
        assert.equal(lines.length,engines.length);
        for(const [n,engine] of engines.entries()){
          const trials=rows.filter(r=>r.workload===key&&r.engine===engine).sort((a,b)=>a.trial-b.trial)
            .map(r=>mode==="audit"?r.seconds+r.check_seconds:i===3?r[field]/1048576:r[field]);
          const fmt=v=>v.toFixed(i===3?1:3);
          const table=sections[j].querySelectorAll("tbody tr")[n];
          assert.deepEqual(Array.from(table.querySelectorAll("td"),c=>c.textContent),trials.map(fmt));
          const median=trials.slice().sort((a,b)=>a-b)[2];
          assert.equal(lines[n].querySelector(".value").textContent,fmt(median)+(i===3?" MiB":" s"));
          assert.equal(lines[n].querySelectorAll(".point").length,5);
        }
      }
    }
  }
  w.close();
}
check("docs/review.jsonl","docs/compare.html",["small","mixed","large"]);
check("docs/usb.jsonl","docs/usb.html",["usb-mixed"]);
check("docs/cross-volume.jsonl","docs/cross-volume.html",["small","mixed"]);
check("docs/cross-large.jsonl","docs/cross-large.html",["large"]);
console.log("All 36 single-drive, USB and cross-drive chart views match the raw logs.");
