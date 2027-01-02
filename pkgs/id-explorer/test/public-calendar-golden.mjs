// Read-only published Personal Calendar golden recurrence-set profiles.
// All events are synthetic and remain in local guest memory.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { parseArgs } from "./public-calendar-witness.mjs";

const origin="https://id-launchpad.developing-today.workers.dev";
const event=(uid,fields)=>["BEGIN:VCALENDAR","VERSION:2.0","PRODID:-//ID golden conformance//EN","BEGIN:VEVENT","UID:"+uid,...fields,"END:VEVENT","END:VCALENDAR",""].join("\r\n");
const fixtures=[
  {
    name:"folded-gap",uid:"gap-oracle",
    fields:["DTSTART;TZID=America/New_York:20260307T023000","DURATION:PT15M","RRULE:FREQ=DAILY;COUNT=5","EXDATE;TZID=America/New_York:20260309T023000,"," 20260311T023000","SUMMARY:Gap oracle"],
    canonical:["RRULE:FREQ=DAILY;COUNT=5","EXDATE;TZID=America/New_York:20260309T023000,20260311T023000"],
    windows:[["2026-03-07",9,["2026-03-07 Sat 07:30-07:45 Gap oracle","2026-03-10 Tue 06:30-06:45 Gap oracle","2026-03-12 Thu 06:30-06:45 Gap oracle"]]],
  },
  {
    name:"first-fold",uid:"fold-oracle",
    fields:["DTSTART;TZID=America/New_York:20261031T013000","DURATION:PT15M","RRULE:FREQ=DAILY;COUNT=3","SUMMARY:Fold oracle"],
    canonical:["RRULE:FREQ=DAILY;COUNT=3"],
    windows:[["2026-10-31",5,["2026-10-31 Sat 05:30-05:45 Fold oracle","2026-11-01 Sun 05:30-05:45 Fold oracle","2026-11-02 Mon 06:30-06:45 Fold oracle"]]],
  },
  {
    name:"fold-excluded",uid:"fold-exclusion",
    fields:["DTSTART;TZID=America/New_York:20261031T013000","DURATION:PT15M","RRULE:FREQ=DAILY;COUNT=3","EXDATE;TZID=America/New_York:20261101T013000","SUMMARY:Fold exclusion"],
    canonical:["EXDATE;TZID=America/New_York:20261101T013000"],
    windows:[["2026-10-31",5,["2026-10-31 Sat 05:30-05:45 Fold exclusion","2026-11-02 Mon 06:30-06:45 Fold exclusion"]]],
  },
  {
    name:"named-multi-rdate",uid:"rdate-oracle",
    fields:["DTSTART;TZID=America/New_York:20260307T090000","DURATION:PT30M","RRULE:FREQ=DAILY;COUNT=1","RDATE;TZID=America/New_York:20260308T090000,20260309T090000","EXDATE;TZID=America/New_York:20260308T090000","SUMMARY:RDATE oracle"],
    canonical:["RDATE;TZID=America/New_York:20260308T090000,20260309T090000","EXDATE;TZID=America/New_York:20260308T090000"],
    windows:[["2026-03-07",4,["2026-03-07 Sat 14:00-14:30 RDATE oracle","2026-03-09 Mon 13:00-13:30 RDATE oracle"]]],
  },
  {
    name:"yearly-leap",uid:"leap-oracle",
    fields:["DTSTART;VALUE=DATE:20240229","RRULE:FREQ=YEARLY;COUNT=3","EXDATE;VALUE=DATE:20280229","SUMMARY:Leap oracle"],
    canonical:["RRULE:FREQ=YEARLY;COUNT=3","EXDATE;VALUE=DATE:20280229"],
    windows:[["2024-02-28",3,["2024-02-29 Thu all day Leap oracle"]],["2025-02-28",3,[]],["2028-02-28",3,[]],["2032-02-28",3,["2032-02-29 Sun all day Leap oracle"]],["2036-02-28",3,[]]],
  },
  {
    name:"monthly-bysetpos",uid:"business-oracle",
    fields:["DTSTART;VALUE=DATE:20240131","RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=4","EXDATE;VALUE=DATE:20240229","RDATE;VALUE=DATE:20240201","SUMMARY:Business oracle"],
    canonical:["RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=4","EXDATE;VALUE=DATE:20240229","RDATE;VALUE=DATE:20240201"],
    windows:[["2024-01-01",153,["2024-01-31 Wed all day Business oracle","2024-02-01 Thu all day Business oracle","2024-03-29 Fri all day Business oracle","2024-04-30 Tue all day Business oracle"]]],
  },
];
function assertWindows(guest, fixture) {
  for(const [date,days,expected] of fixture.windows) {
    guest.update(1,"agenda "+date+" "+days);
    assert.equal(guest.records().last_msg,"AGENDA "+date+" days="+days+" occurrences="+expected.length,fixture.name);
    for(const line of expected) assert.ok(guest.view().includes(line+" ["+fixture.uid+"]"),fixture.name+" expected "+line);
  }
}
export async function exerciseGolden(module) {
  for(const fixture of fixtures) {
    const guest=await WebWasmApp.fromModule(module,0n);
    guest.update(1,"import "+event(fixture.uid,fixture.fields));
    assert.equal(guest.records().last_msg,"IMPORTED added=1 replaced=0 skipped=0",fixture.name);
    assert.equal(guest.records().events,1);
    assert.equal(guest.records().tzdb_version,"2025b");
    const canonical=guest.records().ics;
    for(const line of fixture.canonical) assert.ok(canonical.includes(line),fixture.name+" canonical field");
    assertWindows(guest,fixture);
    const saved=guest.snapshot(), cold=await WebWasmApp.fromModule(module,71n);
    cold.restore(saved);
    assert.equal(cold.snapshot(),saved,fixture.name);
    assert.deepEqual(cold.records(),guest.records(),fixture.name);
    assert.equal(cold.view(),guest.view(),fixture.name);
    assertWindows(cold,fixture);
    const reimported=await WebWasmApp.fromModule(module,0n);
    reimported.update(1,"import "+canonical);
    assert.equal(reimported.records().last_msg,"IMPORTED added=1 replaced=0 skipped=0",fixture.name);
    assert.equal(reimported.records().ics,canonical,fixture.name);
    assertWindows(reimported,fixture);
    assert.deepEqual(reimported.wants().requests,[]);
  }
  return fixtures.map(f=>f.name);
}
export async function goldenWitness(version,transport=fetch) {
  parseArgs(["--expected-sha",version]);
  const get=async path=>{
    const r=await transport(origin+path,{method:"GET",credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(20000)});
    assert.equal(r.status,200,path);return r;
  };
  const exact=async()=>assert.equal((await(await get("/version")).json()).version,version,"publication revision changed");
  await exact();
  const catalog=await(await get("/try/player/catalog.json")).json();
  const entries=catalog.filter(row=>row.id==="cal-personal");assert.equal(entries.length,1);
  const entry=entries[0];assert.equal(entry.sourceCommit,version);assert.match(entry.wasmSha256,/^[a-f0-9]{64}$/);
  const bytes=Buffer.from(await(await get("/try/player/apps/cal-personal-web.wasm")).arrayBuffer());
  const sha=createHash("sha256").update(bytes).digest("hex");assert.equal(sha,entry.wasmSha256);
  const profiles=await exerciseGolden(await WebAssembly.compile(bytes));await exact();
  return {id:"cal-personal",version,sha,profiles,coldRestore:true,canonicalReimport:true};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href) {
  console.log(JSON.stringify(await goldenWitness(parseArgs(process.argv.slice(2)))));
  console.log("PUBLIC_CALENDAR_GOLDEN_OK",fixtures.length);
}
