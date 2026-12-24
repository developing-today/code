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
//     store and land it in the BRIDGE_BACKUP R2 bucket as
//     exports/<stamp>.json, with exports/latest.json beside it and
//     the summary in the object metadata. While the GOOGLE_* secrets
//     are configured, runDriveBackup mirrors both objects into the
//     dedicated backup Drive (R2 → Drive migration phase 2); the R2
//     write stays authoritative until a scheduled Drive cycle has
//     been verified, then the R2 leg comes out.
//
// The restore drill (recorded on #14951): deploy this same Worker as
// a scratch namespace bound to the same bucket, POST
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

/** One backup run: dump the store, land it in R2 under its stamp and
 *  as the latest export. Fails closed when the bucket is unbound. */
export async function runBackup(env, store) {
  if (!env?.BRIDGE_BACKUP) throw new Error("backup: BRIDGE_BACKUP R2 binding is not configured");
  const payload = await store.backupExport();
  const summary = summarizeBackup(payload);
  const body = JSON.stringify(payload);
  const key = exportKeyOf(payload.exported_at);
  const metadata = {
    exported_at: payload.exported_at,
    rows: String(summary.rows),
    tables: String(summary.table_count),
  };
  await env.BRIDGE_BACKUP.put(key, body, { customMetadata: metadata });
  await env.BRIDGE_BACKUP.put(LATEST_KEY, body, { customMetadata: metadata });
  const result = { key, bytes: body.length, exported_at: payload.exported_at, ...summary };
  if (driveConfigured(env)) {
    try {
      result.drive = await runDriveBackup(env, key, body);
    } catch (err) {
      // The Drive leg is additive while it proves itself: report the
      // failure in the run result and the log, never over the R2
      // backup's success.
      result.drive_error = String(err?.message ?? err);
      console.error(`backup: Drive leg failed: ${result.drive_error}`);
    }
  }
  return result;
}

// ---------------------------------------------------------------------
// Drive leg (R2 → Drive migration phase 2): the same two export
// objects, written to the dedicated backup Drive (the 0x111dev grant,
// held as the GOOGLE_* Worker secrets) under the migration tree the
// phase-1 copy produced — folder "R2 Migration (2026-12-21)" /
// "message-bridge-backup" / "exports", files named exactly like the
// R2 keys' basenames. Same pattern as the r2-drive-mover Worker:
// refresh-token exchange per run, plain Drive API calls, no state.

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

/** The latest export's summary from its R2 object metadata, or null. */
export async function latestBackup(env) {
  if (!env?.BRIDGE_BACKUP) return null;
  const head = await env.BRIDGE_BACKUP.head(LATEST_KEY);
  if (!head) return null;
  const md = head.customMetadata ?? {};
  return {
    key: LATEST_KEY,
    exported_at: md.exported_at ?? null,
    rows: md.rows !== undefined ? Number(md.rows) : null,
    tables: md.tables !== undefined ? Number(md.tables) : null,
    bytes: head.size ?? null,
  };
}

/** Read one export object (default: the latest) back into a payload. */
export async function readBackup(env, key = LATEST_KEY) {
  if (!env?.BRIDGE_BACKUP) throw new Error("backup: BRIDGE_BACKUP R2 binding is not configured");
  const obj = await env.BRIDGE_BACKUP.get(key);
  if (!obj) throw new Error(`backup: no export object at ${key}`);
  return JSON.parse(await obj.text());
}
