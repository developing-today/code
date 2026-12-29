import assert from "node:assert/strict";
import { test } from "node:test";
import { peerMode, peerLink } from "../player/club/peers.mjs";
import { relayHosts } from "../player/club/iroh-relays.mjs";
import { starterResponse } from "../src/starter.ts";

const game = "cairn";
const local = "l1.cairn."+"a".repeat(32);
const iroh = "i1.cairn."+"d".repeat(32)+"."+"f".repeat(64)+".2";
test("oracle: an invite has a fixed protocol, game, nonce, and optional known relay index", () => {
  assert.equal(peerMode(local),"local");
  assert.equal(peerMode(iroh),"iroh");
  for (const code of [null,{},1,[],local+".",iroh+"0",iroh+".",iroh.slice(0,-1)+"5",
    iroh.replace("cairn","/"),iroh.replace("ff","ZZ"),local.slice(0,-1),"x".repeat(500)]) {
    assert.equal(peerMode(code),null);
  }
});

test("oracle: links fail closed for other games or transports before a worker can start", async () => {
  for (const options of [{game:"go",invite:iroh},{game,invite:local,mode:"iroh"},{game,invite:iroh,mode:"local"}]) {
    const reason = await new Promise(resolve => peerLink({...options,onClose:resolve}));
    assert.match(reason,/Invalid invite/);
  }
});

test("oracle: a worker awaiting its WASM receives one start only after listener registration", async t => {
  const descriptor = Object.getOwnPropertyDescriptor(globalThis,"Worker");
  let worker;
  const posts = [];
  globalThis.Worker = class {
    constructor(url,options) {
      assert.equal(url.href,new URL("../player/club/iroh-worker.mjs?v=public1",import.meta.url).href,
        "Worker URL must be relative to the transport, even when the caller is under /try/realms/");
      assert.equal(options.type,"module");
      worker=this;
    }
    postMessage(message) { posts.push(message.type); }
    terminate() {}
  };
  t.after(()=>{
    if (descriptor) Object.defineProperty(globalThis,"Worker",descriptor);
    else delete globalThis.Worker;
  });
  const link = peerLink({game,mode:"iroh"});
  t.after(()=>link.close());
  await Promise.resolve();
  assert.deepEqual(posts,[]);
  worker.onmessage({data:{type:"ready"}});
  worker.onmessage({data:{type:"ready"}});
  assert.deepEqual(posts,["start"]);
  link.close();
  worker.onmessage({data:{type:"ready"}});
  assert.deepEqual(posts,["start","close"]);
});

function localSeat(t,invite) {
  const offered = Promise.withResolvers(), opened = Promise.withResolvers(), closed = Promise.withResolvers();
  const messages = [];
  const link = peerLink({
    game,mode:"local",invite,
    onInvite:offered.resolve,onOpen:opened.resolve,onClose:closed.resolve,
    onMessage:msg => messages.push(msg),
  });
  t.after(()=>link.close());
  return {link,messages,code:offered.promise,open:opened.promise,close:closed.promise};
}

test("oracle: two tabs preserve bounded ordered frames, reject a third, and both disconnect",
  {timeout:5000}, async t => {
    const host = localSeat(t);
    assert.equal(host.link.send({start:1}),false);
    const code = await host.code;
    assert.equal(peerMode(code),"local");
    const guest = localSeat(t,code);
    await Promise.all([host.open,guest.open]);
    const third = localSeat(t,code);
    assert.match(await third.close,/two players/);
    assert.equal(third.link.send({start:1}),false);
    for (const bad of [false,1,[],null,{v:"🚣".repeat(4100)},{v:BigInt(1)}]) {
      assert.equal(host.link.send(bad),false);
    }
    const snapshots = Array.from({length:32},(_,i) => ({i,snapshot:"✦".repeat(i)}));
    for (const state of snapshots) assert.equal(host.link.send(state),true);
    assert.equal(guest.link.send({move:"x"}),true);
    guest.link.close();
    assert.match(await host.close,/left/);
    assert.deepEqual(host.messages,[{move:"x"}]);
    assert.deepEqual(third.messages,[]);
    assert.equal(host.link.send({start:2}),false);
    // Repeat in the other direction, leaving the reader open until all buffered
    // messages preceding the sender's final bye have arrived.
    const table = localSeat(t);
    const visitor = localSeat(t,await table.code);
    await Promise.all([table.open,visitor.open]);
    for (const state of snapshots) assert.equal(table.link.send(state),true);
    table.link.close();
    await visitor.close;
    assert.deepEqual(visitor.messages,snapshots);
  });

test("oracle: only the opt-in worker may open relay WebSockets", async () => {
  const headers = async path => {
    const response = await starterResponse(new Request("https://id.test"+path),{
      fetch:async () => new Response(""),
    });
    return response.headers.get("Content-Security-Policy").split("; ");
  };
  const rules = await headers("/try/player/club/iroh-worker.mjs");
  assert.ok(rules.includes("connect-src 'self' "+relayHosts.map(host=>"https://"+host+"/ping wss://"+host+"/relay").join(" ")));
  for (const path of ["/try/","/try/store/","/try/player/","/try/player/?app=cairn","/try/player/club/peers.mjs"]) {
    const directives = await headers(path);
    assert.ok(directives.includes("connect-src 'self'"));
    assert.equal(directives.some(d => d.includes("wss:")),false);
    assert.equal(directives.includes("worker-src 'self'"),path.split("?")[0]==="/try/player/");
  }
});
