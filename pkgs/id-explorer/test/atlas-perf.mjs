// Usage: node --expose-gc --max-old-space-size=192 test/atlas-perf.mjs
// No arguments. Uses built/try/player or the focused MIDWAY_STAGE directory.
// Oracle: replay staged WASM against a full untimed trace, including host
// inputs. Midway also has expected outcomes. Legacy tapes are short samples.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { resolve, join } from "node:path";
import { fileURLToPath } from "node:url";
import { performance } from "node:perf_hooks";
import { WebWasmApp, parseTickIntervals, parseView } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";
import { routes, replayKeys } from "../../id/examples/roc-web-wasm/test/playthroughs.mjs";
import { plays, seeds } from "../legacy-plays.mjs";
import { classics } from "../player/club/classics.mjs";

if (process.argv.length!==2) throw new Error("Unexpected argument "+process.argv[2]);
const stage=resolve(process.env.MIDWAY_STAGE || fileURLToPath(new URL("../built/",import.meta.url)),"try/player");
const started=performance.now();
const catalog=JSON.parse(await readFile(join(stage,"catalog.json"),"utf8"));
const cases=[...routes.map(([id,keys,outcome,fields])=>({id,commands:[...keys],outcome,fields})),
  ...Object.entries(plays).map(([id,commands])=>({id,commands}))];
assert.deepEqual(routes.map(r=>r[0]).sort(),[...midway.keys()].sort(),"Midway route coverage");
assert.deepEqual(Object.keys(plays).sort(),[...classics.keys()].sort(),"Legacy route coverage");
assert.equal(new Set(cases.map(c=>c.id)).size,cases.length,"Distinct games");
const object=x=>x!==null && typeof x==="object" && !Array.isArray(x);
const sorted=values=>values.toSorted((a,b)=>a-b);
const p=(ordered,fraction)=>Number(ordered[Math.ceil(fraction*ordered.length)-1].toFixed(5));

function shape(view) {
  assert.ok(typeof view==="string" && view.trim(),"nonempty game view");
  if (!view.startsWith("{")) return;
  const doc=JSON.parse(view);
  const parsed=parseView(view);
  assert.equal(parsed.kind,doc.kind,"renderable structured view");
  if (doc.kind==="screen") {
    assert.ok(Number.isInteger(parsed.width) && parsed.width>0 && Number.isInteger(parsed.height) && parsed.height>0);
    assert.equal(parsed.rows.length,parsed.height);
    assert.ok(parsed.rows.every(row=>typeof row==="string"));
  }
  if (doc.kind==="semantic") assert.ok(object(parsed.root));
}
function state(guest,id,view) {
  shape(view);
  const records=guest.recordsRaw(), wants=guest.wantsRaw();
  const data=JSON.parse(records), subscriptions=JSON.parse(wants);
  assert.ok(object(data) && object(subscriptions),"records and wants are objects");
  for (const key of ["subscribe","requests"]) {
    if (Object.hasOwn(subscriptions,key)) assert.ok(Array.isArray(subscriptions[key]),key);
  }
  // Some older guests expose domain records instead of an app_result.
  if (data.app_result!=null) {
    const result=data.app_result;
    assert.equal(result.app_id,id);
    assert.equal(typeof result.outcome,"string");
    assert.equal(typeof result.result_kind,"string");
    assert.ok(Array.isArray(result.players));
  }
  return {view,records,wants};
}

async function measure({id,commands,outcome,fields}) {
  assert.equal(catalog.filter(entry=>entry.id===id).length,1,"one catalog row");
  const bytes=await readFile(join(stage,"apps",id+"-web.wasm"));
  const seed=BigInt(seeds[id] ?? 0);
  const guest=await WebWasmApp.instantiate(bytes,seed);
  const initial=state(guest,id,guest.view());
  const trace=[], checkpoints=[], events=[];
  let now=0;
  // Resolve clocks only on the first pass. The next passes must request
  // the same subscriptions, and send the same queued input at every step.
  for (const command of replayKeys(guest,commands)) {
    let event;
    if (command==="." && midway.has(id)) {
      const [interval]=parseTickIntervals(guest.wants());
      assert.ok(interval,"clock requested before tick");
      now+=interval;
      event={cap:"time.tick",interval,now};
    } else if (command.startsWith('{"cap":')) event=JSON.parse(command);
    const send=event ? ()=>guest.sendHostEvent(event) : ()=>guest.update(1,command);
    events.push(send);
    send();
    const expected=state(guest,id,guest.view());
    trace.push(expected);
    if (outcome===null ? events.length===3 || guest.records().app_result.outcome!=="in_progress" :
        events.length===Math.ceil(commands.length/2) || events.length===commands.length) {
      for (const [w,h] of [[40,22],[120,44]]) shape(guest.layout(w,h));
      checkpoints.push({step:events.length,expected,snapshot:guest.snapshot()});
    }
  }
  assert.ok(trace.some(frame=>frame.view!==initial.view || frame.records!==initial.records),"no observed move");
  if (outcome!==undefined) {
    const result=guest.records();
    if(outcome===null) {
      assert.match(result.app_result.outcome,/^(p[1-4]|draw)$/,"practice table reached a result");
      assert.equal(result.cpu,false);
    } else assert.equal(result.app_result.outcome,outcome,"playthrough result");
    for (const [field,value] of Object.entries(fields)) assert.deepEqual(result[field],value,field);
  }
  const samples=[];
  // Short fixtures get more repeats. Timing excludes compilation, reset,
  // records, assertions, DOM, rendering, networking and host clock waits.
  const rounds=Math.max(2,Math.ceil(32/events.length));
  for (let round=0;round<rounds;round++) {
    guest.reset(seed);
    assert.deepEqual(state(guest,id,guest.view()),initial,"deterministic reset");
    for (let i=0;i<events.length;i++) {
      const start=performance.now();
      events[i]();
      const view=guest.view();
      samples.push(performance.now()-start);
      const expected=trace[i];
      assert.ok(view===expected.view && guest.recordsRaw()===expected.records &&
        guest.wantsRaw()===expected.wants,"replay diverged at step "+(i+1));
    }
  }
  // Loading into a reset model must restore what the user sees and allow
  // the same subsequent turns. Compare underlying bytes too, as stageCopy does.
  let save="ok", saveBytes=0;
  for (const {step,expected,snapshot} of checkpoints) {
    if (!snapshot || snapshot==="{}" || snapshot==="null") {
      save="unavailable";
      break;
    }
    saveBytes=Math.max(saveBytes,Buffer.byteLength(snapshot));
    guest.reset(seed);
    guest.restore(snapshot);
    if (guest.snapshot()!==snapshot) save="snapshot changed";
    else if (guest.view()!==expected.view) save="view changed";
    else if (guest.recordsRaw()!==expected.records) save="records changed";
    else if (guest.wantsRaw()!==expected.wants) save="subscriptions changed";
    if (save!=="ok") break;
    for (let i=step;i<events.length;i++) {
      events[i]();
      if (guest.view()!==trace[i].view || guest.recordsRaw()!==trace[i].records ||
          guest.wantsRaw()!==trace[i].wants) { save="continuation diverged"; break; }
    }
    if (save!=="ok") break;
  }
  const values=sorted(samples);
  const stats={id,steps:events.length,rounds,samples:values.length,median_ms:p(values,.5),p95_ms:p(values,.95),
    wasm_bytes:bytes.length,linear_bytes:guest.ex.memory.buffer.byteLength,save,max_save_bytes:saveBytes};
  console.log("Atlas game",JSON.stringify(stats));
  assert.equal(save,"ok",id+" checkpoint must restore the same view and continuation");
  return {stats,values};
}
const runs=[],failed=[];
for (const game of cases) {
  try { runs.push(await measure(game)); }
  catch (error) {
    failed.push(game.id);
    console.error("Atlas failure",game.id,error.message.slice(0,450));
  }
  // Each game allocates its own WASM memory. No module or instance is retained.
  if ((runs.length+failed.length)%6===0) globalThis.gc?.();
}
const all=sorted(runs.flatMap(run=>run.values));
const stats=runs.map(run=>run.stats);
const unsupported=stats.filter(s=>s.save!=="ok").map(s=>s.id+" ("+s.save+")");
const slowest=stats.toSorted((a,b)=>b.p95_ms-a.p95_ms)[0];
console.log("Atlas summary",JSON.stringify({
  node:process.version,platform:process.platform,arch:process.arch,games:stats.length,failed,
  total_updates:all.length,median_ms:all.length?p(all,.5):null,p95_ms:all.length?p(all,.95):null,
  highest_game_p95:slowest && [slowest.id,slowest.p95_ms],
  exact_saves:stats.length-unsupported.length,unsupported,
  elapsed_seconds:Number(((performance.now()-started)/1000).toFixed(2)),
  peak_rss_kib:process.resourceUsage().maxRSS,
}));
assert.deepEqual(failed,[],"all compiled game routes replay deterministically");
