import assert from "node:assert/strict";
import {test} from "node:test";
import {gossip, frames, validTicket, mesh, maxNeighbors} from "../reach/mesh.mjs";

const lights=(z,mask)=>({t:"lights",z,mask});
const ask=z=>({t:"ask",z});
const pose=(i,seq)=>({t:"pose",id:i.toString(16).padStart(16,"0"),x:i%4096,y:5,h:3,c:4,seq});
const link=(a,b)=>({a,b,ab:a.join(),ba:b.join()});
function round(edges) {
  // Deliver a synchronized round of worker batches over simulated links.
  const pending=[];
  for (const {a,b,ab,ba} of edges) {
    const left=ab.drain(), right=ba.drain();
    if (left.length) pending.push([b,ba,left]);
    if (right.length) pending.push([a,ab,right]);
  }
  for (const [dst,port,batch] of pending) {
    if (batch.length>32 || !dst.receive(port,batch)) throw new Error("Invalid batch");
  }
  return pending.length;
}

test("oracle: only fixed relay indexes, exact endpoint IDs and nonces are tickets",()=>{
  const code="ar1."+"a".repeat(32)+"."+"1".repeat(64)+".";
  for (let i=0;i<12;i++) assert.equal(validTicket(code+i),i<5);
  for (const bad of [null,undefined,1,{},[code+"0"],"ar1.",code+"-1",code+"0.",code+"0\n",
    code+"wss://invalid",code.replace("ar1","ar2")+"0",code.replace("a.","G.")+"1"]) {
    assert.equal(validTicket(bad),false);
  }
});

test("oracle: only game fields in range pass through either boundary",()=>{
  const events=[], node=gossip(data=>events.push(data));
  const port=node.join();
  for (const bad of [null,{},false,"bad",ask(4096),ask(-1),ask("0"),lights(0,-1),
    lights(2,65536),lights(1,1.5),{...pose(1,1),x:4096},{...pose(1,1),h:4},
    {...pose(1,1),c:6},{...pose(1,1),id:"123"},pose(1,-1),pose(1,2**53)]) {
    assert.equal(node.send(bad),false);
    assert.equal(node.receive(port,[[0,bad]]),false);
  }
  for (const bad of [0,{},[],Array(33).fill([0,ask(0)]),[[2,ask(0)]],[[0]],[[0,ask(0),null]]]) {
    assert.equal(node.receive(port,bad),false);
  }
  assert.deepEqual(events,[]);
  assert.equal(node.receive(port,[[1,{...pose(2,1),unrelated:"not sent"}]]),true);
  assert.deepEqual(events,[pose(2,1)]);
  node.leave(port);
  assert.equal(node.receive(port,[[1,ask(1)]]),false);
  for (let i=0;i<maxNeighbors;i++) assert.ok(node.join());
  assert.equal(node.join(),null);
});

test("oracle: all 4096 sailors see exactly their two-hop neighborhoods, chart changes cross the world",()=>{
  const size=4096, seen=new Uint32Array(size), chart=new Uint16Array(size);
  const nodes=Array.from({length:size},(_,i)=>gossip(data=>{
    if (data.t==="pose") seen[i]++;
    if (data.t==="lights") chart[i]=data.mask;
  }));
  const edges=[],adjacent=nodes.map(()=>[]);
  for (let i=1;i<size;i++) {
    const parent=Math.floor((i-1)/4);
    edges.push(link(nodes[parent],nodes[i]));
    adjacent[i].push(parent);
    adjacent[parent].push(i);
  }
  for (const [i,node] of nodes.entries()) node.send(pose(i,1));
  assert.ok(round(edges)>0);
  assert.ok(round(edges)>0);
  assert.equal(round(edges),0);
  let deliveries=0;
  for (let i=0;i<size;i++) {
    const expected=new Set(adjacent[i]);
    for (const other of adjacent[i]) for (const next of adjacent[other]) expected.add(next);
    expected.delete(i);
    assert.equal(seen[i],expected.size);
    assert.ok(seen[i]<=25);
    deliveries+=seen[i];
  }
  // Two distant crews each light one beacon, simultaneously.
  chart[0]=1;
  chart[size-1]=2;
  nodes[0].send(lights(99,1));
  nodes[size-1].send(lights(99,2));
  for (let i=0;i<16;i++) if (!round(edges)) break;
  assert.equal(round(edges),0);
  assert.ok(chart.every(mask=>mask===3));
  console.log("Simulated Iroh routes",size,"sailors,",deliveries,"local position deliveries, all charts converged");
});

test("oracle: cycles settle, duplicates and stale motion cannot loop, new links repair missed changes",()=>{
  const heard=[[],[],[],[]];
  const [a,b,c,d]=heard.map(list=>gossip(data=>list.push(data)));
  const ab=link(a,b),bc=link(b,c),ca=link(c,a),triangle=[ab,bc,ca];
  a.send(lights(0,1));
  b.send(lights(0,2));
  c.send(lights(0,4));
  c.send(ask(19));
  a.send(pose(7,10));
  for (let i=0;i<4;i++) round(triangle);
  assert.equal(round(triangle),0);
  a.send(pose(7,8));
  assert.equal(round(triangle),0);
  for (let i=0;i<3;i++) assert.equal(heard[i].filter(x=>x.t==="lights").at(-1).mask,7);
  assert.equal(heard[0].filter(x=>x.t==="ask").length,1);
  assert.equal(heard[2].filter(x=>x.t==="pose").length,1);
  a.leave(ab.ab); b.leave(ab.ba);
  a.leave(ca.ba); c.leave(ca.ab);
  const cd=link(c,d);
  d.send(lights(0,8));
  for (let i=0;i<4;i++) round([bc,cd]);
  assert.equal(heard[1].at(-1).mask,15);
  assert.equal(heard[3].filter(x=>x.t==="lights").at(-1).mask,15);
  assert.equal(heard[0].filter(x=>x.t==="lights").at(-1).mask,7);
});

test("oracle: a stalled link stores one pose per boat and one mask per zone, full resync fits the frame limit",()=>{
  const node=gossip(()=>{}), port=node.join();
  for (let i=0;i<4096;i++) {
    node.send(lights(i,3));
    node.send(lights(i,65532));
    node.send(pose(1,i));
  }
  const chart=new Set(), positions=[];
  let batches=0;
  for (;;) {
    const batch=port.drain();
    if (!batch.length) break;
    assert.ok(++batches<=129);
    assert.ok(JSON.stringify(batch).length<4096);
    for (const [,data] of batch) {
      if (data.t==="pose") positions.push(data.seq);
      else {
        assert.equal(data.mask,65535);
        assert.ok(!chart.has(data.z));
        chart.add(data.z);
      }
    }
  }
  assert.deepEqual(positions,[4095]);
  assert.equal(chart.size,4096);
});

test("oracle: every QUIC chunk split recovers the original UTF-8 lines or rejects an invalid frame",async()=>{
  const bytes=new TextEncoder().encode("hello\n⛵\n\nend\n");
  async function collect(parts) {
    const stream=new ReadableStream({start(c){for(const part of parts)c.enqueue(part); c.close();}});
    const result=[];
    for await (const frame of frames(stream)) result.push(frame);
    return result;
  }
  for (let i=0;i<=bytes.length;i++) {
    assert.deepEqual(await collect([bytes.slice(0,i),bytes.slice(i)]),["hello","⛵","","end"]);
  }
  await assert.rejects(collect([new Uint8Array(4097)]),/Oversized/);
  await assert.rejects(collect([Uint8Array.of(255,10)]),TypeError);
  await assert.rejects(collect([Uint8Array.of(65)]),/Incomplete/);
});

test("oracle: a malformed invitation never creates a worker or falls back to a new world",async()=>{
  const reports=[];
  const client=mesh({invite:"bad",onStatus:s=>reports.push(s)});
  await Promise.resolve();
  assert.deepEqual(reports,["Invalid Aurora Reach invite."]);
  assert.equal(client.send(lights(1,2)),false);
  client.close();
});
