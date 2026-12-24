import assert from "node:assert/strict";
import test from "node:test";
import { presenceClient } from "../community/presence.mjs";

const visit={id:"chat",owner:"viewer",shard:1};
test("presence coalesces renewals and leaves immediately during a pending ping",async()=>{
  const calls=[];
  let fail;
  const launch=presenceClient(cmd=>{
    calls.push(cmd);
    if (cmd.op==="ping" && cmd.lease.revision===2)
      return new Promise((_,reject)=>{ fail=reject; });
    return {id:cmd.id}; // v1 server
  },{now:()=>20,uuid:()=>String(calls.length)});
  const first=launch(visit);
  await first.ping();
  const pending=first.ping();
  await first.ping();
  await first.leave();
  await first.leave();
  const next=launch(visit);
  await next.ping();
  fail(new Error("delayed"));
  await pending;
  await first.ping();
  assert.deepEqual(calls.map(({op,lease:l})=>[op,l.session,l.started,l.revision]),[
    ["ping","0",20,1],["ping","0",20,2],["leave","0",20,3],["ping","3",21,1],
  ]);
});
test("a rejected lease stops renewing and does not disturb its replacement",async()=>{
  const calls=[];
  const launch=presenceClient(cmd=>{ calls.push(cmd); return {id:cmd.id,applied:false}; });
  const current=launch(visit);
  await current.ping();
  await current.ping();
  await current.leave();
  assert.equal(calls.length,1);
  assert.match(calls[0].lease.session,/^[a-f0-9-]{36}$/);
});
test("legacy hosts send only the original fields",async()=>{
  const calls=[];
  const current=presenceClient(cmd=>calls.push(cmd),{uuid:()=>undefined})(visit);
  await current.ping();
  await current.leave();
  assert.deepEqual(calls,[{op:"ping",...visit},{op:"leave",...visit}]);
});
