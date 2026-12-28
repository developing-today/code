import assert from "node:assert/strict";
import test from "node:test";
import { harnessFixture, step } from "./payments-reader-fixture.mjs";
import { permissionLimits } from "../player/isolation/permission-limits.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { owner } from "./release-fixture.mjs";

async function privateApp(t, marker = false) {
  const scope = { op: "time.tick" };
  const wants = { requests: [{ id: "clock", cap: "permission.request", args: {
    scope, expires: Date.now() + 45_000, maxUses: 1, reason: "private display text",
  } }] };
  const f = await harnessFixture(t, { wants, after: {},
    priv: { askedFor: [], canAskFor: [scope], noAdditional: marker } });
  const shown = [], receipts = [];
  let at = Date.now() + 1000;
  async function login(answer, limits) {
    const session = await f.wallet(owner, { now: () => at });
    const escalation = {
      ...limits, pause: () => () => {},
      async prompt(model) {
        shown.push(model.requests.length);
        return [typeof answer === "function" ? await answer() : answer];
      },
      retain(item) { receipts.push(item.id); return item.id; },
    };
    const { app, open } = await f.publish(session, { escalation });
    const player = await open();
    return { app, ...session, run: () => player.run({ actions: [step, step, { op: "effects" }] }) };
  }
  const records = () => f.db.sql.exec("SELECT * FROM wallet_permission_requests").toArray();
  return { ...f, login, shown, receipts, records, advance(ms) { at += ms; } };
}

test("#32571 dismissal cooldown survives a new authenticated wallet and app key", async t => {
  const f = await privateApp(t);
  const policy = { windowMs: 1000, cooldownMs: 5000 };
  const first = await f.login(null, policy);
  assert.ok((await first.run()).ok);
  assert.deepEqual(f.shown, [1]);
  assert.equal(f.receipts.length, 1);
  const [entry] = f.records();
  assert.equal(entry.blocked_until - entry.started, 5000);
  assert.equal(entry.pending_until, 0);
  assert.ok(!JSON.stringify(entry).includes("private display text"));
  await first.app.rotate();
  first.close();
  f.advance(4999);
  const second = await f.login({ action: "once" }, policy);
  assert.ok((await second.run()).ok);
  assert.deepEqual(f.shown, [1]);
  assert.equal(f.receipts.length, 1);
  f.advance(1);
  assert.ok((await second.run()).ok);
  assert.deepEqual(f.shown, [1, 1]);
  assert.equal(f.records()[0].pending_until, 0);
  assert.equal(f.records()[0].blocked_until, 0);
  assert.equal(f.records().length, 1);
});

test("#32571 connected request count is per reader and app across wallet restarts", async t => {
  const f = await privateApp(t);
  async function attempt() {
    const session = await f.login({ action: "once" }, { maxRequests: 2, windowMs: 3000 });
    assert.ok((await session.run()).ok);
    session.close();
  }
  await attempt();
  await attempt();
  f.advance(2999);
  await attempt();
  assert.equal(f.shown.length, 2);
  assert.equal(f.records().length, 2);
  f.advance(1);
  await attempt();
  assert.equal(f.shown.length, 3);
  assert.equal(f.records().length, 1);
});

test("#32571 duplicate private prompts collapse across concurrent wallet instances", async t => {
  const f = await privateApp(t);
  const entered = Promise.withResolvers(), release = Promise.withResolvers();
  const first = await f.login(() => { entered.resolve(); return release.promise; });
  const second = await f.login({ action: "once" });
  const waiting = first.run();
  try {
    await entered.promise;
    assert.ok((await second.run()).ok);
    assert.equal(f.records().length, 1);
    assert.equal(f.receipts.length, 0);
    assert.deepEqual(f.shown, [1]);
  } finally { release.resolve({ action: "once" }); }
  assert.ok((await waiting).ok);
  assert.equal(f.records()[0].pending_until, 0);
  assert.equal(f.receipts.length, 1);
});

test("#32571 no-additional and failed queue writes never open a private prompt", async t => {
  for (const marker of [true, false]) {
    const f = await privateApp(t, marker);
    const account = await f.login({ action: "once" });
    if (!marker) f.db.sql.exec(`CREATE TRIGGER reject_request BEFORE INSERT ON wallet_permission_requests
      BEGIN SELECT RAISE(ABORT,'unavailable'); END`);
    assert.ok((await account.run()).ok);
    assert.deepEqual(f.shown, []);
    assert.deepEqual(f.records(), []);
    assert.deepEqual(f.receipts, []);
  }
});

test("#32571 a shared prompt reserves the whole group atomically and cannot release another account", t => {
  const storage = catalogDb(), signal = new AbortController().signal;
  t.after(storage.close);
  const bind = (user = owner, provider = "home", publisher = "author", app = "app") =>
    permissionLimits({ storage, user, provider, active: () => true, signal })(publisher, app, 3, 1000);
  const current = bind(), other = bind();
  const keys = ["time.tick", "picture"];
  const { tickets } = current.reserve(keys, 1000);
  assert.equal(other.inspect(keys, 1000), "pending");
  assert.equal(other.reserve(["new", "more"], 1000).status, "deny");
  assert.equal(other.inspect(["new"], 1000), null);
  assert.equal(storage.sql.exec("SELECT count(*) AS n FROM wallet_permission_requests").toArray()[0].n, 2);
  for (const independent of [bind("other"), bind(owner, "other"), bind(owner, "home", "new"),
    bind(owner, "home", "author", "other")]) {
    assert.equal(independent.inspect(keys, 1000), null);
  }
  assert.ok(tickets[0](1100, 5000));
  assert.equal(tickets[0](1100, 0), false);
  assert.equal(other.inspect(["time.tick"], 1100), "deny");
  assert.equal(other.inspect(["picture"], 1100), "pending");
  assert.ok(tickets[1](1100, 0));
  assert.equal(other.inspect(["picture"], 1100), null);
  assert.equal(other.inspect(keys, 5000), null);
  const [stale] = other.reserve(["picture"], 5000).tickets;
  assert.equal(other.inspect(["picture"], 604999), "pending");
  const [fresh] = current.reserve(["picture"], 605000).tickets;
  assert.throws(() => stale(605000, 0), /unavailable/);
  assert.equal(other.inspect(["picture"], 605000), "pending");
  assert.ok(fresh(605001, 0));
});
