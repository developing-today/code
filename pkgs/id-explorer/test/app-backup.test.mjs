import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { backupResponse } from "../src/app-backup.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { catalogDb } from "./catalog-db.mjs";

const origin = "https://id.test";
const endpoint = origin + "/try/player/backup";
const ids = ["1","2","3"].map(digit => "u-" + digit.repeat(64));
const [alice, bob] = ids;
const empty = owner => ({ owner, revision: null, updatedAt: null, data: null });

function setup(t) {
  const db = catalogDb();
  t.after(db.close);
  const sessions = new PublisherAccounts(db);
  const cookies = new Map(), hashes = new Map();
  for (const id of ids) {
    const key = createHash("sha256").update(id).digest("hex");
    const hash = createHash("sha256").update(key).digest("hex");
    db.sql.exec("INSERT INTO web_sessions VALUES(?,?,?)", hash, id, Date.now() + 600000);
    cookies.set(id, "__Host-launchpad=" + key);
    hashes.set(id, hash);
  }
  async function request(owner, path, options, expected, allow = true) {
    const req = new Request(endpoint + path, {
      ...options, headers: { cookie: cookies.get(owner) ?? "", ...options.headers },
    });
    const result = await backupResponse(req, db, sessions, () => allow);
    const value = await result.json();
    assert.equal(result.headers.get("cache-control"), "private, no-store");
    assert.equal(result.headers.get("access-control-allow-origin"), null);
    assert.equal(result.status, expected, value.error);
    if (expected !== 200) {
      assert.deepEqual(Object.keys(value), ["error"]);
      assert.equal(typeof value.error, "string");
    }
    return value;
  }
  const get = (owner, app, expected = 200) => request(owner, "?app=" + app, {}, expected);
  const post = (owner, fields, expected = 200, headers = {}, allow = true) => {
    const body = JSON.stringify(fields);
    return request(owner, "", { method: "POST", body, headers: {
      origin, "content-type": "application/json", "content-length": String(Buffer.byteLength(body)), ...headers,
    } }, expected, allow);
  };
  return { db, sessions, hashes, request, get, post };
}

test("oracle: private rows match an independent map of (active ID, installed app) across writes and deletions", async t => {
  const { get, post } = setup(t);
  const apps = ["irc", "phpbb", "obsidian", "checklist", "chess"];
  const model = new Map(), revisions = new Set();
  for (let i = 0; i < 75; i++) {
    const owner = ids[i % ids.length], app = apps[i % apps.length];
    const key = owner + "/" + app;
    const prior = model.get(key) || empty(owner);
    assert.deepEqual(await get(owner, app), prior);
    const data = i % 7 === 0 ? null : "\uFEFF☀\0\n" + i + " café";
    const saved = await post(owner, { owner, app, data, revision: prior.revision });
    if (data === null) {
      assert.deepEqual(saved, empty(owner));
      model.delete(key);
    } else {
      assert.ok(Number.isSafeInteger(saved.updatedAt) && saved.updatedAt > 0);
      assert.ok(saved.revision && !revisions.has(saved.revision));
      revisions.add(saved.revision);
      model.set(key, { ...saved, owner, data });
    }
    assert.deepEqual(await get(owner, app), model.get(key) || empty(owner));
  }
});

test("oracle: one writer wins each revision and old copies cannot overwrite or remove a recreated slot", async t => {
  const { db, get, post } = setup(t);
  const fields = { app: "obsidian", owner: alice, revision: null, data: "original" };
  const first = await post(alice, fields);
  await post(alice, fields, 409);
  const writes = ["first edit", "second edit"].map(data => ({ ...fields, revision: first.revision, data }));
  const results = await Promise.all(writes.map(message => backupResponse(new Request(endpoint, {
    method: "POST", body: JSON.stringify(message), headers: {
      origin, "content-type": "application/json", "content-length": String(Buffer.byteLength(JSON.stringify(message))),
    },
  }), db, { actor: () => ({ id: alice, guest: false }) }, () => true)));
  assert.deepEqual(results.map(r => r.status).sort(), [200, 409]);
  const winner = await results.find(r => r.ok).json();
  assert.equal(winner.data, writes[results.findIndex(r => r.ok)].data);
  await post(alice, { ...fields, revision: first.revision, data: null }, 409);
  assert.deepEqual(await get(alice, fields.app), winner);
  await post(alice, { ...fields, revision: winner.revision, data: null });
  assert.deepEqual(await get(alice, fields.app), empty(alice));
  const next = await post(alice, fields);
  assert.notEqual(next.revision, first.revision);
  await post(alice, { ...fields, revision: first.revision, data: "stale" }, 409);
  assert.deepEqual(await get(alice, fields.app), next);
});

test("oracle: only the signed-in active ID is allowed access, including after linking, switching and logout", async t => {
  const { sessions, hashes, get, post, request } = setup(t);
  const fields = { app: "irc", owner: alice, revision: null, data: "local conversation" };
  await get(null, fields.app, 401);
  await post(null, fields, 401);
  const saved = await post(alice, fields);
  await request(bob, "?app=irc&owner=" + alice, {}, 400);
  await post(bob, { ...fields, revision: saved.revision }, 409);
  assert.deepEqual(await get(bob, "irc"), empty(bob));
  assert.ok(sessions.links.join(alice, bob));
  assert.ok(sessions.links.choose(hashes.get(alice), alice, bob));
  assert.deepEqual(await get(alice, "irc"), empty(bob));
  await post(alice, { ...fields, revision: saved.revision }, 409);
  assert.ok(sessions.links.choose(hashes.get(alice), alice, alice));
  assert.deepEqual(await get(alice, "irc"), saved);
  sessions.sql("DELETE FROM web_sessions WHERE hash=?", hashes.get(alice));
  await get(alice, "irc", 401);
  await post(alice, fields, 401);
});

test("oracle: malformed, oversized, cross-origin or throttled requests never replace a valid backup", async t => {
  const { get, post, request } = setup(t);
  const fields = { app: "checklist", owner: alice, data: "☀".repeat(256 * 1024), revision: null };
  const original = await post(alice, fields);
  const edit = { ...fields, revision: original.revision, data: "edit" };
  await post(alice, { ...edit, data: fields.data + "x" }, 413);
  await post(alice, { ...edit, data: "\uD800" }, 400);
  await post(alice, { ...edit, data: "" }, 400);
  await post(alice, { ...edit, revision: 4 }, 400);
  await post(alice, { ...edit, another: true }, 400);
  await post(alice, { ...edit, app: "unknown-app" }, 400);
  await post(alice, edit, 403, { origin: "https://another.test" });
  await post(alice, edit, 415, { "content-type": "text/plain" });
  await post(alice, edit, 400, { "content-length": "1" });
  await post(alice, edit, 429, {}, false);
  await request(alice, "?app=checklist", { method: "PUT" }, 405);
  await request(alice, "?app=checklist", { headers: { origin: "https://another.test" } }, 403);
  await get(alice, "checklist&app=irc", 400);
  assert.deepEqual(await get(alice, fields.app), original);
});

test("oracle: an account switch during upload leaves both owners' slots untouched", async t => {
  const { db, get } = setup(t);
  const body = JSON.stringify({ app: "obsidian", owner: alice, revision: null, data: "draft" });
  const identities = [alice, bob];
  const request = new Request(endpoint, {
    method: "POST", body, headers: {
      origin, "content-type": "application/json", "content-length": String(Buffer.byteLength(body)),
    },
  });
  const response = await backupResponse(request, db, {
    actor: async () => ({ id: identities.shift(), guest: false }),
  }, () => true);
  assert.equal(response.status, 409);
  assert.deepEqual(await get(alice, "obsidian"), empty(alice));
  assert.deepEqual(await get(bob, "obsidian"), empty(bob));
});
