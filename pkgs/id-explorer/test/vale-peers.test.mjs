// Usage: node --test test/vale-peers.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { hostVale, guestVale } from "../realms/vale-peers.mjs";
import * as vale from "../realms/vale-rules.mjs";

// Two FIFO queues per seat permit simultaneous submissions, late ACKs
// and interrupted transfers without changing the production transport.
function room(rules = vale, saved = null) {
  const closed = [], local = [], writes = [];
  let fail = false;
  const host = hostVale(17, saved, {
    save(next) {
      if (fail) throw new Error("No space");
      writes.push(structuredClone(next));
    },
    show: (...values) => local.push(values),
    close: seat => closed.push(seat),
  }, rules);
  function invite(seat) {
    const outbound = [], inbound = [], shown = [];
    let lost = 0;
    function enqueue(queue, msg) {
      const line = JSON.stringify(msg);
      assert.ok(Buffer.byteLength(line) <= 16384);
      assert.match(msg.kind, /^vale-/);
      queue.push(JSON.parse(line));
      return true;
    }
    host.attach(seat, msg => enqueue(inbound, msg));
    const guest = guestVale({
      world:17, seat, send:msg => enqueue(outbound, msg),
      show:(...values) => shown.push(values), close:() => lost++,
    });
    const push = () => outbound.splice(0).forEach(msg => host.receive(seat, msg));
    const pull = () => inbound.splice(0).forEach(guest.receive);
    function flush() {
      for (let i = 0; i < 8 && (inbound.length || outbound.length); i++) {
        push();
        pull();
      }
      assert.equal(inbound.length + outbound.length + lost, 0);
    }
    return {guest, inbound, outbound, shown, push, pull, flush, lost:() => lost};
  }
  return {host, invite, local, closed, writes, fail:() => fail = true};
}

test("oracle: a real private guest sees exactly its seat projection after play and a cold rejoin", () => {
  const r = room();
  const a = r.invite(2), idle = r.invite(3);
  assert.equal(a.guest.play("talk mira"), false);
  assert.equal(r.host.play("talk mira"), false);
  assert.ok(r.host.open());
  assert.equal(a.inbound.length + r.writes.length, 0);
  assert.ok(a.guest.open());
  assert.equal(a.guest.open(), false);
  a.flush();
  assert.deepEqual(a.shown[0][0], vale.projectVale(vale.createVale(17), 2));
  assert.ok(a.guest.play("talk mira"));
  assert.equal(a.guest.play("gather wood1"), false);
  a.flush();
  assert.equal(r.writes.length, 1);
  assert.equal(a.shown.at(-1)[2], false);
  assert.deepEqual(a.shown.at(-1)[0], vale.projectVale(r.writes[0], 2));
  assert.deepEqual(r.local.at(-1)[0], vale.projectVale(r.writes[0], 1));
  assert.equal(idle.inbound.length, 0);
  assert.deepEqual(r.closed, []);
  r.host.detach(2);
  const cold = room(vale, r.writes[0]);
  const rejoined = cold.invite(2);
  rejoined.guest.open();
  rejoined.flush();
  assert.deepEqual(rejoined.shown[0][0], a.shown.at(-1)[0]);
  assert.equal(cold.writes.length, 0);
  assert.ok(rejoined.guest.play("gather wood1"));
  rejoined.flush();
  assert.equal(cold.writes.length, 1);
});

// A tiny replacement for the rules makes hidden values and writes easy
// to count. Transmitted frames still traverse the full protocol.
function fixture(label = "") {
  return {
    createVale: world => ({world, rev:0, held:[null, "one", "two", "three", "four"]}),
    validateVale: (s, world, capacity) => s.world === world && s.held.length === capacity + 1,
    projectVale: (s, me) => ({world:s.world, me, rev:s.rev, bag:s.held[me], label}),
    actVale(s, seat, cmd) {
      if (cmd === "deny") throw new Error("No stock left.");
      const held = [...s.held];
      held[seat] = cmd;
      return {state:{...s, held, rev:s.rev + 1}, message:"Received " + cmd};
    },
  };
}

test("oracle: concurrent purchases spend once and only the issuing player receives their receipt", () => {
  const r = room(fixture());
  const a = r.invite(2), b = r.invite(3), c = r.invite(4);
  for (const p of [a,b,c]) {
    p.guest.open();
    p.flush();
  }
  a.guest.play("saffron");
  b.guest.play("crystal");
  a.push();
  b.push();
  b.pull();
  assert.equal(b.shown.at(-1)[3], true, "a broadcast must not release the pending order");
  assert.equal(b.guest.play("deny"), false);
  for (const p of [a,b,c]) p.flush();
  assert.equal(r.writes.length, 1);
  assert.deepEqual(r.writes[0].held, [null,"one","saffron","three","four"]);
  assert.equal(a.shown.at(-1)[1], "Received saffron");
  assert.match(b.shown.at(-1)[1], /changed/);
  assert.deepEqual(b.shown.at(-1).slice(2), [true,false]);
  assert.doesNotMatch(JSON.stringify([b.shown,c.shown]), /saffron/);
  assert.equal(r.local.length, 0, "host may stay on the main map");
  assert.ok(b.guest.play("deny"));
  b.flush();
  assert.deepEqual(b.shown.at(-1).slice(1), ["No stock left.",true,false]);
  assert.ok(b.guest.play("crystal"));
  for (const p of [b,c,a]) p.flush();
  assert.equal(r.writes.length, 2);
  assert.equal(b.shown.at(-1)[0].bag, "crystal");
  assert.deepEqual(r.closed, []);
});

test("oracle: a failed save publishes neither inventory changes nor a success message", () => {
  const r = room(fixture());
  const p = r.invite(3);
  r.host.open();
  p.guest.open();
  p.flush();
  r.fail();
  p.guest.play("lost");
  p.flush();
  assert.deepEqual(p.shown.at(-1)[0], p.shown[0][0]);
  assert.match(p.shown.at(-1)[1], /save/);
  assert.equal(p.shown.at(-1)[2], true);
  assert.equal(r.local.length, 1);
  r.host.play("lost");
  assert.equal(r.local.at(-1)[2], true);
  assert.deepEqual(r.local.at(-1)[0], r.local[0][0]);
  assert.equal(r.writes.length + p.inbound.length, 0);
});

test("oracle: multibyte snapshots fit the frame budget and a slow client converges in two deliveries", () => {
  const label = "🌒木".repeat(11500) + '"\\'.repeat(1500);
  const r = room(fixture(label));
  const p = r.invite(4);
  r.host.open();
  p.guest.open();
  p.push();
  const first = p.inbound.length;
  assert.ok(first > 3 && first < 26);
  for (let i = 0; i < 40; i++) r.host.play("turn " + i);
  assert.equal(p.inbound.length, first);
  p.flush();
  assert.deepEqual(p.shown.map(([view]) => view.rev), [0,40]);
  assert.equal(p.shown.at(-1)[0].label, label);
  assert.deepEqual(r.closed, []);
  const huge = room(fixture("🌒".repeat(24576)));
  const q = huge.invite(2);
  q.guest.open();
  q.push();
  assert.deepEqual(huge.closed, [2]);
  assert.equal(q.inbound.length, 0);
});

test("oracle: wire commands cannot assign a seat, inject a save, replay, or bypass the initial view", () => {
  const bad = {kind:"vale-play", id:2, rev:0, cmd:"take"};
  for (const msg of [
    {...bad, seat:1}, {...bad, state:{}}, {...bad, id:1}, {...bad, rev:-1},
    {...bad, cmd:"a".repeat(81)}, {...bad, cmd:"x\ny"}, {...bad, cmd:[]},
    {kind:"vale-ack",seq:1}, {kind:"vale-view",id:2}, null,
  ]) {
    const r = room(fixture());
    const p = r.invite(2);
    p.guest.open();
    p.flush();
    r.host.receive(2, msg);
    assert.deepEqual(r.closed, [2]);
    assert.equal(r.writes.length, 0);
  }
  const r = room(fixture());
  assert.throws(() => r.invite(1));
  assert.throws(() => r.invite(5));
  r.invite(4);
  assert.throws(() => r.invite(4));
  r.host.receive(4, {...bad, id:1});
  assert.deepEqual(r.closed, [4]);
  const p = r.invite(2);
  p.guest.open();
  p.flush();
  p.guest.play("take");
  p.flush();
  r.host.receive(2, bad);
  assert.deepEqual(r.closed, [4,2]);
  assert.equal(r.writes.length, 1);
});

test("oracle: malformed projections never partially update the UI and a fresh seat gets a new sequence", () => {
  for (const corrupt of [
    list => list.reverse(),
    list => list.splice(1,0,list[0]),
    list => list[0].seq++,
    list => list[0].size = 200000,
    list => list[0].reply++,
    list => list[0].text = list[0].text.replace('"me":2','"me":1'),
    list => list[0].text = list[0].text.replace('"world":17','"world":18'),
  ]) {
    const r = room(fixture("h".repeat(9000)));
    const p = r.invite(2);
    p.guest.open();
    p.push();
    corrupt(p.inbound);
    p.pull();
    assert.equal(p.shown.length, 0);
    assert.equal(p.lost(), 1);
    assert.equal(p.guest.open(), false);
    r.host.detach(2);
    const replacement = r.invite(2);
    replacement.guest.open();
    replacement.flush();
    assert.equal(replacement.shown.length, 1);
  }
});
