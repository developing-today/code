// State backup (#14951): the MessageStore export/import round trip,
// driven through the real Worker fetch and the real Durable Object
// (node:sqlite harness, as in do-store.test.mjs) with a fake Drive
// API standing in for the backup Drive. Oracle: a namespace restored
// from an export reads back the source's state — stats, identities
// and rows — and keeps issuing fresh ids above the restored
// high-water marks.
import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";
import { DatabaseSync } from "node:sqlite";

const cfWorkersStub =
  "data:text/javascript," +
  encodeURIComponent("export class DurableObject { constructor(ctx, env) { this.ctx = ctx; this.env = env; } }");
register(
  "data:text/javascript," +
    encodeURIComponent(`
      export async function resolve(specifier, context, nextResolve) {
        if (specifier === "cloudflare:workers") {
          return { url: ${JSON.stringify(cfWorkersStub)}, shortCircuit: true };
        }
        return nextResolve(specifier, context);
      }
    `),
  import.meta.url,
);

const { default: worker, MessageStore } = await import("../src/index.js");
const { importBridgeState } = await import("../src/backup.js");

const OWNER = "o".repeat(40);
const DREW = "d".repeat(40);
const ARCHER = "a".repeat(40);
const BASE = "https://bridge.example";
const DRIVE_ENV = { GOOGLE_CLIENT_ID: "cid", GOOGLE_CLIENT_SECRET: "cs", GOOGLE_REFRESH_TOKEN: "rt" };

function sqlite() {
  const db = new DatabaseSync(":memory:");
  return {
    exec(q, ...args) {
      const out = db.prepare(q).all(...args);
      return { toArray: () => out, one: () => out[0] };
    },
  };
}

/** The backup Drive's API shape, in memory: files keyed by id,
 *  holding the exact payload bytes (the multipart envelope is
 *  unwrapped on create, like Drive itself stores the media part). */
function fakeDrive() {
  const folders = new Map([["root", { name: "root", parent: null }]]);
  const files = new Map(); // id -> {name, parent, body}
  let seq = 0;

  const nameOf = (q) => q.match(/name = '((?:[^'\\]|\\.)*)'/)?.[1]?.replace(/\\'/g, "'");
  const parentOf = (q) => q.match(/'([^']+)' in parents/)?.[1];
  const bodyOf = (name) => [...files.values()].find((f) => f.name === name)?.body;

  async function fetch(url, init = {}) {
    const u = new URL(url);
    const method = init.method ?? "GET";
    const json = (obj, status = 200) =>
      new Response(JSON.stringify(obj), { status, headers: { "content-type": "application/json" } });

    if (u.hostname === "oauth2.googleapis.com") {
      assert.equal(method, "POST");
      return json({ access_token: "at-1" });
    }
    if (u.pathname === "/drive/v3/files" && method === "GET") {
      const q = u.searchParams.get("q") ?? "";
      const name = nameOf(q);
      const parent = parentOf(q);
      const isFolder = q.includes("application/vnd.google-apps.folder");
      const pool = isFolder ? folders : files;
      const hits = [...pool.entries()]
        .filter(([, v]) => v.name === name && v.parent === parent)
        .map(([id, v]) => ({ id, name: v.name }));
      return json({ files: hits });
    }
    if (u.pathname === "/drive/v3/files" && method === "POST") {
      const meta = JSON.parse(init.body);
      const id = `id-${++seq}`;
      if (meta.mimeType === "application/vnd.google-apps.folder") {
        folders.set(id, { name: meta.name, parent: meta.parents[0] });
      } else {
        files.set(id, { name: meta.name, parent: meta.parents[0], body: init.body });
      }
      return json({ id });
    }
    if (u.pathname === "/upload/drive/v3/files" && method === "POST") {
      const raw = String(init.body);
      const meta = JSON.parse(raw.split("\r\n\r\n")[1].split("\r\n--")[0]);
      const media = raw.split("\r\n\r\n")[2].split("\r\n--")[0];
      const id = `id-${++seq}`;
      files.set(id, { name: meta.name, parent: meta.parents[0], body: media });
      return json({ id });
    }
    const patch = u.pathname.match(/^\/upload\/drive\/v3\/files\/(.+)$/);
    if (patch && method === "PATCH") {
      const f = files.get(patch[1]);
      assert.ok(f, `PATCH for unknown file ${patch[1]}`);
      f.body = String(init.body);
      return json({ id: patch[1] });
    }
    const download = u.pathname.match(/^\/drive\/v3\/files\/(.+)$/);
    if (download && method === "GET" && u.searchParams.get("alt") === "media") {
      const f = files.get(download[1]);
      return f ? new Response(f.body, { status: 200 }) : json({ error: "not found" }, 404);
    }
    throw new Error(`fake Drive: unhandled ${method} ${url}`);
  }
  return { fetch, folders, files, bodyOf, has: (name) => bodyOf(name) !== undefined };
}

const realFetch = globalThis.fetch;

function harness(drive) {
  const object = new MessageStore({ storage: { sql: sqlite() }, waitUntil: () => {} }, {});
  const env = {
    ACCESS_TOKEN: OWNER,
    MESSAGES: { idFromName: (name) => name, get: () => object },
    ...(drive ? DRIVE_ENV : {}),
  };
  // The backup path reaches Drive through the global fetch; point it
  // at this harness's fake (or back at the real one when unbound).
  globalThis.fetch = drive ? drive.fetch : realFetch;
  const ctx = { waitUntil: () => {} };
  const call = (path, init) => worker.fetch(new Request(BASE + path, init), env, ctx);
  const bearer = (token) => ({ authorization: `Bearer ${token}`, "content-type": "application/json" });
  return { object, env, ctx, call, bearer };
}

async function seed(h) {
  const reg = (identity, token) =>
    h.call("/notes/register", { method: "POST", headers: h.bearer(OWNER), body: JSON.stringify({ identity, token }) });
  assert.equal((await reg("user/drew", DREW)).status, 201);
  assert.equal((await reg("muse/archer", ARCHER)).status, 201);
  const note = await h.call("/notes/send", {
    method: "POST",
    headers: h.bearer(DREW),
    body: JSON.stringify({ to: "muse/archer", note: "back me up" }),
  });
  assert.equal(note.status, 201);
  const msg = await h.call(`/api/${OWNER}/messages`, {
    method: "POST",
    headers: h.bearer(OWNER),
    body: JSON.stringify({ body: "hello bridge", to: "claude" }),
  });
  assert.equal(msg.status, 201);
}

test("export/import restores the whole store into a fresh namespace", async () => {
  const drive = fakeDrive();
  const a = harness(drive);
  await seed(a);

  const exported = await a.call(`/api/${OWNER}/backup-export`, { method: "POST", headers: a.bearer(OWNER) });
  assert.equal(exported.status, 201);
  const summary = await exported.json();
  assert.ok(summary.rows > 0, "export carries rows");
  assert.equal(summary.tables.messages, 1);
  assert.ok(drive.has("latest.json"), "latest export landed in the backup Drive");

  const latest = await (await a.call(`/api/${OWNER}/backup-latest`, { headers: a.bearer(OWNER) })).json();
  assert.equal(latest.exported_at, summary.exported_at);
  assert.equal(latest.rows, summary.rows);

  // The scratch namespace: a fresh DO behind the same Drive.
  const b = harness(drive);
  assert.equal(b.object.stats("all").total, 0);
  const imported = await b.call(`/api/${OWNER}/backup-import`, {
    method: "POST",
    headers: b.bearer(OWNER),
    body: JSON.stringify({}),
  });
  assert.equal(imported.status, 200);
  assert.equal((await imported.json()).imported.messages, 1);

  // The restored namespace reads back the source's state.
  assert.deepEqual(b.object.stats("all"), a.object.stats("all"));
  assert.deepEqual(await b.object.noteIdentities(), await a.object.noteIdentities());
  const inbox = await (await b.call("/notes/inbox", { headers: b.bearer(ARCHER) })).json();
  assert.deepEqual(
    inbox.notes.map((n) => n.note),
    ["back me up"],
  );

  // Ids continue above the restored high-water marks, never reused.
  const before = b.object.stats("all").last_id;
  const added = b.object.add({ body: "after restore", sender: "test", direction: "inbound", source: "api", channel: "claude", kind: "message" });
  assert.ok(added.id > before, `new id ${added.id} above restored last_id ${before}`);
});

test("the scheduled handler writes the daily export", async () => {
  const drive = fakeDrive();
  const a = harness(drive);
  await seed(a);
  let pending;
  const ctx = {
    waitUntil: (p) => {
      pending = p;
    },
  };
  await worker.scheduled({}, a.env, ctx);
  await pending;
  assert.ok(drive.has("latest.json"), "cron run landed the latest export in the backup Drive");
});

test("backup routes fail closed without the Drive grant, and stay owner-only", async () => {
  const unbound = harness(null);
  const res = await unbound.call(`/api/${OWNER}/backup-export`, { method: "POST", headers: unbound.bearer(OWNER) });
  assert.equal(res.status, 503);

  const drive = fakeDrive();
  const a = harness(drive);
  const wrong = await a.call(`/api/${"x".repeat(40)}/backup-latest`, { headers: a.bearer(OWNER) });
  assert.equal(wrong.status, 404);
});

test("import refuses a payload naming a table the store does not have", () => {
  const sql = sqlite();
  new MessageStore({ storage: { sql }, waitUntil: () => {} }, {});
  assert.throws(
    () =>
      importBridgeState(sql, {
        format: "message-bridge-backup/1",
        exported_at: new Date().toISOString(),
        tables: [{ name: "no_such_table", columns: ["x"], rows: [[1]] }],
        sequence: [],
      }),
    /does not have/,
  );
});

test("import refuses a payload that omits a table, before touching the store", async () => {
  const drive = fakeDrive();
  const a = harness(drive);
  await seed(a);
  await a.call(`/api/${OWNER}/backup-export`, { method: "POST", headers: a.bearer(OWNER) });
  const payload = JSON.parse(drive.bodyOf("latest.json"));
  payload.tables = payload.tables.filter((t) => t.name !== "messages");
  assert.ok(payload.tables.length > 0, "payload still carries other tables");

  const b = harness(fakeDrive());
  await seed(b);
  const before = b.object.stats("all");
  assert.throws(() => importBridgeState(b.object.ctx.storage.sql, payload), /omits table messages/);
  assert.deepEqual(b.object.stats("all"), before);
});

test("import refuses column mismatches and short rows", async () => {
  const drive = fakeDrive();
  const a = harness(drive);
  await seed(a);
  await a.call(`/api/${OWNER}/backup-export`, { method: "POST", headers: a.bearer(OWNER) });
  const body = drive.bodyOf("latest.json");

  const freshSql = () => {
    const sql = sqlite();
    new MessageStore({ storage: { sql }, waitUntil: () => {} }, {});
    return sql;
  };
  const badCols = JSON.parse(body);
  badCols.tables.find((t) => t.name === "messages").columns[0] = "nope";
  assert.throws(() => importBridgeState(freshSql(), badCols), /do not match/);

  const badRow = JSON.parse(body);
  const msg = badRow.tables.find((t) => t.name === "messages");
  msg.rows = [msg.rows[0].slice(1)];
  assert.throws(() => importBridgeState(freshSql(), badRow), /not an array of/);
});

test("a mid-import failure rolls the store back to its prior state", async () => {
  const drive = fakeDrive();
  const a = harness(drive);
  await seed(a);
  await a.call(`/api/${OWNER}/backup-export`, { method: "POST", headers: a.bearer(OWNER) });
  const payload = JSON.parse(drive.bodyOf("latest.json"));
  const msg = payload.tables.find((t) => t.name === "messages");
  msg.rows.push(msg.rows[0]); // duplicate primary key: fails after the deletes have run

  const b = harness(fakeDrive());
  await seed(b);
  const beforeStats = b.object.stats("all");
  const beforeIdentities = await b.object.noteIdentities();
  assert.throws(() => importBridgeState(b.object.ctx.storage.sql, payload));
  assert.deepEqual(b.object.stats("all"), beforeStats);
  assert.deepEqual(await b.object.noteIdentities(), beforeIdentities);
});
