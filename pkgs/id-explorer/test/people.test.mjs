import test from "node:test";
import assert from "node:assert/strict";
import { peopleResponse } from "../src/people.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { trueColor, pickedColor, defaultAlias, displayName, shortID, validName } from "../player/club/identity.mjs";
const a="u-"+"f".repeat(64),b="u-"+"a".repeat(64),c="u-"+"1".repeat(64);
const base="https://id.test";

test("oracle: identity, generated game names and color numbers are independent of aliases and palettes",()=>{
  for(let i=1;i<16384;i++){
    const value=(i*76543)%0x1000000;
    const id="u-"+value.toString(16).padStart(64,"0");
    assert.equal(trueColor(id),value);
    assert.equal(pickedColor(id,100,true),value%360);
    assert.equal(pickedColor(id,100,false),100);
    assert.equal(pickedColor(id,null,false),value%360);
    assert.ok(validName(displayName(id,"","")));
    assert.equal(displayName(id,"Finch 2","Pip"),"Pip");
    assert.equal(displayName(id,"Finch 2",""),"Finch 2");
    assert.ok(shortID(id).endsWith(id.slice(-8)));
  }
  assert.equal(defaultAlias(82),"Otter 82");
});

test("oracle: public name follows the ID, only its viewer can read or change a pet name",async t=>{
  const db=catalogDb();
  t.after(db.close);
  const call=(actor,data,origin=base,admit=()=>true)=>{
    const body=JSON.stringify(data);
    return peopleResponse(new Request(base+"/try/community/profiles",{method:"POST",body,
      headers:{origin,"content-type":"application/json","content-length":String(Buffer.byteLength(body))}}),
      db,{actor:async()=>actor?{id:actor}:{guest:true}},admit);
  };
  const set=(alias,hue)=>({op:"profile",owner:a,alias,hue});
  const pet=(str,owner=b)=>({op:"pet",owner,subject:a,pet:str});
  const read=async viewer=>{
    const response=await call(viewer,{op:"lookup",ids:[a,a]});
    assert.equal(response.headers.get("cache-control"),"private, no-store");
    const result=await response.json();
    assert.equal(result.viewer,viewer);
    assert.equal(result.people.length,1);
    return result.people[0];
  };
  assert.equal((await call(a,set("Moss",12))).status,200);
  assert.equal((await call(b,pet("Pine"))).status,200);
  for(const user of [null,b,c])assert.equal((await call(user,set("Other",77))).status,409);
  assert.equal((await call(c,pet("stolen"))).status,409);
  assert.equal((await call(b,pet("bad"),"https://other.test")).status,403);
  assert.equal((await call(b,pet("fast"),base,()=>false)).status,429);
  for(const command of [set("<script>",1),set("a".repeat(21),2),set("name",-2),set("name","red"),set("a",360),
      set("a",4.2),set("a\\u202eb",23),pet("me",a),{op:"lookup",ids:[a,"bad"]},{op:"lookup",ids:Array(49).fill(a)}])
    assert.equal((await call(a,command)).status,400);
  await call(a,set("Renamed",309));
  for(const user of [a,c,null])assert.deepEqual(await read(user),{id:a,alias:"Renamed",hue:309});
  assert.deepEqual(await read(b),{id:a,alias:"Renamed",hue:309,pet:"Pine"});
  const contacts={op:"contacts",owner:b};
  for(const viewer of [a,c,null])assert.equal((await call(viewer,contacts)).status,409);
  assert.equal((await call(b,{...contacts,subject:a})).status,400);
  const response=await call(b,contacts);
  assert.equal(response.headers.get("cache-control"),"private, no-store");
  assert.deepEqual(await response.json(),{viewer:b,contacts:[{id:a,pet:"Pine"}],more:false});
  await call(b,pet(""));
  assert.deepEqual((await (await call(b,contacts)).json()).contacts,[]);
  assert.deepEqual(await read(b),await read(null));
  await call(a,set("",null));
  assert.deepEqual(await read(b),{id:a,alias:"",hue:null});
});
