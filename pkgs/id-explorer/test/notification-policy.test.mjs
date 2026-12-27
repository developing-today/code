import test from "node:test";
import assert from "node:assert/strict";
import { matchesTransaction, transactionNotifications } from "../player/isolation/notification-policy.mjs";

const defaults = { enabled: true, mode: "all", revision: 0 };
const disabled = { enabled: false, mode: "failures" };

function fixture() {
  const rows = new Map();
  const store = {
    read: user => rows.get(user),
    commit(user, revision, next, signal) {
      if (signal.aborted || revision !== (rows.get(user)?.revision ?? 0)) return false;
      rows.set(user, next);
      return true;
    },
  };
  function open(user, signal = new AbortController().signal) {
    return transactionNotifications({ user, store, signal });
  }
  return { rows, store, open };
}

test("oracle: every flag combination matches exactly the selected class when enabled", () => {
  const masks = { all: 8, failures: 1, "multi-stage": 2, "offline-party": 4 };
  for (let flags = 0; flags < 8; flags++) {
    const facts = { failed: !!(flags & 1), multiStage: !!(flags & 2), offlineParty: !!(flags & 4) };
    for (const [mode, mask] of Object.entries(masks)) {
      for (const enabled of [true, false]) {
        assert.equal(matchesTransaction({ enabled, mode }, facts), enabled && !!((flags | 8) & mask));
      }
    }
  }
  const offline = { mode: "offline-party", enabled: true };
  for (const offlineParty of [undefined, null, "unknown", 1]) {
    assert.equal(matchesTransaction(offline, { offlineParty }), false);
  }
});

test("oracle: a fresh account starts enabled for all, and only a live snapshot of that account can save", async () => {
  const { rows, open } = fixture();
  const first = open("user-a"), other = open("user-b");
  const a = await first.read(), b = await other.read();
  assert.deepEqual(a, defaults);
  assert.equal(rows.size, 0);
  assert.ok(Object.isFrozen(a));
  await assert.rejects(first.save(b, disabled), /notification-snapshot/);
  await assert.rejects(first.save({ ...a }, disabled), /notification-snapshot/);
  const saved = await first.save(a, disabled);
  assert.deepEqual(saved, { ...disabled, revision: 1 });
  assert.deepEqual(await open("user-a").read(), saved);
  assert.deepEqual(await other.read(), defaults);
  await assert.rejects(first.save(a, defaults), /notification-conflict/);
  assert.deepEqual(await first.read(), saved);
  assert.throws(() => open(""), /notification-session/);
});

test("oracle: a damaged, foreign or unreadable row never becomes a fresh enabled preference", async () => {
  const { rows, open, store } = fixture();
  const policy = open("account");
  const initial = await policy.read();
  for (const malformed of [{ mode: "unknown", enabled: true }, { enabled: 1, mode: "all" }]) {
    await assert.rejects(policy.save(initial, malformed), /notification-choice/);
    assert.equal(rows.size, 0);
  }
  await policy.save(initial, disabled);
  const valid = rows.get("account");
  for (const value of [null, {}, { ...valid, user: "another" }, { ...valid, revision: 0 },
    { ...valid, mode: "all-apps" }, { ...valid, schema: "v2" }, { ...valid, enabled: "true" }]) {
    rows.set("account", value);
    await assert.rejects(policy.read(), /notification-/);
  }
  store.read = () => { throw Error("storage offline"); };
  await assert.rejects(policy.read(), /storage offline/);
});

test("oracle: no success without commit acknowledgement and abort fences a pending save", async () => {
  const { open, store, rows } = fixture();
  const session = new AbortController();
  const policy = open("account", session.signal);
  const start = await policy.read(), commit = store.commit;
  store.commit = async () => undefined;
  await assert.rejects(policy.save(start, disabled), /notification-conflict/);
  let resume;
  store.commit = (...args) => new Promise(resolve => { resume = () => resolve(commit(...args)); });
  const attempt = policy.save(start, disabled);
  session.abort();
  resume();
  await assert.rejects(attempt, /session-ended/);
  await assert.rejects(policy.read(), /session-ended/);
  await assert.rejects(policy.save(start, disabled), /session-ended/);
  assert.equal(rows.size, 0);
});
