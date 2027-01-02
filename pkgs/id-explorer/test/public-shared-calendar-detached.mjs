// Read-only staged and exact published Shared Calendar detached instances.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { parseArgs } from "./public-calendar-witness.mjs";

export async function exerciseDetached(module, requireCounts=false) {
  const counts=(app,conflicting,dormant)=>{
    if(!requireCounts) return;
    const r=app.records();
    if(conflicting===null) {
      assert.ok(!Object.hasOwn(r,"instance_conflicts"));
      assert.ok(!Object.hasOwn(r,"dormant_instances"));
      assert.doesNotMatch(app.view(),/Detached instances:/);
    } else {
      assert.equal(r.instance_conflicts,conflicting);
      assert.equal(r.dormant_instances,dormant);
      assert.match(app.view(),new RegExp("Detached instances: conflicts="+conflicting+" dormant="+dormant));
    }
  };
  const make=seed=>WebWasmApp.fromModule(module,BigInt(seed));
  const send=(app,lines)=>{for(const line of lines) app.update(1,line);};
  const app=await make(0);
  send(app,["add series 2026-12-10 09:00 30 Master","repeat series daily 3","range 2026-12-09 7"]);
  assert.equal(JSON.parse(app.snapshot()).v,"CALS2");
  counts(app,null,null);
  send(app,["cancel-instance series 2026-12-10 09:00","move-instance series 2026-12-11 09:00 2026-12-12 09:00 45"]);
  assert.equal(JSON.parse(app.snapshot()).v,"CALS3");
  counts(app,0,0);
  assert.equal(app.records().visible,2);
  assert.match(app.view(),/moved from 2026-12-11 09:00/);
  assert.match(app.records().freebusy,/FREEBUSY:20261212T090000Z\/20261212T094500Z/);
  const saved=app.snapshot(), cold=await make(71);
  cold.restore(saved);
  assert.equal(cold.snapshot(),saved);assert.deepEqual(cold.records(),app.records());assert.equal(cold.view(),app.view());
  send(cold,["cancel-instance series 2026-12-11 09:15"]);
  assert.equal(cold.records().last_msg,"ERROR: unknown_original_instance");assert.equal(cold.records().visible,2);
  send(cold,["clear-instance series 2026-12-10 09:00"]);
  assert.equal(cold.records().visible,3);
  assert.match(cold.records().freebusy,/FREEBUSY:20261210T090000Z\/20261210T093000Z/);
  send(cold,["move series 2026-12-20 09:00 30","range 2026-12-20 7"]);
  assert.equal(cold.records().visible,3);
  assert.equal(cold.records().conflicts,"CONFLICTS series:dormant-instance");
  counts(cold,0,2);
  assert.doesNotMatch(cold.view(),/moved from/);

  const shared=await make(0);
  send(shared,["add private-series 2026-12-10 09:00 30 Private Title","repeat private-series daily 3","grant bob edit","as bob","sync alice bob","move-instance private-series 2026-12-10 09:00 2026-12-14 10:00 45","as alice","cancel-instance private-series 2026-12-10 09:00","syncall","range 2026-12-09 14"]);
  assert.equal(shared.records().conflicts,"CONFLICTS private-series:instance");
  counts(shared,1,0);
  send(shared,["clear-instance private-series 2026-12-10 09:00"]);
  assert.equal(shared.records().conflicts,"CONFLICTS none");
  counts(shared,0,0);
  send(shared,["grant bob freebusy","syncall","viewer bob"]);
  const busy=shared.records();
  assert.equal(busy.visible,3);assert.equal(busy.conflicts,"CONFLICTS none");
  counts(shared,null,null);
  assert.doesNotMatch(JSON.stringify(busy),/Private Title|private-series/);
  assert.doesNotMatch(shared.view(),/Private Title|private-series/);
  send(shared,["as bob","cancel-instance private-series 2026-12-10 09:00"]);
  assert.equal(shared.records().last_msg,"ERROR: not_permitted private-series");

  const bad=JSON.parse(saved);
  bad.v="CALS2";
  const unmarked=JSON.stringify(bad), locked=await make(37);
  locked.restore(unmarked);
  assert.equal(locked.snapshot(),unmarked);
  assert.match(locked.records().last_msg,/unsupported shared calendar operation/);
  locked.update(1,"delete series");assert.equal(locked.snapshot(),unmarked);
  bad.v="CALS3";
  let changed=0;
  for(const replica of bad.replicas) replica.ops=replica.ops.map(line=>{
    const parts=line.split("\t");
    if(parts[4]==="exception-cancel") {parts[9]="not-a-head";changed++;}
    return parts.join("\t");
  });
  assert.ok(changed);
  const malformed=JSON.stringify(bad);
  locked.restore(malformed);
  assert.equal(locked.snapshot(),malformed);
  assert.match(locked.records().last_msg,/unsupported shared calendar operation/);
  locked.update(1,"delete series");assert.equal(locked.snapshot(),malformed);
  assert.deepEqual(JSON.parse(locked.wantsRaw()),{});
  return {coldRestore:true,conflictResolved:true,unmarkedAndMalformedPreserved:true,...(requireCounts?{countProfile:true}:{})};
}

export async function detachedWitness(version, transport=fetch, requireCounts=false) {
  parseArgs(["--expected-sha",version]);
  const origin="https://id-launchpad.developing-today.workers.dev";
  const get=async path=>{
    const r=await transport(origin+path,{method:"GET",credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(20000)});
    assert.equal(r.status,200,path);return r;
  };
  const exact=async()=>assert.equal((await(await get("/version")).json()).version,version,"publication revision changed");
  await exact();
  const catalog=await(await get("/try/player/catalog.json")).json();
  const entries=catalog.filter(e=>e.id==="cal-shared");assert.equal(entries.length,1);
  const entry=entries[0];assert.equal(entry.sourceCommit,version);assert.match(entry.wasmSha256,/^[a-f0-9]{64}$/);
  const bytes=Buffer.from(await(await get("/try/player/apps/cal-shared-web.wasm")).arrayBuffer());
  const sha=createHash("sha256").update(bytes).digest("hex");assert.equal(sha,entry.wasmSha256);
  const proof=await exerciseDetached(await WebAssembly.compile(bytes),requireCounts);await exact();
  return {id:"cal-shared",version,sha,bytes:bytes.length,...proof};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href) {
  const args=process.argv.slice(2), requireCounts=args[0]==="--counts";
  console.log(JSON.stringify(await detachedWitness(parseArgs(requireCounts?args.slice(1):args),fetch,requireCounts)));
  console.log(requireCounts?"PUBLIC_SHARED_DETACHED_COUNTS_OK":"PUBLIC_SHARED_DETACHED_OK");
}
