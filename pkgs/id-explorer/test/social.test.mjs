import {test} from "node:test";
import assert from "node:assert/strict";
import {catalogDb} from "./catalog-db.mjs";
import {peopleResponse} from "../src/people.mjs";

const [a,b,c]=["a","b","c"].map(s=>"u-"+s.repeat(64));
const origin="https://id.test";
function session(t){
  const db=catalogDb();
  t.after(db.close);
  return async (viewer,subject,action,extras={},allow=true,site=origin)=>{
    const payload={op:"social",owner:viewer,action,subject,...extras};
    const body=JSON.stringify(payload);
    const res=await peopleResponse(new Request(origin+"/try/community/profiles",{
      method:"POST",body,headers:{origin:site,"content-type":"application/json","content-length":String(Buffer.byteLength(body))}
    }),db,{actor:async()=>viewer?{id:viewer}:{guest:true}},()=>allow);
    assert.equal(res.headers.get("cache-control"),"private, no-store");
    return {status:res.status,...await res.json()};
  };
}

test("oracle: session owns private follows and no subscription or friendship grants write access to another ID",async t=>{
  const call=session(t);
  assert.equal((await call(a,b,"follow")).following,true);
  assert.deepEqual((await call(b,undefined,"directory")).edges,[]);
  assert.deepEqual((await call(a,undefined,"directory")).edges,[{id:b,blocked:0}]);
  assert.equal((await call(a,b,"unfollow")).following,false);
  for(const viewer of [null,c,b])assert.equal((await call(viewer,undefined,"directory",{owner:a})).status,409);
  assert.equal((await call(a,b,"invite",{},false)).status,429);
  assert.equal((await call(a,b,"invite",{},true,"https://elsewhere.test")).status,403);
  for(const action of ["follow","invite","block","status"])assert.equal((await call(a,a,action)).status,400);
  assert.equal((await call(a,b,"invite",{sender:b})).status,400);
  assert.equal((await call(a,b,"__proto__")).status,400);
});

test("oracle: mutual acceptance, blocks, replacement requests and idempotent DM retries",async t=>{
  const call=session(t);
  const {ticket}=(await call(a,b,"invite")).pair;
  assert.equal((await call(b,a,"invite")).pair.accepted,0);
  assert.equal((await call(a,b,"accept",{ticket})).status,403);
  const message={ticket,nonce:crypto.randomUUID(),text:"private α"};
  assert.equal((await call(a,b,"send",message)).status,403);
  assert.equal((await call(b,a,"accept",{ticket})).pair.accepted,1);
  assert.equal((await call(c,b,"read",{ticket})).status,403);
  assert.equal((await call(c,b,"send",message)).status,403);
  for(const text of [" ","\0","a".repeat(1501)])assert.equal((await call(a,b,"send",{...message,text})).status,400);
  for(let n=0;n<3;n++)assert.equal((await call(a,b,"send",message)).messages.length,1);
  assert.equal((await call(a,b,"send",{...message,text:"changed"})).status,422);
  assert.equal((await call(b,a,"read",{ticket})).messages[0].text,message.text);
  assert.equal((await call(b,a,"block")).blocked,true);
  assert.equal((await call(a,b,"invite")).status,403);
  assert.equal((await call(a,b,"read",{ticket})).status,403);
  assert.equal((await call(b,a,"send",message)).status,403);
  assert.equal((await call(b,a,"unblock")).pair,null);
  const next=(await call(a,b,"invite")).pair.ticket;
  assert.notEqual(ticket,next);
  assert.equal((await call(b,a,"accept",{ticket})).status,403);
  assert.equal((await call(b,a,"accept",{ticket:next})).pair.accepted,1);
  assert.equal((await call(a,b,"send",message)).status,403);
  assert.equal((await call(a,b,"read",{ticket:next})).messages.length,1);
  assert.equal((await call(a,b,"disconnect",{ticket:next})).pair,null);
  assert.equal((await call(a,b,"read",{ticket:next})).status,403);
  const last=(await call(b,a,"invite")).pair.ticket;
  assert.equal((await call(a,b,"dismiss",{ticket:last})).pair,null);
  assert.equal((await call(a,b,"accept",{ticket:last})).status,403);
});

test("oracle: private history pagination preserves order, with no gaps or duplicates",async t=>{
  const call=session(t);
  const {ticket}=(await call(b,a,"invite")).pair;
  await call(a,b,"accept",{ticket});
  for(let i=0;i<83;i++){
    const [sender,peer]=i%2?[a,b]:[b,a];
    assert.equal((await call(sender,peer,"send",{ticket,text:String(i),nonce:crypto.randomUUID()})).status,200);
  }
  const all=[];
  let before;
  do{
    const page=await call(a,b,"read",{ticket,before});
    all.unshift(...page.messages.map(m=>m.text));
    before=page.before;
  }while(before);
  assert.deepEqual(all,Array.from({length:83},(_,i)=>String(i)));
});
