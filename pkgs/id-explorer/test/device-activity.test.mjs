import {test} from "node:test";
import assert from "node:assert/strict";
import {deviceSlot,decodeActivity} from "../player/activity.mjs";

const meta={id:"timers",version:"2",permissions:["schedule.at"]};
const sample={format:"id.activity/v1",id:"timers",version:"2",state:"plain",player:2,seats:[1,2],alarms:[["tea",12345]]};
const decode=value=>decodeActivity(JSON.stringify({...sample,...value}),meta,4);
test("restore checks package identity, seat bounds and declared alarm capability",()=>{
  assert.deepEqual(decode({}),sample);
  assert.equal(decode({toolCommand:"cidr 192.0.2.129/26"}).toolCommand,"cidr 192.0.2.129/26");
  for (const invalid of [{id:"vault"},{version:1},{state:""},{state:"{}"},{seats:[1,1]},
    {player:9},{alarms:[["late",0]]},{seed:"0x40"},{alarms:Array(257).fill(["a",5])},
    {toolCommand:42},{toolCommand:"x".repeat(16385)}])
    assert.throws(()=>decode(invalid));
  assert.throws(()=>decodeActivity(JSON.stringify(sample),{...meta,permissions:[]},4));
});

function memory() {
  const values=new Map(), bodies=new Map();
  const local={setItem:(k,v)=>values.set(k,v),getItem:k=>values.get(k)??null,removeItem:k=>values.delete(k)};
  const body=async (k,v)=>v===undefined ? bodies.get(k) : v===null ? bodies.delete(k) : bodies.set(k,v);
  return {values,bodies,local,body,open:()=>deviceSlot("vault",()=>local,body)};
}
test("an old tab cannot overwrite or clear a newer save",async()=>{
  const {open}=memory(), a=open(), b=open();
  assert.equal(await a.read(),null);
  await a.write("one");
  assert.equal(await b.read(),"one");
  await a.write("two");
  await assert.rejects(b.write("three"),/Another tab/);
  assert.throws(()=>b.remove(),/Another tab/);
  assert.equal(await open().read(),"two");
});
test("overflow and large sessions publish only committed bodies, prune replaced bodies",async()=>{
  const {open,bodies,local}=memory(), a=open();
  const set=local.setItem;
  local.setItem=(k,v)=>{
    if (v.length>256) throw new DOMException("full","QuotaExceededError");
    set(k,v);
  };
  await a.read();
  for (const n of [1000,500000]) {
    await a.write("v".repeat(n));
    assert.equal(bodies.size,1);
    assert.equal(await open().read(),"v".repeat(n));
  }
  a.remove();
  assert.equal(bodies.size,0);
  assert.equal(await open().read(),null);
});
test("a device draft cannot open or prune a signed-in profile's large recovery body",async()=>{
  const {open,local,body,bodies}=memory();
  const owner="u-"+"a".repeat(64);
  const saved=deviceSlot("vault/"+owner,()=>local,body);
  await saved.read();
  await saved.write("x".repeat(100000));
  const slot=open();
  local.setItem(slot.key,local.getItem(saved.key));
  await assert.rejects(slot.read(),/Cannot reopen/);
  slot.remove();
  assert.equal(bodies.size,1);
  assert.equal(await saved.read(),"x".repeat(100000));
});
test("a slow write cannot resurrect a reset or discard the most recent copy",async()=>{
  const {open,bodies}=memory(), a=open(), b=open();
  await a.read();
  await a.write("initial");
  await b.read();
  const slow=a.write("v".repeat(160000));
  await b.write("latest");
  await assert.rejects(slow,/Another tab/);
  assert.equal(await open().read(),"latest");
  assert.equal(bodies.size,0);
  const pending=b.write("v".repeat(160000));
  b.remove();
  await assert.rejects(pending);
  assert.equal(await open().read(),null);
  assert.equal(bodies.size,0);
});
test("missing body never becomes an empty editable save",async()=>{
  const {open,bodies}=memory(), a=open();
  await a.read();
  await a.write("v".repeat(160000));
  bodies.clear();
  const b=open();
  await assert.rejects(b.read());
  b.protect();
  await assert.rejects(b.write("replacement"),/recovery/);
});

test("clearing the first large save before it commits leaves no pointer or body",async()=>{
  const {open,bodies}=memory(), slot=open();
  await slot.read();
  const first=slot.write("x".repeat(160000));
  slot.remove();
  await assert.rejects(first,/Another tab/);
  assert.equal(await open().read(),null);
  assert.equal(bodies.size,0);
});
