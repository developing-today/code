// Usage after staging: node test/party-engine.mjs
// Oracle: independent instances of the real Roc guest converge byte for
// byte after every accepted command. Replays and stale orders cannot mutate it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { populate, restore, hostWorld, joinWorld } from "../realms/party-engine.mjs";

if (process.argv.length !== 2) throw new Error("Usage: node test/party-engine.mjs");
const bytes = readFileSync("built/try/realms/realm.wasm");
const world = 64;
const create = () => WebWasmApp.instantiate(bytes, world);
const game = await create();
for (const size of [4,16,64,256]) {
  const sample = await create();
  populate(sample, size);
  restore(sample, world, sample.snapshot());
  assert.equal(sample.records().sites.length, size);
  if (size === 16) {
    const clock = hostWorld(sample, () => {});
    clock.next(1);
    assert.equal(sample.records().sites[4].signal, 1);
    clock.next(1);
    assert.equal(sample.records().sites[4].signal, 2, "wrapped convoy must start its next leg");
  }
}
assert.throws(() => populate(game, 513));
const start = performance.now();
populate(game, 512);
const ready = performance.now();
const initial = game.snapshot();
for (const {id, link} of game.records().sites.slice(4))
  assert.equal(link, id % 2 ? id + 1 : id - 1, "starting link for hall " + id);
let current = 0, largest = 0;
const host = hostWorld(game, (text, seq) => {
  assert.equal(seq, ++current);
  assert.equal(text, game.snapshot());
});
async function invite(seat) {
  const copy = await create(), fromHost = [], toHost = [], refused = [];
  let closed = 0, seen, online;
  const session = host.attach(seat, {
    send(message) {
      assert.ok(JSON.stringify(message).length <= 16384);
      if (message.kind === "event") largest = Math.max(largest, JSON.stringify(message).length);
      fromHost.push(message);
      return true;
    },
    close() { closed++; },
  });
  const peer = joinWorld(copy, world, {
    send(message) { toHost.push(message); return true; }, close() { closed++; },
  }, (me, seq) => { assert.equal(me, seat); seen = seq; }, reason => refused.push(reason), ids => { online = ids; });
  function sync() {
    fromHost.splice(0).forEach(peer.receive);
    assert.equal(closed, 0);
    assert.equal(seen, current);
    assert.ok(copy.snapshot() === game.snapshot(), "divergence at " + current);
  }
  return {peer, session, fromHost, toHost, refused, sync, closed:() => closed, online:() => online};
}
const peers = await Promise.all([2,3,4].map(invite));
const [a,b,c] = peers;
const sync = () => peers.forEach(p => p.sync());
assert.ok(a.fromHost.length > 3);
const opening = a.fromHost.filter(msg => msg.kind !== "roster");
assert.equal(a.peer.play("pledge"), false);
assert.throws(() => host.attach(2, {}));
assert.throws(() => host.next(13));
assert.throws(() => host.play("day"));
sync();
for (const p of peers) assert.deepEqual(p.online(), [1,2,3,4]);
assert.equal(a.peer.play("day"), false);
assert.equal(a.peer.play("go 4000 1200"), true);
assert.equal(a.peer.play("guild 3"), false);
assert.equal(b.peer.play("crest 61"), true);
const first = a.toHost.shift();
a.session.receive(first);
b.session.receive(b.toHost.shift());
sync();
assert.equal(current,1);
assert.deepEqual(b.refused, ["stale"]);
assert.equal(game.records().sites[1].tx, 4000);
assert.ok(b.peer.play("crest 61"));
b.session.receive(b.toHost.shift());
sync();
assert.equal(game.records().sites[2].crest, 61);
assert.ok(b.peer.play("crest 61"));
b.session.receive(b.toHost.shift());
sync();
assert.deepEqual(b.refused, ["stale","unchanged"]);
assert.ok(c.peer.play("signal 3"));
host.next(1);
c.session.receive(c.toHost.shift());
sync();
assert.deepEqual(c.refused, ["stale"]);
assert.ok(host.play("guild 1"));
sync();
const before = performance.now();
for (let season = 0; season < 8; season++) {
  assert.ok(host.next(12));
  sync();
  const saved = game.snapshot();
  restore(await create(), world, saved);
}
assert.equal(game.records().day, 97);
const elapsed = performance.now() - before;
assert.ok(largest > 0 && largest < 128);
const saved = game.snapshot();
a.session.receive(first);
b.session.receive({kind:"order", action:"day", seq:current, number:4});
c.session.receive({kind:"order", action:"guild 1", seat:1, seq:current, number:2});
for (const p of peers) { assert.equal(p.closed(),1); p.session.detach(); }
assert.ok(game.snapshot() === saved);
const returning = await invite(2);
returning.sync();
assert.deepEqual(returning.online(), [1,2]);
assert.throws(() => restore(game, 12, initial));
assert.throws(() => restore(game, world, initial + "\n"));
for (const parts of [
  [opening[0],opening[2]],
  [...opening,{kind:"roster",online:[1,2,5]}],
  [{...opening[0], check:opening[0].check ^ 1}, ...opening.slice(1)],
  [{...opening[0], length:163841}],
  [...opening,{kind:"event",seq:2,seat:0,action:1,check:0}],
  [...opening,{kind:"event",seq:1,seat:0,action:1,check:0}],
]) {
  let closed = 0;
  const peer = joinWorld(await create(), world, {close() { closed++; }}, () => {}, assert.fail);
  parts.forEach(peer.receive);
  assert.equal(closed,1);
}
console.log("PARTY replay verified", {halls:512, day:97, guests:3, initialBytes:initial.length,
  snapshotFrames:opening.length-1, maxEventBytes:largest, populateMs:Math.round(ready-start),
  fourSimulations96DaysAndReloadMs:Math.round(elapsed)});
