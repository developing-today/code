import test from "node:test";
import assert from "node:assert/strict";
import {guestSocial, hostSocial} from "../realms/vale-social.mjs";

// Keep heartbeats, expiry and the two rate limiters deterministic.
function timeline() {
  let ms = 0, id = 0;
  const timers = new Map();
  return {
    now:() => ms,
    set(fn, wait) { timers.set(++id, {at:ms + wait, fn}); return id; },
    clear(key) { timers.delete(key); },
    size:() => timers.size,
    advance(delta) {
      const end = ms + delta;
      for (;;) {
        const first = [...timers.entries()].sort((a, b) => a[1].at - b[1].at)[0];
        if (!first || first[1].at > end) break;
        timers.delete(first[0]);
        ms = first[1].at;
        first[1].fn();
      }
      ms = end;
    },
  };
}

function party() {
  const clock = timeline();
  const closed = [], log = [], doors = new Map();
  const host = hostSocial({show:event => log.push(event), close:n => closed.push(n), clock});
  function connect(seat) {
    const link = {log:[], fromGuest:[], fromHost:[]};
    const peer = guestSocial({
      seat, clock, show:event => link.log.push(event), close:() => closed.push(-seat),
      send(packet) {
        link.fromGuest.push(packet);
        if (!link.holdGuest) host.receive(seat, packet);
        return true;
      },
    });
    host.attach(seat, packet => {
      link.fromHost.push(packet);
      if (!link.holdHost) peer.receive(packet);
      return true;
    });
    doors.set(seat, peer);
    return Object.assign(link, {peer});
  }
  function end() {
    host.destroy();
    for (const peer of doors.values()) peer.destroy();
    assert.equal(clock.size(), 0);
  }
  return {host, clock, log, closed, connect, end};
}
const chats = events => events.filter(event => event.kind === "chat");
const positions = (events, seat) => events.filter(event => event.kind === "move" && event.seat === seat);

test("oracle: each party member sees a chat exactly once from its assigned seat, only after host echo", () => {
  const {host, log, connect, closed, end} = party();
  const a = connect(2), b = connect(3), c = connect(4);
  assert.throws(() => host.attach(2, () => true));
  assert.throws(() => host.attach(1, () => true));
  assert.throws(() => host.attach(5, () => true));
  a.peer.move(1, 2, 4);
  b.peer.move(2, 3, 8);
  c.peer.move(3, 4, 16);
  b.holdGuest = true;
  assert.equal(b.peer.say("   <b>River</b>\n🌊  "), true);
  assert.equal(chats(b.log).length, 0);
  const line = b.fromGuest.at(-1);
  host.receive(3, line);
  host.receive(3, line);
  b.peer.receive(b.fromHost.at(-1));
  assert.equal(host.say("Coming!"), true);
  for (const events of [log, a.log, b.log, c.log]) {
    assert.deepEqual(chats(events), [
      {kind:"chat", seat:3, text:"<b>River</b> 🌊"},
      {kind:"chat", seat:1, text:"Coming!"},
    ]);
  }
  assert.ok(!Object.hasOwn(line, "seat"));
  assert.deepEqual(closed, []);
  end();
});

test("oracle: stale echoes, welcomes and commands lose access on re-entry and seat reuse", () => {
  const {host, log, connect, closed, end} = party();
  const a = connect(2);
  a.peer.move(15, 22);
  a.peer.say("Before");
  const [oldWelcome] = a.fromHost, oldEcho = a.fromHost.at(-1), oldRequest = a.fromGuest.at(-1);
  a.peer.leave();
  host.say("Away");
  assert.deepEqual(chats(a.log).map(e => e.text), ["Before"]);
  a.holdHost = true;
  a.peer.move(18, 22);
  const fresh = a.fromHost.at(-1);
  a.peer.receive(oldWelcome);
  a.peer.receive(oldEcho);
  a.holdHost = false;
  a.peer.receive(fresh);
  a.peer.receive(oldEcho);
  host.receive(2, {...oldRequest, seq:100});
  assert.deepEqual(chats(a.log).map(e => e.text), ["Before"]);
  assert.equal(a.peer.say("Back"), true);
  host.detach(2);
  a.peer.destroy();
  const b = connect(2);
  host.receive(2, oldRequest);
  b.peer.move(15, 22);
  b.peer.receive(oldEcho);
  assert.equal(chats(b.log).length, 0);
  b.peer.say("New");
  assert.deepEqual(chats(log).map(e => e.text), ["Before", "Away", "Back", "New"]);
  assert.deepEqual(closed, []);
  end();
});

test("oracle: a burst sends its leading and final tiles, a silent player disappears after eight seconds", () => {
  const {clock, log, connect, closed, end} = party();
  const a = connect(2), b = connect(3);
  b.peer.move(20, 21);
  a.peer.move(1, 1);
  for (let x = 2; x < 56; x++) a.peer.move(x, 39, 46655);
  clock.advance(124);
  assert.equal(positions(log, 2).length, 1);
  clock.advance(1);
  const expected = [
    {kind:"move", seat:2, x:1, y:1, look:0},
    {kind:"move", seat:2, x:55, y:39, look:46655},
  ];
  assert.deepEqual(positions(log, 2), expected);
  assert.deepEqual(positions(b.log, 2), expected);
  assert.deepEqual(positions(a.log, 2), []);
  clock.advance(9000);
  assert.equal(positions(log, 2).length, 5);
  a.holdGuest = true;
  clock.advance(7999);
  assert.equal(log.filter(e => e.kind === "leave").length, 0);
  clock.advance(1);
  for (const events of [log, b.log])
    assert.deepEqual(events.filter(e => e.kind === "leave"), [{kind:"leave", seat:2}]);
  assert.deepEqual(closed, []);
  end();
});

test("oracle: every valid gesture stream converges to its latest legal tile within one send slot", () => {
  const {host, clock, connect, end} = party();
  const a = connect(2);
  a.peer.move(15, 22);
  let seed = 273;
  const random = n => (seed = Math.imul(1664525, seed) + 1013904223 >>> 0) % n;
  for (let cycle = 0; cycle < 80; cycle++) {
    let target;
    for (let i = 0; i < 50; i++) {
      clock.advance(random(10));
      target = {x:random(56), y:random(40), look:random(46656)};
      host.move(target.x, target.y, target.look);
    }
    assert.equal(host.move(56, 0, 0), false);
    assert.equal(host.move(0, 40, 0), false);
    assert.equal(host.move(0, 1.5, 0), false);
    assert.equal(host.move(0, 0, 46656), false);
    clock.advance(125);
    const seen = positions(a.log, 1);
    assert.deepEqual(seen.at(-1), {kind:"move", seat:1, ...target});
    assert.ok(seen.length <= Math.floor(clock.now()/125) + 1);
    assert.ok(clock.size() <= 4);
  }
  end();
});

test("oracle: Unicode messages have a hard size limit and bursts cannot monopolize the link", () => {
  const {host, log, clock, connect, end} = party();
  const a = connect(2);
  a.peer.move(0, 1);
  for (const line of [null, {}, "", "\t", "\u0000", "abc\u202e", "\ud800", "🌴".repeat(181)])
    assert.equal(a.peer.say(line), false);
  assert.equal(a.peer.say("🌴".repeat(180)), true);
  assert.equal(a.peer.say("one"), true);
  assert.equal(a.peer.say("two"), true);
  assert.equal(a.peer.say("three"), false);
  const packet = a.fromGuest.at(-1);
  for (let i = 1; i <= 200; i++) host.receive(2, {...packet, seq:packet.seq + i});
  assert.equal(chats(log).length, 4);
  clock.advance(1000);
  host.receive(2, {...packet, seq:packet.seq + 201});
  assert.equal(chats(log).length, 5);
  end();
});

test("oracle: injected seats, invalid tiles and extra fields never reach another player", () => {
  for (const bad of [{seat:4}, {x:56}, {y:-1}, {look:46656}, {seq:{}}, {position:"fire"}, {kind:"vale-social-forged"}]) {
    const {host, connect, log, closed, end} = party();
    const a = connect(2), b = connect(3);
    b.peer.move(4, 5);
    a.peer.move(2, 3);
    const before = positions(log, 2);
    host.receive(2, {...a.fromGuest.at(-1), seq:2, ...bad});
    assert.deepEqual(closed, [2]);
    assert.deepEqual(positions(log, 2), before);
    assert.deepEqual(positions(b.log, 2), before);
    end();
  }
  const {host, connect, closed, end} = party();
  const a = connect(2);
  a.peer.move(2, 3);
  host.say("Meet at camp");
  a.peer.receive({...a.fromHost.at(-1), seq:2, seat:5});
  assert.deepEqual(closed, [-2]);
  assert.equal(chats(a.log).length, 1);
  end();
});
