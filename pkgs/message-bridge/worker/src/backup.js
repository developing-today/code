// Bridge state backup (#14951, CF-11 of the #14866 Cloudflare-first
// programme): the MessageStore Durable Object holds every message,
// credential hash, enroll token, note and OAuth record the bridge
// knows, and until now it had no export at all — the state existed in
// exactly one place with no way out. This module is the backup story:
//
//   - exportBridgeState(sql): a portable JSON dump of every table in
//     the DO's SQLite store — column order from PRAGMA, rows verbatim,
//     plus the AUTOINCREMENT high-water marks from sqlite_sequence, so
//     a restore never reissues an id.
//   - importBridgeState(sql, payload): the restore. Every exported
//     table is emptied and refilled row for row, then the sequence
//     marks are put back. The full shape is validated before any
//     mutation — the payload must carry every table the store has,
//     with exactly the store's columns and full-width rows — and a
//     mid-restore failure rolls back to the pre-restore snapshot,
//     so an import never reports success over a mixed or half
//     emptied store (schema drift is a stop, not a partial copy).
//   - runBackup(env, store): the scheduled and manual path — dump the
//     store and land it in the dedicated backup Drive (the 0x111dev
//     grant, held as the GOOGLE_* Worker secrets) under
//     "R2 Migration (2026-12-21)" / "message-bridge-backup" /
//     "exports", as <stamp>.json with latest.json beside it. The
//     backup originally landed in the BRIDGE_BACKUP R2 bucket
//     (message-bridge-backup); the Drive leg dual-wrote alongside it
//     during R2 → Drive migration phase 2, a scheduled Drive cycle
//     was verified on 2026-12-24, and the R2 leg was removed the
//     same day — Drive is the only backup target now, and a run
//     without the grant configured fails closed.
//
// The restore drill (recorded on #14951): deploy this same Worker as
// a scratch namespace carrying the same GOOGLE_* secrets, POST
// /api/<token>/backup-import there, and read the state back through
// its own API — the production namespace is never written to.

export const BACKUP_FORMAT = "message-bridge-backup/1";
export const LATEST_KEY = "exports/latest.json";

const stampOf = (iso) => iso.replace(/[:.]/g, "-");
export const exportKeyOf = (iso) => `exports/${stampOf(iso)}.json`;

function tableNames(sql) {
  return sql
    .exec("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
    .toArray()
    .map((r) => r.name);
}

function columnsOf(sql, table) {
  return sql
    .exec(`PRAGMA table_info("${table}")`)
    .toArray()
    .sort((a, b) => a.cid - b.cid)
    .map((c) => c.name);
}

/** Dump every table in the store. Throws on a value JSON cannot carry
 *  faithfully (a blob): a backup that silently mangles a column is
 *  worse than no backup. */
export function exportBridgeState(sql, now = new Date()) {
  const tables = tableNames(sql).map((name) => {
    const columns = columnsOf(sql, name);
    const rows = sql
      .exec(`SELECT * FROM "${name}"`)
      .toArray()
      .map((row) =>
        columns.map((c) => {
          const v = row[c] ?? null;
          if (v !== null && typeof v === "object") {
            throw new Error(`backup: table ${name} column ${c} holds a non-JSON value; refusing to export`);
          }
          return v;
        }),
      );
    return { name, columns, rows };
  });
  let sequence = [];
  if (tableNames(sql).length && sql.exec("SELECT name FROM sqlite_master WHERE name = 'sqlite_sequence'").toArray().length) {
    sequence = sql.exec("SELECT name, seq FROM sqlite_sequence ORDER BY name").toArray();
  }
  return { format: BACKUP_FORMAT, exported_at: now.toISOString(), tables, sequence };
}

export function summarizeBackup(payload) {
  const perTable = {};
  let rows = 0;
  for (const t of payload?.tables ?? []) {
    perTable[t.name] = t.rows.length;
    rows += t.rows.length;
  }
  return { tables: perTable, table_count: Object.keys(perTable).length, rows };
}

/** Restore a dump produced by exportBridgeState. Returns per-table
 *  row counts as imported. */
/** Snapshot the store's current rows + sequence marks in payload
 *  shape, so a failed restore can put them back. */
function snapshotState(sql, names) {
  const tables = names.map((name) => {
    const columns = columnsOf(sql, name);
    const rows = sql
      .exec(`SELECT * FROM "${name}"`)
      .toArray()
      .map((row) => columns.map((c) => row[c] ?? null));
    return { name, columns, rows };
  });
  let sequence = [];
  if (names.length && sql.exec("SELECT name FROM sqlite_master WHERE name = 'sqlite_sequence'").toArray().length) {
    sequence = sql.exec("SELECT name, seq FROM sqlite_sequence ORDER BY name").toArray();
  }
  return { tables, sequence };
}

function applyState(sql, state) {
  // Empty everything first, so a unique key in one table can never
  // collide with a not-yet-refilled row in another.
  for (const t of state.tables) sql.exec(`DELETE FROM "${t.name}"`);
  for (const t of state.tables) {
    const cols = t.columns.map((c) => `"${c}"`).join(", ");
    const marks = t.columns.map(() => "?").join(", ");
    for (const row of t.rows) {
      sql.exec(`INSERT INTO "${t.name}" (${cols}) VALUES (${marks})`, ...row);
    }
  }
  if (sql.exec("SELECT name FROM sqlite_master WHERE name = 'sqlite_sequence'").toArray().length) {
    sql.exec("DELETE FROM sqlite_sequence");
    for (const s of state.sequence) {
      sql.exec("INSERT INTO sqlite_sequence (name, seq) VALUES (?, ?)", s.name, s.seq);
    }
  }
}

export function importBridgeState(sql, payload) {
  if (!payload || payload.format !== BACKUP_FORMAT || !Array.isArray(payload.tables)) {
    throw new Error(`backup: not a ${BACKUP_FORMAT} payload`);
  }
  // Validate the COMPLETE shape before any mutation (#14951 review
  // finding, task 27682): the payload must carry every table the
  // store has — no more, no fewer, no duplicates — with exactly the
  // store's columns for each table and every row at full width. A
  // payload that omits a table used to import "successfully" while
  // silently leaving that table's old rows in place: a mixed restore
  // reported as a clean one.
  const names = tableNames(sql);
  const present = new Set(names);
  const seen = new Set();
  for (const t of payload.tables) {
    if (!t || typeof t.name !== "string" || !present.has(t.name)) {
      throw new Error(`backup: payload names table ${t?.name}, which this store does not have; refusing a partial restore`);
    }
    if (seen.has(t.name)) {
      throw new Error(`backup: payload names table ${t.name} twice; refusing a partial restore`);
    }
    seen.add(t.name);
    if (!Array.isArray(t.columns) || !Array.isArray(t.rows)) {
      throw new Error(`backup: table ${t.name} is malformed in the payload`);
    }
    const expected = columnsOf(sql, t.name);
    if (t.columns.length !== expected.length || t.columns.some((c, i) => c !== expected[i])) {
      throw new Error(
        `backup: table ${t.name} columns [${t.columns}] do not match this store's columns [${expected}]; refusing a partial restore`,
      );
    }
    for (const row of t.rows) {
      if (!Array.isArray(row) || row.length !== t.columns.length) {
        throw new Error(`backup: table ${t.name} has a row that is not an array of ${t.columns.length} values; refusing a partial restore`);
      }
    }
  }
  for (const name of names) {
    if (!seen.has(name)) {
      throw new Error(`backup: payload omits table ${name}, which this store has; refusing a partial restore`);
    }
  }
  if (payload.sequence !== undefined && !Array.isArray(payload.sequence)) {
    throw new Error(`backup: sequence is malformed in the payload`);
  }
  for (const s of payload.sequence ?? []) {
    if (!s || typeof s.name !== "string" || !present.has(s.name) || !Number.isInteger(s.seq) || s.seq < 0) {
      throw new Error(`backup: sequence entry for ${s?.name} is malformed in the payload; refusing a partial restore`);
    }
  }
  // Mutation is rollback-safe: snapshot first, and if any statement
  // fails mid-restore (a constraint the shape checks cannot see),
  // put the snapshot back before rethrowing — never leave a store
  // half emptied behind a failed import.
  const before = snapshotState(sql, names);
  const counts = {};
  try {
    applyState(sql, { tables: payload.tables, sequence: payload.sequence ?? [] });
  } catch (err) {
    try {
      applyState(sql, before);
    } catch (rollbackErr) {
      throw new Error(`backup: restore failed (${err.message}) and rollback failed (${rollbackErr.message}); store state is unknown`);
    }
    throw err;
  }
  for (const t of payload.tables) counts[t.name] = t.rows.length;
  return counts;
}

/** One backup run: dump the store, land it in the backup Drive
 *  under its stamp and as the latest export. Fails closed when the
 *  Drive grant is not configured, and a Drive failure fails the
 *  run — Drive is the only backup target since the R2 leg was
 *  removed (2026-12-24), so there is no second copy to hide behind. */
export async function runBackup(env, store) {
  if (!driveConfigured(env)) throw new Error("backup: Drive backup grant is not configured (GOOGLE_* secrets missing)");
  const payload = await store.backupExport();
  const summary = summarizeBackup(payload);
  const body = JSON.stringify(payload);
  const key = exportKeyOf(payload.exported_at);
  const drive = await runDriveBackup(env, key, body);
  return { key, bytes: body.length, exported_at: payload.exported_at, ...summary, drive };
}

// ---------------------------------------------------------------------
// Drive target: the two export objects, written to the dedicated
// backup Drive (the 0x111dev grant, held as the GOOGLE_* Worker
// secrets) under the migration tree the phase-1 copy produced —
// folder "R2 Migration (2026-12-21)" / "message-bridge-backup" /
// "exports", files named exactly like the old R2 keys' basenames.
// Same pattern as the r2-drive-mover Worker: refresh-token exchange
// per run, plain Drive API calls, no state. This was the Drive leg
// of the phase-2 dual-write until the R2 leg was removed on
// 2026-12-24; it is the whole backup now.

export const DRIVE_BACKUP_FOLDER = ["R2 Migration (2026-12-21)", "message-bridge-backup", "exports"];
const DRIVE_API = "https://www.googleapis.com/drive/v3";
const DRIVE_UPLOAD_API = "https://www.googleapis.com/upload/drive/v3";

export function driveConfigured(env) {
  return Boolean(env?.GOOGLE_CLIENT_ID && env?.GOOGLE_CLIENT_SECRET && env?.GOOGLE_REFRESH_TOKEN);
}

async function driveAccessToken(env) {
  const res = await fetch("https://oauth2.googleapis.com/token", {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      client_id: env.GOOGLE_CLIENT_ID,
      client_secret: env.GOOGLE_CLIENT_SECRET,
      refresh_token: env.GOOGLE_REFRESH_TOKEN,
      grant_type: "refresh_token",
    }),
  });
  if (!res.ok) throw new Error(`backup: Drive token exchange failed (${res.status})`);
  const data = await res.json();
  if (!data.access_token) throw new Error("backup: Drive token exchange returned no access token");
  return data.access_token;
}

async function driveJson(token, url, init = {}) {
  const res = await fetch(url, {
    ...init,
    headers: { authorization: `Bearer ${token}`, ...(init.headers ?? {}) },
  });
  if (!res.ok) throw new Error(`backup: Drive API ${init.method ?? "GET"} ${url.split("?")[0]} failed (${res.status})`);
  return res.status === 204 ? null : res.json();
}

const driveList = (token, q) =>
  driveJson(token, `${DRIVE_API}/files?q=${encodeURIComponent(q)}&fields=files(id,name)&supportsAllDrives=true`);

const driveNameEq = (name) => `name = '${name.replace(/'/g, "\\'")}'`;

async function driveFolderId(token, name, parentId) {
  const found = await driveList(
    token,
    `${driveNameEq(name)} and '${parentId}' in parents and mimeType = 'application/vnd.google-apps.folder' and trashed = false`,
  );
  if (found.files?.length) return found.files[0].id;
  const created = await driveJson(token, `${DRIVE_API}/files?fields=id&supportsAllDrives=true`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ name, mimeType: "application/vnd.google-apps.folder", parents: [parentId] }),
  });
  return created.id;
}

async function driveExportsFolderId(token) {
  let parent = "root";
  for (const part of DRIVE_BACKUP_FOLDER) parent = await driveFolderId(token, part, parent);
  return parent;
}

/** Create the file, or replace its content when a namesake exists. */
async function drivePutFile(token, folderId, name, body) {
  const found = await driveList(token, `${driveNameEq(name)} and '${folderId}' in parents and trashed = false`);
  const existing = found.files?.[0];
  if (existing) {
    const res = await fetch(`${DRIVE_UPLOAD_API}/files/${existing.id}?uploadType=media`, {
      method: "PATCH",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body,
    });
    if (!res.ok) throw new Error(`backup: Drive media update for ${name} failed (${res.status})`);
    return existing.id;
  }
  const boundary = "message-bridge-backup";
  const multipart =
    `--${boundary}\r\ncontent-type: application/json; charset=UTF-8\r\n\r\n` +
    `${JSON.stringify({ name, parents: [folderId] })}\r\n` +
    `--${boundary}\r\ncontent-type: application/json\r\n\r\n${body}\r\n--${boundary}--`;
  const created = await driveJson(token, `${DRIVE_UPLOAD_API}/files?uploadType=multipart&fields=id&supportsAllDrives=true`, {
    method: "POST",
    headers: { "content-type": `multipart/related; boundary=${boundary}` },
    body: multipart,
  });
  return created.id;
}

/** The Drive half of one backup run: the stamped export and
 *  latest.json, mirroring the R2 objects of the same run. */
export async function runDriveBackup(env, key, body) {
  const token = await driveAccessToken(env);
  const folderId = await driveExportsFolderId(token);
  const fileName = key.split("/").pop();
  const stamped = await drivePutFile(token, folderId, fileName, body);
  const latest = await drivePutFile(token, folderId, "latest.json", body);
  return { folder: DRIVE_BACKUP_FOLDER.join("/"), files: { [fileName]: stamped, "latest.json": latest } };
}

/** Download one export file's body from the Drive exports folder
 *  by basename, or null when no such file exists. */
async function driveReadFile(env, name) {
  const token = await driveAccessToken(env);
  const folderId = await driveExportsFolderId(token);
  const found = await driveList(token, `${driveNameEq(name)} and '${folderId}' in parents and trashed = false`);
  const file = found.files?.[0];
  if (!file) return null;
  const res = await fetch(`${DRIVE_API}/files/${file.id}?alt=media`, {
    headers: { authorization: `Bearer ${token}` },
  });
  if (!res.ok) throw new Error(`backup: Drive download of ${name} failed (${res.status})`);
  return res.text();
}

/** The latest export's summary, read back from the Drive
 *  latest.json payload itself, or null when none exists (or the
 *  Drive grant is not configured). */
export async function latestBackup(env) {
  if (!driveConfigured(env)) return null;
  const body = await driveReadFile(env, "latest.json");
  if (body === null) return null;
  const payload = JSON.parse(body);
  const summary = summarizeBackup(payload);
  return {
    key: LATEST_KEY,
    exported_at: payload.exported_at ?? null,
    rows: summary.rows,
    tables: summary.table_count,
    bytes: body.length,
  };
}

/** Read one export (default: the latest) from the backup Drive
 *  back into a payload. Keys keep their R2-era shape
 *  (exports/<stamp>.json); only the basename names the Drive file. */
export async function readBackup(env, key = LATEST_KEY) {
  if (!driveConfigured(env)) throw new Error("backup: Drive backup grant is not configured (GOOGLE_* secrets missing)");
  const body = await driveReadFile(env, key.split("/").pop());
  if (body === null) throw new Error(`backup: no export at ${key} in the backup Drive`);
  return JSON.parse(body);
}
