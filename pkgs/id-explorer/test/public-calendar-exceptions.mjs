// Read-only published Personal Calendar: DATE + named wall-time exceptions.
// Synthetic events are instantiated locally; no account or host mutations.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { parseArgs } from "./public-calendar-witness.mjs";

const origin = "https://id-launchpad.developing-today.workers.dev";
export async function exceptionWitness(version, transport = fetch) {
  parseArgs(["--expected-sha",version]);
  const get = async path => {
    const r=await transport(origin+path,{method:"GET",credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(20000)});
    assert.equal(r.status,200,path); return r;
  };
  const exact=async()=>assert.equal((await (await get("/version")).json()).version,version,"publication revision changed");
  await exact();
  const catalog=await (await get("/try/player/catalog.json")).json();
  const entries=catalog.filter(e=>e.id==="cal-personal");
  assert.equal(entries.length,1);
  const entry=entries[0];
  assert.equal(entry.sourceCommit,version);
  assert.match(entry.wasmSha256,/^[a-f0-9]{64}$/);
  const bytes=Buffer.from(await (await get("/try/player/apps/cal-personal-web.wasm")).arrayBuffer());
  const sha=createHash("sha256").update(bytes).digest("hex");
  assert.equal(sha,entry.wasmSha256);
  const module=await WebAssembly.compile(bytes);
  const guest=await WebWasmApp.fromModule(module,0n);
  const send=line=>guest.update(1,line);
  const records=()=>guest.records();
  assert.equal(records().tzdb_version,"2025b");
  const rows=[
    "BEGIN:VCALENDAR",
    "BEGIN:VEVENT","UID:spring","DTSTART;TZID=America/New_York:20260307T090000","DURATION:PT30M","RRULE:FREQ=DAILY;COUNT=3","SUMMARY:Master spring","END:VEVENT",
    "BEGIN:VEVENT","UID:spring","RECURRENCE-ID;TZID=America/New_York:20260307T090000","DTSTART;TZID=America/New_York:20260309T100000","DURATION:PT45M","SUMMARY:Moved spring","END:VEVENT",
    "BEGIN:VEVENT","UID:spring","RECURRENCE-ID;TZID=America/New_York:20260308T090000","STATUS:CANCELLED","END:VEVENT",
    "BEGIN:VEVENT","UID:dates","DTSTART;VALUE=DATE:20261230","DURATION:P1D","RRULE:FREQ=DAILY;COUNT=3","SUMMARY:Master date","END:VEVENT",
    "BEGIN:VEVENT","UID:dates","RECURRENCE-ID;VALUE=DATE:20261230","DTSTART;VALUE=DATE:20270102","DURATION:P2D","SUMMARY:Moved date","END:VEVENT",
    "BEGIN:VEVENT","UID:dates","RECURRENCE-ID;VALUE=DATE:20261231","STATUS:CANCELLED","END:VEVENT",
    "END:VCALENDAR"
  ];
  for(const row of rows) send("ics "+row);
  assert.equal(records().last_msg,"IMPORTED added=6 replaced=0 skipped=0");
  assert.equal(records().events,2);
  assert.match(records().ics,/RECURRENCE-ID;TZID=America\/New_York:20260307T090000/);
  assert.match(records().ics,/RECURRENCE-ID;VALUE=DATE:20261230/);
  assert.equal(JSON.parse(guest.snapshot()).v,"CAL4");
  send("month 2026-03"); assert.equal(records().month_occurrences,2);
  send("agenda 2026-03-09 1"); assert.match(guest.view(),/Moved spring/);
  assert.match(guest.view(),/moved from 2026-03-07 14:00/);
  send("month 2026-12"); assert.equal(records().month_occurrences,0);
  send("month 2027-01"); assert.equal(records().month_occurrences,2);
  send("agenda 2027-01-02 1"); assert.match(guest.view(),/Moved date/);
  assert.match(guest.view(),/moved from 2026-12-30/);
  assert.deepEqual(guest.wants().requests,[]);
  const saved=guest.snapshot();
  const restored=await WebWasmApp.fromModule(module,71n);
  restored.restore(saved);
  assert.equal(restored.snapshot(),saved);
  assert.deepEqual(restored.records(),records());
  assert.equal(restored.view(),guest.view());
  // A subsequent explicit import can address the saved canonical master
  // without resubmitting its original file or changing unrelated instances.
  const updateRows=lines=>{
    for(const line of ["BEGIN:VCALENDAR","BEGIN:VEVENT","UID:spring",...lines,"END:VEVENT","END:VCALENDAR"])
      restored.update(1,"ics "+line);
  };
  const cancel=["RECURRENCE-ID;TZID=America/New_York:20260307T090000","STATUS:CANCELLED"];
  updateRows(cancel);
  assert.equal(restored.records().last_msg,"IMPORTED added=0 replaced=1 skipped=0");
  assert.equal(restored.records().events,2);
  restored.update(1,"month 2026-03");
  assert.equal(restored.records().month_occurrences,1);
  restored.update(1,"agenda 2026-03-09 1");
  assert.match(restored.view(),/Master spring/);
  assert.doesNotMatch(restored.view(),/Moved spring/);
  const ics=restored.records().ics;
  updateRows(["RECURRENCE-ID;TZID=America/New_York:20260309T090000","STATUS:CANCELLED","SEQUENCE:1"]);
  assert.equal(restored.records().last_msg,"IMPORTED added=0 replaced=0 skipped=1 reasons=recurrence_id");
  assert.equal(restored.records().ics,ics,"untracked sequence must not mutate canonical recurrence");
  assert.equal(restored.records().month_occurrences,1);
  const final=restored.snapshot(), again=await WebWasmApp.fromModule(module,123n);
  again.restore(final);
  assert.equal(again.snapshot(),final);
  assert.deepEqual(again.records(),restored.records());
  assert.equal(again.view(),restored.view());
  assert.deepEqual(again.wants().requests,[]);
  // Pure guest rehearsal of host replies. No real schedule, clock request,
  // notification, or account is touched by this witness.
  const now=Date.UTC(2026,11,9,12);
  const clock=app=>{
    const req=app.wants().requests.find(q=>q.cap==="time.now");
    assert.ok(req,"guest requests synthetic current time");
    app.update(0,JSON.stringify({cap:"result",id:req.id,ok:true,value:{now}}));
  };
  const fire=(app,id)=>app.update(0,JSON.stringify({cap:"schedule",event:"fired",id}));
  const calendar=await WebWasmApp.fromModule(module,0n);
  const alarmIcs=["BEGIN:VCALENDAR","BEGIN:VEVENT","UID:series","DTSTART:20261210T090000Z","DURATION:PT30M","RRULE:FREQ=DAILY;COUNT=3","SUMMARY:Master","BEGIN:VALARM","TRIGGER:-PT15M","END:VALARM","END:VEVENT",
    "BEGIN:VEVENT","UID:series","RECURRENCE-ID:20261210T090000Z","DTSTART:20261212T090000Z","SUMMARY:Moved","END:VEVENT",
    "BEGIN:VEVENT","UID:series","RECURRENCE-ID:20261211T090000Z","STATUS:CANCELLED","END:VEVENT","END:VCALENDAR"].join("\n");
  calendar.update(1,"import "+alarmIcs);
  assert.equal(calendar.records().last_msg,"IMPORTED added=3 replaced=0 skipped=0");
  clock(calendar);
  const schedule=calendar.wants().requests.filter(q=>q.cap==="schedule.at");
  assert.equal(schedule.length,1);
  assert.deepEqual(schedule[0].args,{id:"alarm-1",at:Date.UTC(2026,11,12,8,45)});
  assert.equal(calendar.records().alarms_scheduled,1);
  const pending=calendar.snapshot(), coldAlarm=await WebWasmApp.fromModule(module,37n);
  coldAlarm.restore(pending);
  assert.equal(coldAlarm.snapshot(),pending);
  fire(calendar,schedule[0].args.id);
  assert.equal(calendar.records().last_msg,"ALARM series Moved | Master at 2026-12-12 09:00");
  assert.equal(calendar.records().alarms_fired,1);
  assert.equal(calendar.records().alarms_scheduled,0);
  const stale=await WebWasmApp.fromModule(module,0n);
  for(const command of ["add 2026-12-10 09:00 30 Master","repeat ev1 daily count 3","alarm ev1 15"]) stale.update(1,command);
  clock(stale);
  const initial=stale.wants().requests.find(q=>q.cap==="schedule.at");
  assert.equal(initial.args.at,Date.UTC(2026,11,10,8,45));
  stale.update(1,"import "+["BEGIN:VCALENDAR","BEGIN:VEVENT","UID:ev1","RECURRENCE-ID:20261210T090000Z","STATUS:CANCELLED","END:VEVENT","END:VCALENDAR"].join("\n"));
  const beforeFire=stale.records().last_msg;
  assert.equal(beforeFire,"IMPORTED added=1 replaced=0 skipped=0");
  fire(stale,initial.args.id);
  assert.equal(stale.records().alarms_fired,0);
  assert.equal(stale.records().last_msg,beforeFire);
  const next=stale.wants().requests.filter(q=>q.cap==="schedule.at");
  assert.ok(next.some(q=>q.args.at===Date.UTC(2026,11,11,8,45)),"next uncancelled occurrence scheduled");
  assert.equal(stale.records().alarms_scheduled,1);
  await exact();
  return {id:"cal-personal",version,bytes:bytes.length,sha,profiles:["DATE","TZID","standalone","inherited-alarm"],coldRestore:true,syntheticHostReplies:true};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href) {
  console.log(JSON.stringify(await exceptionWitness(parseArgs(process.argv.slice(2)))));
  console.log("PUBLIC_CALENDAR_EXCEPTIONS_OK");
}
