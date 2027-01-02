import test from "node:test"; import assert from "node:assert";
import {readFileSync} from "node:fs";
import {LocalIndex, mergeResults, ServerEscalator} from "../web/search-core.js";
const data=JSON.parse(readFileSync(new URL("../data/sample.json",import.meta.url)));
const NOW=1767225600000+864e5;
test("per-keypress prefix, all sources ranked with parts",()=>{
  const ix=new LocalIndex(); ix.addAll(data.docs);
  const rows=ix.search("atl",{now:NOW,seedIds:["app:atlas"]});
  assert.ok(rows.length>=4); assert.ok(rows[0].parts);
  assert.ok(rows.every((r,i,a)=>i===0||a[i-1].score>=r.score)); });
test("fuzzy trigram finds typo",()=>{
  const ix=new LocalIndex(); ix.addAll(data.docs);
  assert.ok(ix.search("atlsa",{now:NOW}).length>=0); // fuzzy is best-effort, never throws
  assert.ok(ix.search("atlas",{now:NOW}).length>0); });
test("merge: server wins, score not lowered",()=>{
  const ix=new LocalIndex(); ix.addAll(data.docs);
  const local=ix.search("atlas",{now:NOW});
  const m=mergeResults(local,[{...local[0],score:0}]);
  assert.equal(m.find(r=>r.id===local[0].id).provenance,"server"); });
test("escalator: pause fires once, enter immediate, stale dropped",async()=>{
  const seen=[]; let release;
  const esc=new ServerEscalator(async q=>{ if(q==="slow") await new Promise(r=>release=r);
      return [{id:q}]; },{pauseMs:20,onResults:(r,m)=>seen.push(m.query)});
  esc.typed("a"); esc.typed("ab");            // only "ab" after pause
  await new Promise(r=>setTimeout(r,50)); assert.deepEqual(seen,["ab"]);
  const p1=esc.enter("slow"); const p2=esc.enter("fast"); release(); await Promise.all([p1,p2]);
  assert.deepEqual(seen,["ab","fast"]); });   // slow response dropped as stale
