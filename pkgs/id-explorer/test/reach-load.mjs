// Usage: node test/reach-load.mjs [--players N] [--watchers | --shared | --sprint | --patch] (default 4096).
// Default 64..8192. With three extra sockets or one shared view, use a multiple of
// 128 up to 4096 to fill adjacent 2x2 blocks with 32 active boats per sector.
// --sprint adds 30 seconds of 240 Hz local pilot simulation and replay to shared views.
// --patch runs the same sprint requesting differential vistas, including initial full views.
// Run from pkgs/id-explorer on a Fleet Linux runner with the Worker dependencies.
// Real loopback WebSocket upgrades to a disposable workerd + SQLite deployment.
// No production endpoint. Numbers include the Node driver on the same machine.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { setTimeout as delay } from "node:timers/promises";
import { build } from "esbuild";

const args = process.argv.slice(2);
const watching = args.at(-1) === "--watchers";
const patch = args.at(-1) === "--patch";
const sprint = patch || args.at(-1) === "--sprint";
const shared = sprint || args.at(-1) === "--shared";
const adjacent = watching || shared;
if (adjacent) args.pop();
const count = args.length ? Number(args[1]) : 4096;
if ((adjacent && (count%128 !== 0 || count>4096)) || (args.length && (args.length !== 2 || args[0] !== "--players" ||
    !/^[1-9]\d{1,3}$/.test(args[1]) || count < 64 || count > 8192))) {
  throw new Error("Usage: node test/reach-load.mjs [--players N] [--watchers | --shared | --sprint | --patch] (64..8192, or multiples of 128 through 4096 for adjacent views)");
}

const {expandVista} = patch ? await import("../reach/protocol.mjs") : {};
const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const { outputFiles } = await build({
  entryPoints: ["src/public.ts"], format: "esm", bundle: true, write: false,
  external: ["cloudflare:*", "node:*"],
});
const options = {
  host: "127.0.0.1", port: 0, cf: {},
  workers: [{
    name: "reach",
    modules: [{ type: "ESModule", path: "reach-worker.mjs", contents: outputFiles[0].text }],
    compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
  }],
};
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
const origin = "https://id.test";
const url = z => origin + "/try/reach/ws?z=" + z;
const upgrade = (z, from = origin) => mf.dispatchFetch(url(z), {
  headers: { Origin: from, Upgrade: "websocket" },
});

const live = new Set();
let failure, sectorFrames = 0, vistas = 0, frames = 0, bytes = 0, maxFrame = 0, maxRoster = 0;
// Exact payload totals exclude heartbeat replies. To avoid timing JSON
// encoding on every client, compare one packet in 127 against the legacy
// serialization of its own reconstructed view, including full refreshes.
const traffic = () => ({full:0,patches:0,samples:0,sampleWireBytes:0,sampleFullBytes:0});
let wire = traffic();
const now = () => performance.now();
function percentile(samples) {
  const data = samples.slice().sort((a,b) => a-b);
  const at = p => Math.ceil(data[Math.ceil(p*data.length)-1]);
  return {p50:at(.50), p95:at(.95), p99:at(.99), max:at(1)};
}
function fail(error) {
  failure ??= error;
}
async function until(test, label) {
  const deadline = now()+30000;
  while (!test()) {
    if (failure) throw failure;
    if (now() > deadline) {
      const stalled = Array.from(live).filter(c=>c.zones && !c.synced);
      if (stalled.length) console.error("Waiting on shared views",stalled.length,"first sector",stalled[0].z,
        "missing or stale",stalled[0].missing);
      throw new Error("Timed out: "+label+"; live="+live.size+"; frames="+frames);
    }
    await delay(10);
  }
  if (failure) throw failure;
}
function close(c) {
  if (!live.delete(c)) return;
  c.ws.close(1000,"done");
}
function receive(c, data) {
  assert.equal(typeof data,"string");
  const size = Buffer.byteLength(data);
  assert.ok(size <= (c.zones ? 16384 : 8192), "oversized frame: "+size);
  let packet = JSON.parse(data);
  if (packet.t === "pong") return;
  if (patch && (packet.t==="vista" || packet.t==="patch")) {
    if (packet.t==="patch") {
      assert.ok(c.previous,"patch before initial full view");
      wire.patches++;
    } else wire.full++;
    packet=expandVista(packet,c.previous ?? null);
    c.previous=packet;
    if ((wire.full+wire.patches)%127===1) {
      wire.samples++;
      wire.sampleWireBytes+=size;
      wire.sampleFullBytes+=Buffer.byteLength(JSON.stringify({t:"vista",frames:packet.frames}));
    }
  }
  if (packet.t === "vista") {
    assert.ok(c.zones,"unexpected shared view");
    const views = packet.frames;
    assert.ok(Array.isArray(views) && views.length>0 && views.length<=4);
    assert.equal(new Set(views.map(f=>f.z)).size,views.length,"duplicate sector");
    for (const view of views) {
      assert.ok(c.zones.has(view.z),"unsubscribed sector "+view.z);
      validate(c,view);
    }
    // Require all four exact snapshots in one packet. A partial packet
    // must never pass because a previous packet supplied its missing data.
    c.missing = [...c.zones].filter(z=>!views.some(view=>view.z===z && caughtUp(view,c.expected)));
    if (sprint) c.views = views;
    c.synced = c.missing.length===0;
    if (c.synced) c.vistaMs ??= now()-c.sent;
    vistas++;
  } else {
    assert.equal(packet.z,c.z,"a sector sent a neighbor's frame");
    validate(c,packet);
    if (sprint) c.views = null;
    c.synced = false;
  }
  frames++;
  bytes += size;
  maxFrame = Math.max(maxFrame,size);
}
function validate(c,frame) {
  assert.equal(frame.t,"frame");
  assert.ok(Number.isInteger(frame.mask) && frame.mask >= 0 && frame.mask <= 65535);
  const previous = c.masks ? c.masks.get(frame.z) ?? 0 : c.last?.mask ?? 0;
  assert.equal(frame.mask & previous,previous,"beacon regression");
  c.masks?.set(frame.z,frame.mask);
  assert.ok(Number.isInteger(frame.n) && frame.n >= 0 && frame.n <= 128);
  assert.ok(Array.isArray(frame.players) && frame.players.length <= Math.min(frame.n,64));
  const ids = new Set();
  for (const row of frame.players) {
    const [id,x,y] = row;
    assert.ok(!ids.has(id),"duplicate player");
    ids.add(id);
    assert.equal(Math.floor(y/64)*64+Math.floor(x/64), frame.z,"out-of-sector position");
    if (c.pending && id === c.id && x === c.pending.x && y === c.pending.y && (!sprint || row[3]===c.pending.h)) {
      c.elapsed = now()-c.sent;
      c.ack?.push(c.elapsed);
      c.pending = null;
    }
  }
  if (frame.z===c.z) c.last = frame;
  sectorFrames++;
  maxRoster = Math.max(maxRoster, frame.players.length);
}

async function connect(i,z) {
  const start = now();
  const reply = await upgrade(z);
  if (reply.status !== 101) throw new Error("upgrade "+z+" HTTP "+reply.status+" "+(await reply.text()).slice(0,150));
  const ws = reply.webSocket;
  const c = {ws,z,id:(i+1).toString(16).padStart(16,"0"),slot:i%32,openMs:now()-start};
  live.add(c);
  ws.addEventListener("message", e => {
    if (!live.has(c)) return;
    try { receive(c,e.data); } catch (error) { fail(error); }
  });
  ws.addEventListener("error", () => { if (live.has(c)) fail(new Error("socket error "+c.id)); });
  ws.addEventListener("close", e => {
    c.closed = e.code;
    if (live.delete(c) && c.expectedClose !== e.code) {
      fail(new Error("unexpected close "+c.id+" code="+e.code+" reason="+e.reason));
    }
  });
  ws.accept();
  return c;
}

async function provision(n, sector) {
  const clients = [];
  for (let i=0; i<n; i+=64) {
    if (failure) throw failure;
    clients.push(...await Promise.all(Array.from({length:Math.min(64,n-i)}, (_,j)=>connect(i+j,sector(i+j)))));
    if (clients.length % 1024 === 0) console.log("Reach sockets accepted",clients.length);
  }
  await until(()=>clients.every(c=>c.last), "initial snapshots");
  return clients;
}

function pose(c, seq, onBeacon=false) {
  // In a crowded view, keep each active boat near its block's central
  // intersection, so radius 30 always spans its three extra subscriptions.
  const col = c.z%64, row = Math.floor(c.z/64);
  const dx = adjacent ? (col%2 ? 43 : 12)+3*Math.floor(c.slot/16) : 26;
  const dy = adjacent ? (row%2 ? 39 : 5)+c.slot%16 : 16+c.slot;
  const x = col*64 + (onBeacon ? 7 : dx) + (seq-1)%6 + 1;
  const y = row*64 + (onBeacon ? 8 : dy);
  return sendPose(c,seq,x,y,1);
}
function sendPose(c,seq,x,y,h) {
  const value = {t:"pose",id:c.id,x,y,h,c:c.slot%6,seq};
  if (c.zones) value.watch = true;
  if (patch && c.zones) value.patch = true;
  c.pending = value;
  c.sent = now();
  c.ws.send(JSON.stringify(value));
  return [c.id,x,y,value.h,value.c];
}

// Oracle: a frame must contain every boat and its exact pose for that
// sector, even on receivers which did not cause the last update.
function caughtUp({z,n,players,mask}, expected) {
  const group = expected.get(z);
  return n === group.size && players.length === n && mask === (z===0 ? 1 : 0) &&
    players.every(row => {
      const want = group.get(row[0]);
      return want && row.length===want.length && want.every((v,i)=>row[i]===v);
    });
}

// Each group of 128 occupies the four corners around one intersection.
// The first group straddles both seams. At 4096 players this forms a
// contiguous 16 by 8 grid with 128 simultaneous subscribers per sector.
function block(i,offset=0) {
  const group=Math.floor(i/128);
  const corner=(Math.floor(i/32)+offset)%4;
  const x=(64+group%8*2-corner%2)%64;
  const y=(64+Math.floor(group/8)*2-Math.floor(corner/2))%64;
  return y*64+x;
}

// Stagger 4,096 moving clients behind the same echo backpressure as
// ordinary sailing. Cap at four sends per second and allow one outstanding
// move. Once travel stops every view must agree on all four final sectors.
async function sustain(clients) {
  const start=now(), ack=[], initial=frames;
  for(const [i,c] of clients.entries()) {
    c.step=6;
    c.next=start+(i*137)%1000;
    c.ack=ack;
  }
  while (now()-start<30000) {
    if(failure) throw failure;
    const time=now();
    for(const c of clients) {
      if(c.pending || time<c.next) continue;
      c.next=time+250;
      c.synced=false;
      c.expected.get(c.z).set(c.id,pose(c,++c.step,c.z===0 && c.slot===0));
    }
    await delay(20);
  }
  const stopped=now();
  await until(()=>clients.every(c=>!c.pending && c.synced),"sustained final views");
  const elapsed=now()-start;
  assert.equal(live.size,clients.length);
  assert.ok(clients.every(c=>c.step>6),"every player must advance");
  assert.equal(ack.length,clients.reduce((total,c)=>total+c.step-6,0));
  console.log("Reach sustained",JSON.stringify({
    players:clients.length,elapsedMs:Math.round(elapsed),poses:ack.length,
    posesPerSecond:Math.floor(1000*ack.length/elapsed),echoMs:percentile(ack),
    moves:percentile(clients.map(c=>c.step-6)),frames:frames-initial,
    finalCatchUpMs:Math.ceil(now()-stopped),disconnected:clients.length-live.size,
  }));
}

// Keep all pilots in the same four-sector view, on rows without lamps.
// Movement runs independently of socket acknowledgements. Only the latest
// pose crosses the network, at most four times a second per participant.
async function sprintFleet(clients) {
  const {pilot, advancePilot} = await import("../reach/sprint.mjs");
  const {Stepper} = await import("../live/session.mjs");
  const clock = new Stepper(240,100), leg = 360, ack = [];
  for (const c of clients) {
    const row = 5 + c.slot%14;
    const y = (c.z>>6)*64 + (c.z&64 ? 32 : 0) + row + Number(row>=8);
    const left = c.z%2 ? 37 : 4;
    c.origin = [(c.z%64)*64+left+11,y];
    c.boat = pilot(...c.origin);
    c.turn = (c.slot*47)%(2*leg);
    c.commands = [left+22,left].map(x=>5+x+64*(y%64));
    c.trail = [];
    c.ack = ack;
    c.step = 6;
  }
  const initial = frames, initialBytes=bytes, start = now();
  wire=traffic();
  clock.reset(start);
  for (const [i,c] of clients.entries()) c.next=start+(i*137)%1000;

  function publish(c,time,tick) {
    if (c.pending || time<c.next) return;
    const {x,y,h} = c.boat;
    const group = c.expected.get(c.z), prior = group.get(c.id);
    if (prior[1]===x && prior[2]===y && prior[3]===h) return;
    c.trail.push([tick,x,y,h]);
    c.next=time+250;
    c.synced=false;
    group.set(c.id,sendPose(c,++c.step,x,y,h));
  }

  let tick=0;
  while (tick+clock.dropped<7200) {
    if (failure) throw failure;
    const time = now(), due = clock.advance(Math.min(time,start+30000));
    for (const c of clients) {
      let offset=tick;
      while (offset<tick+due) {
        const phase = (offset+c.turn)%(2*leg);
        const n = Math.min(tick+due-offset,leg-phase%leg);
        advancePilot(c.boat,c.commands[Number(phase>=leg)],n);
        offset+=n;
      }
      publish(c,time,tick+due);
    }
    tick+=due;
    if (tick+clock.dropped<7200) await delay(16);
  }
  const stopped=now(), stoppedBytes=bytes, stoppedFrames=frames, measured=wire;
  wire=traffic();
  if (patch) assert.ok(measured.patches>0,"sprint must exercise differential delivery");
  assert.equal(tick+clock.dropped,7200);
  // Flush any coalesced final move. Recompute agreement from each last
  // received packet, since another pilot can invalidate an earlier match.
  await until(()=>{
    const time=now();
    for (const c of clients) publish(c,time,tick);
    return clients.every(c=>{
      const {x,y,h}=c.boat, row=c.expected.get(c.z).get(c.id);
      return !c.pending && row[1]===x && row[2]===y && row[3]===h &&
        c.views?.length===4 && c.views.every(f=>caughtUp(f,c.expected));
    });
  },"all sprint pilots and four-sector views");
  const done=now();
  assert.equal(live.size,clients.length);
  assert.equal(ack.length,clients.reduce((n,c)=>n+c.trail.length,0));

  // Oracle: replay the same commands one tick at a time without the
  // driver's clock, transport, batching, or frame scheduling.
  for (const c of clients) {
    assert.ok(c.trail.some(([,x])=>x!==c.origin[0]),"every pilot must move");
    const replay=pilot(...c.origin);
    let t=0;
    for (const [at,x,y,h] of c.trail) {
      for (;t<at;t++) advancePilot(replay,c.commands[Math.floor((t+c.turn)/leg)%2],1);
      assert.ok(replay.x===x && replay.y===y && replay.h===h,"published sprint pose must replay");
    }
    for (;t<tick;t++) advancePilot(replay,c.commands[Math.floor((t+c.turn)/leg)%2],1);
    assert.deepEqual(replay,c.boat,"full sprint state must replay");
  }
  const duration=stopped-start;
  console.log("Reach sprint",JSON.stringify({
    players:clients.length, sectors:new Set(clients.map(c=>c.z)).size,
    simulationMs:Math.round(duration), targetHz:240, ticksPerPilot:tick,
    droppedPerPilot:clock.dropped, achievedHz:Math.round(tick*100000/duration)/100,
    pilotTicks:tick*clients.length, poses:ack.length, frames:frames-initial,
    simulationFrames:stoppedFrames-initial, frameBytes:stoppedBytes-initialBytes,
    finalCatchUpFrames:frames-stoppedFrames, finalCatchUpBytes:bytes-stoppedBytes,
    ...(patch ? {delivery:measured} : {}),
    posesPerSecond:Math.floor(1000*ack.length/(done-start)), echoMs:percentile(ack),
    finalCatchUpMs:Math.ceil(done-stopped), disconnected:clients.length-live.size,
    replayed:clients.length, finalViews:clients.length*4,
  }));
}

async function spread() {
  // Multiplication by an odd number permutes a power-of-two grid. This
  // populates different rows/columns of the same torus in groups of 32.
  const start = now();
  const clients = await provision(count, adjacent ? i=>block(i) : i=>Math.floor(i/32)*137 % 4096);
  const observers = watching ? await provision(count*3,i=>block(Math.floor(i/3),i%3+1)) : [];
  if (shared) for (const [i,c] of clients.entries()) {
    c.zones = new Set([0,1,2,3].map(offset=>block(i,offset)));
    c.masks = new Map([[c.z,c.last.mask]]);
  }
  const sockets = clients.concat(observers);
  const ready = now();
  assert.equal(live.size,sockets.length);
  assert.ok(sockets.every(c=>c.last.mask===0 && c.last.n===0));
  const echo = [], barriers = [], vistaMs = [];
  const rounds = 6;
  const initialBytes=bytes, initialFrames=frames, initialSectors=sectorFrames;
  for(let round=1;round<=rounds;round++) {
    const launched = now(), expected = new Map();
    for(const c of clients) {
      if (shared) {
        c.expected = expected;
        c.synced = false;
        c.vistaMs = undefined;
      }
      if (!expected.has(c.z)) expected.set(c.z,new Map());
      expected.get(c.z).set(c.id,pose(c,round,c.z===0 && c.slot===0));
    }
    await until(()=>sockets.every(c=>!c.pending && (shared ? c.synced : caughtUp(c.last,expected))), "all peers at pose "+round);
    assert.equal(live.size,sockets.length);
    for(const c of clients) {
      echo.push(c.elapsed);
      if (shared) vistaMs.push(c.vistaMs);
    }
    barriers.push(Math.ceil(now()-launched));
  }
  if (patch) assert.ok(clients.every(c=>c.previous),"every connection must start with a full view");
  const seconds = (now()-ready)/1000;
  assert.equal(echo.length,count*rounds);
  console.log("Reach spread",JSON.stringify({
    players:count, sockets:sockets.length, adjacentWatchers:observers.length,
    ...(patch ? {delivery:wire} : {}),
    mode:patch ? "patch" : sprint ? "sprint" : shared ? "shared" : watching ? "watchers" : "home", sectorFrames:sectorFrames-initialSectors,
    ...(shared ? {vistas, completeVistas:vistaMs.length, vistaMs:percentile(vistaMs)} : {}),
    sectors:new Set(clients.map(c=>c.z)).size, rounds,
    rampMs:Math.ceil(ready-start), upgradeMs:percentile(sockets.map(c=>c.openMs)),
    poses:echo.length, posesPerSecond:Math.floor(echo.length/seconds), echoMs:percentile(echo),
    completeWaveMs:barriers, frames:frames-initialFrames, frameBytes:bytes-initialBytes,
    maxFrameBytes:maxFrame, disconnected:sockets.length-live.size,
  }));
  if(sprint) await sprintFleet(clients);
  else if(shared) await sustain(clients);
  for (const c of sockets) close(c);

  // A new connection sees only durable lighthouse changes. Move the same
  // skipper across the seam and check the new sector lights independently.
  const old = await connect(count,0);
  await until(()=>old.last?.n===0,"old positions retired");
  assert.equal(old.last.mask,1);
  const moved = await connect(0,1);
  await until(()=>moved.last?.n===0,"neighbor initial frame");
  assert.equal(moved.last.mask,0);
  pose(moved,1,true);
  await until(()=>moved.last.n===1 && moved.last.mask===1,"beacon in new sector");
  assert.equal(old.last.n,0);
  close(moved);
  close(old);
}

async function crowded() {
  const z = adjacent ? 2080 : 300*137 % 4096;
  const clients = await provision(256,()=>z);
  // Oracle: 128 participants, 128 listeners, one bounded sample. Excess
  // upgrades and seats fail, then a listener can fill a vacated seat.
  const full = await upgrade(z);
  assert.equal(full.status,503);
  await full.text();
  for(const c of clients.slice(0,128)) pose(c,1);
  await until(()=>clients.every(c=>c.last.n===128 && c.last.players.length===64),"crowd sample");
  const extra=clients[128];
  extra.expectedClose=4008;
  pose(extra,1);
  await until(()=>extra.closed===4008,"129th boat rejected");
  close(clients[0]);
  const watcher=clients.at(-1);
  await until(()=>watcher.last.n===127,"seat released");
  pose(clients[129],1,true);
  await until(()=>watcher.last.n===128 && watcher.last.mask===1,"vacant seat reused");
  assert.equal(watcher.last.players.length,64);
  console.log("Reach crowded sector",JSON.stringify({
    players:128, sockets:256, maxRoster, maxFrameBytes:maxFrame,
    fullStatus:full.status, excessPlayerClose:extra.closed, recovered:true,
  }));
  for(const c of clients) close(c);
}

const keepAlive=setInterval(()=>{
  for (const c of live) {
    try { c.ws.send('{"t":"ping"}'); } catch (error) { fail(error); }
  }
},15000);
try {
  await mf.ready;
  // Admission oracle: invalid requests cannot allocate client seats.
  for (const [resp,status] of [
    [await mf.dispatchFetch(url(0),{headers:{origin}}),426],
    [await upgrade(4096),400],
    [await upgrade(0,"https://other.test"),403],
  ]) {
    assert.equal(resp.status,status);
    await resp.text();
  }
  await spread();
  await crowded();
  if (failure) throw failure;
  assert.equal(live.size,0);
  console.log("Reach workerd WebSocket acceptance OK");
} finally {
  clearInterval(keepAlive);
  for(const c of live) close(c);
  await mf.dispose();
}
