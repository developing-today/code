// Drive target of the state backup (the only leg since the R2 leg
// was removed on 2026-12-24): runDriveBackup, latestBackup and
// readBackup against a fake Drive API. Oracle: after a run, the fake
// Drive holds exactly the stamped export and latest.json — with the
// run's body — inside "R2 Migration (2026-12-21)" /
// "message-bridge-backup" / "exports"; a second run creates no new
// folders or files, it updates latest.json in place; and the read
// path returns the same payload the write path landed.
import assert from "node:assert/strict";
import { test } from "node:test";

const { driveConfigured, latestBackup, readBackup, runDriveBackup, DRIVE_BACKUP_FOLDER } = await import("../src/backup.js");

const ENV = { GOOGLE_CLIENT_ID: "cid", GOOGLE_CLIENT_SECRET: "cs", GOOGLE_REFRESH_TOKEN: "rt" };

function fakeDrive() {
  const folders = new Map(); // id -> {name, parent}
  const files = new Map(); // id -> {name, parent, body}
  let seq = 0;
  const calls = [];
  folders.set("root", { name: "root", parent: null });

  const nameOf = (q) => q.match(/name = '((?:[^'\\]|\\.)*)'/)?.[1]?.replace(/\\'/g, "'");
  const parentOf = (q) => q.match(/'([^']+)' in parents/)?.[1];

  async function fetch(url, init = {}) {
    const u = new URL(url);
    const method = init.method ?? "GET";
    calls.push(`${method} ${u.hostname}${u.pathname}`);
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
      return json({ id: f.id ?? patch[1] });
    }
    const download = u.pathname.match(/^\/drive\/v3\/files\/(.+)$/);
    if (download && method === "GET" && u.searchParams.get("alt") === "media") {
      const f = files.get(download[1]);
      return f ? new Response(f.body, { status: 200 }) : json({ error: "not found" }, 404);
    }
    throw new Error(`fake Drive: unhandled ${method} ${url}`);
  }
  return { fetch, folders, files, calls };
}

test("driveConfigured requires the full grant trio", () => {
  assert.equal(driveConfigured(ENV), true);
  assert.equal(driveConfigured({ GOOGLE_CLIENT_ID: "x" }), false);
  assert.equal(driveConfigured({}), false);
  assert.equal(driveConfigured(undefined), false);
});

test("a Drive backup lands both exports in the migration folder; a rerun updates in place", async () => {
  const drive = new fakeDrive();
  const realFetch = globalThis.fetch;
  globalThis.fetch = drive.fetch;
  try {
    const body1 = JSON.stringify({ format: "message-bridge-backup/1", n: 1 });
    const out = await runDriveBackup(ENV, "exports/2026-12-24T08-17-00-000Z.json", body1);
    assert.equal(out.folder, DRIVE_BACKUP_FOLDER.join("/"));

    // Folder chain: root -> R2 Migration (2026-12-21) -> message-bridge-backup -> exports
    const names = [...drive.folders.values()].map((f) => f.name);
    assert.deepEqual(names.sort(), ["R2 Migration (2026-12-21)", "exports", "message-bridge-backup", "root"].sort());
    assert.equal(drive.files.size, 2);
    const fileNames = [...drive.files.values()].map((f) => f.name).sort();
    assert.deepEqual(fileNames, ["2026-12-24T08-17-00-000Z.json", "latest.json"]);
    for (const f of drive.files.values()) assert.ok(f.body.includes('"n":1'), "file carries the run body");

    const body2 = JSON.stringify({ format: "message-bridge-backup/1", n: 2 });
    await runDriveBackup(ENV, "exports/2026-12-25T08-17-00-000Z.json", body2);
    // Second run: one new stamped file, latest.json replaced in place,
    // no new folders.
    assert.equal(drive.folders.size, 4);
    assert.equal(drive.files.size, 3);
    const latest = [...drive.files.values()].find((f) => f.name === "latest.json");
    assert.ok(latest.body.includes('"n":2'), "latest.json carries the newest body");
  } finally {
    globalThis.fetch = realFetch;
  }
});

test("the read path returns what the write path landed", async () => {
  const drive = new fakeDrive();
  const realFetch = globalThis.fetch;
  globalThis.fetch = drive.fetch;
  try {
    assert.equal(await latestBackup(ENV), null, "no exports yet: latest is null");

    const payload = {
      format: "message-bridge-backup/1",
      exported_at: "2026-12-24T08:17:00.000Z",
      tables: [{ name: "messages", columns: ["id"], rows: [[1], [2]] }],
      sequence: [],
    };
    const body = JSON.stringify(payload);
    await runDriveBackup(ENV, "exports/2026-12-24T08-17-00-000Z.json", body);

    const latest = await latestBackup(ENV);
    assert.equal(latest.exported_at, payload.exported_at);
    assert.equal(latest.rows, 2);
    assert.equal(latest.tables, 1);
    assert.equal(latest.bytes, body.length);

    assert.deepEqual(await readBackup(ENV), payload, "default read is the latest export");
    assert.deepEqual(await readBackup(ENV, "exports/2026-12-24T08-17-00-000Z.json"), payload, "stamped read by key");
    await assert.rejects(readBackup(ENV, "exports/2020-01-01T00-00-00-000Z.json"), /no export at/);
    await assert.rejects(readBackup({}), /not configured/);
  } finally {
    globalThis.fetch = realFetch;
  }
});
