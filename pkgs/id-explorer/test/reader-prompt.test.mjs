// The test supplies the native event boundary. Browser-origin messages
// and postMessage from a frame never qualify for the WebView handoff.
import assert from "node:assert/strict";
import test from "node:test";
import { readerPrompt } from "../player/isolation/reader-prompt.mjs";

const identity = { app: "stable-app", publisher: "owner", buildSha256: "f".repeat(64) };
const model = { ...identity, priv: { askedFor: [], canAskFor: [{ op: "time.tick" }] },
  limits: {}, requests: [{ scope: { op: "time.tick" }, maxUses: 3, expires: Date.now() + 300000 }] };

function fixture(t) {
  const events = new Map(), lifetime = new AbortController();
  t.after(() => lifetime.abort());
  const win = { location: new URL("https://appassets.androidplatform.net/try/player/?app=clock&offline=1"),
    addEventListener(type, fn, options) {
      events.set(type, fn);
      options.signal.addEventListener("abort", () => events.delete(type), { once: true });
    } };
  win.top = win;
  const surface = { ownerDocument: { defaultView: win, body: { contains: el => el === surface } },
    style: { opacity: "1" }, inert: false, isConnected: true };
  let active = true, ticket, owner;
  const display = { kind: "android", surface, attach(value, signal) { ticket = value; owner = signal; } };
  const make = () => readerPrompt(display, identity, "apps/clock", lifetime.signal, () => active);
  const handoff = (port, changes = {}) => events.get("message")?.({
    isTrusted: true, source: null, data: "id.permissions/v1/" + ticket?.nonce, ports: [port], ...changes,
  });
  return { make, display, win, surface, lifetime, ticket: () => ticket, handoff,
    leave: () => events.get("pagehide")(), owner: () => owner, revoke: () => { active = false; } };
}

test("an exact private admission uses one port and denies replacement, stale replies and cross-page prompts",
  { timeout: 5000 }, async t => {
    const f = fixture(t), prompt = f.make(), run = new AbortController();
    assert.equal(await prompt({ ...model, publisher: "wrong" }, run.signal), null);
    assert.equal(f.ticket(), undefined);
    const result = prompt(model, run.signal);
    const { nonce, ...admitted } = f.ticket();
    assert.match(nonce, /^[a-f0-9]{64}$/);
    assert.deepEqual(admitted, { ...identity, slug: "clock" });
    const { port1, port2 } = new MessageChannel();
    t.after(() => port2.close());
    const first = new Promise(resolve => { port2.onmessage = event => resolve(JSON.parse(event.data)); });
    for (const changes of [{ isTrusted: false }, { source: f.win }, { data: "id.permissions/v1/wrong" }])
      f.handoff({ start: () => assert.fail("unexpected native port") }, changes);
    f.handoff(port1);
    let duplicates = 0;
    f.handoff({ close: () => duplicates++ });
    assert.equal(duplicates, 1);
    const packet = await first;
    assert.ok(f.surface.inert);
    assert.equal(packet.app, identity.app);
    assert.equal(packet.buildSha256, identity.buildSha256);
    assert.equal(packet.requests[0].key, "time.tick");
    assert.ok(!JSON.stringify(packet).includes(nonce));
    const choices = [{ action: "once", maxUses: 1, expires: packet.requests[0].expires }];
    port2.postMessage(JSON.stringify({ id: packet.id, choices }));
    assert.deepEqual(await result, choices);
    assert.equal(f.surface.inert, false);
    const noStanding = new Promise(resolve => { port2.onmessage = e => resolve(JSON.parse(e.data)); });
    const restricted = prompt({ ...model, allowStanding: false }, run.signal);
    const limited = await noStanding;
    assert.equal(limited.allowStanding, false);
    port2.postMessage(JSON.stringify({ id: limited.id, choices: [
      { action: "standing", maxUses: 1, expires: limited.requests[0].expires },
    ] }));
    assert.deepEqual(await restricted, [null]);
    assert.equal(f.surface.inert, false);

    const next = new Promise(resolve => { port2.onmessage = e => resolve(JSON.parse(e.data)); });
    const pending = prompt(model, run.signal);
    const again = await next;
    f.revoke();
    port2.postMessage(JSON.stringify({ id: again.id, choices }));
    assert.equal(await pending, null);
    f.leave();
    assert.ok(f.owner().aborted);
    assert.equal(await prompt(model, run.signal), null);
  });

test("missing Android handoff, navigation, wallet retirement and cancelled decisions never open a web dialog",
  { timeout: 5000 }, async t => {
    for (const stop of ["cancel", "leave", "wallet", "reject"]) {
      const f = fixture(t), run = new AbortController();
      if (stop === "reject") f.display.attach = async () => { throw Error("unavailable"); };
      const prompt = f.make();
      const pending = prompt(model, run.signal);
      if (stop === "cancel") run.abort();
      if (stop === "leave") f.leave();
      if (stop === "wallet") f.lifetime.abort();
      assert.equal(await pending, null);
      assert.equal(await prompt(model, new AbortController().signal), null);
      assert.ok(!f.surface.inert);
    }
    const f = fixture(t);
    f.display.kind = "web";
    assert.throws(f.make, /permission-host-unavailable/);
    f.display.kind = "android";
    f.win.location.hash = "changed";
    assert.throws(f.make, /permission-host-unavailable/);
    f.win.location.hash = "";
    f.win.top = {};
    assert.throws(f.make, /permission-host-unavailable/);
  });

test("a private admission port carries only a ticket and cancellation, never a decision",
  { timeout: 5000 }, async t => {
    // Oracle: only the nonce-bound dialog port can return approval. Closing
    // either side of the control channel retires any outstanding prompt.
    for (const stop of ["native", "wallet", "navigation", "fake-choice"]) {
      const f = fixture(t), control = new MessageChannel(), dialog = new MessageChannel();
      t.after(() => { control.port2.close(); dialog.port2.close(); });
      f.display.admissionPort = control.port1;
      assert.throws(f.make, /permission-host-unavailable/);
      delete f.display.attach;
      const prompt = f.make(), run = new AbortController();
      const first = new Promise(resolve => { control.port2.onmessage = e => resolve(JSON.parse(e.data)); });
      const pending = prompt(model, run.signal);
      const ticket = await first;
      assert.match(ticket.nonce, /^[a-f0-9]{64}$/);
      assert.deepEqual(ticket, { ...identity, slug: "clock", nonce: ticket.nonce });
      const packet = new Promise(resolve => { dialog.port2.onmessage = e => resolve(JSON.parse(e.data)); });
      f.handoff(dialog.port1, { data: "id.permissions/v1/" + ticket.nonce });
      const { id } = await packet;
      assert.ok(f.surface.inert);
      const cancel = new Promise(resolve => { control.port2.onmessage = e => resolve(e.data); });
      if (stop === "native") control.port2.postMessage("closed");
      if (stop === "wallet") f.lifetime.abort();
      if (stop === "navigation") f.leave();
      if (stop === "fake-choice") control.port2.postMessage(JSON.stringify({ id,
        choices: [{ action: "once", maxUses: 1, expires: model.requests[0].expires }] }));
      assert.equal(await pending, null);
      assert.equal(await cancel, "cancel");
      assert.equal(f.surface.inert, false);
      assert.equal(f.surface.style.opacity, "1");
      assert.equal(await prompt(model, run.signal), null);
    }
  });

test("retiring a reader before its first ask discards the unused control channel",
  { timeout: 5000 }, async t => {
    const f = fixture(t), { port1, port2 } = new MessageChannel();
    t.after(() => port2.close());
    delete f.display.attach;
    f.display.admissionPort = port1;
    const first = new Promise(resolve => { port2.onmessage = e => resolve(e.data); });
    const prompt = f.make();
    f.leave();
    assert.equal(await first, "cancel");
    assert.equal(await prompt(model, new AbortController().signal), null);
  });
