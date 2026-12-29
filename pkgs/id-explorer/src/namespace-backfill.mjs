// Internal maintenance on the catalog's PublisherAccounts instance only.
// Neither pass takes a candidate ID or a cursor from a request.
import { resolveGraphShard } from "./graph.mjs";
import { MAX_BINDINGS } from "./graph-names.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { publishPrimary, readPrimaryHome, verifyPrimaryRecord } from "./namespace-registry.mjs";

// Only successful sign-ins, direct links between proven principals and
// tokens issued to direct sign-ins establish an account. Never enumerate
// invitations, profile subjects, save credentials or graph object actors.
const inventory = {
  passkeys: "publisher AS actor",
  google_signins: "publisher AS actor",
  id_links: `owner AS actor, peer,
    EXISTS(SELECT 1 FROM id_links r WHERE r.owner=s.peer AND r.peer=s.owner) AS reciprocal`,
  publisher_tokens: "actor",
  web_sessions: "CASE WHEN expires>? THEN publisher END AS actor",
};

function sources(sql) {
  return Object.keys(inventory).filter(source => source !== "publisher_tokens" ||
    sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='publisher_tokens'").length);
}

function evidenceRows(sql, source, limit, now, page) {
  const args = source === "web_sessions" ? [now] : [];
  const bounds = page ? [page.cursor, page.ceiling] : [0];
  return sql(`SELECT s.rowid AS position,${inventory[source]} FROM ${source} s
    WHERE s.rowid>? ${page ? "AND s.rowid<=?" : ""} ORDER BY s.rowid LIMIT ?`, ...args, ...bounds, limit);
}

function eligible(source, { actor, peer, reciprocal }) {
  return validPersonID(actor) && (source !== "id_links" || (reciprocal && actor !== peer && validPersonID(peer)));
}

// Private point-in-time check. Read a bounded prefix of each source and
// capture the corresponding immutable records before the first crypto await.
export async function inventoryPrimaryNamespaces({ sql }, limit = 16) {
  if (!Number.isSafeInteger(limit) || limit < 1 || limit > 32) throw new RangeError("Invalid inventory limit");
  const home = readPrimaryHome(sql), now = Date.now(), actors = new Set();
  const counts = { complete: true, homeAvailable: !!home, scanned: 0, eligibleRows: 0,
    uniqueAccounts: 0 };
  for (const source of sources(sql)) {
    const rows = evidenceRows(sql, source, limit + 1, now);
    if (rows.length > limit) {
      counts.complete = false;
      rows.pop();
    }
    counts.scanned += rows.length;
    for (const row of rows) {
      if (!eligible(source, row)) continue;
      counts.eligibleRows++;
      actors.add(row.actor);
    }
  }
  counts.uniqueAccounts = actors.size;
  return { ...counts, ...await receiptCounts(sql, home, actors) };
}

async function receiptCounts(sql, home, actors) {
  const counts = { verified: 0, missing: 0, invalid: 0, unverified: 0 };
  const records = [...actors].map(actor => [actor,
    sql("SELECT id,genesis,claim_id,claim FROM primary_namespaces WHERE actor=?", actor)[0]]);
  for (const [actor, record] of records) {
    if (!record) counts.missing++;
    else if (!home) counts.unverified++;
    else {
      try {
        await verifyPrimaryRecord(actor, record, home);
        counts.verified++;
      } catch { counts.invalid++; }
    }
  }
  if (readPrimaryHome(sql) !== home) throw new Error("Namespace home changed during inventory");
  return counts;
}

// A bounded inspection can miss older evidence beyond its prefix. Walk
// fixed rowid ranges on a private, quiescent catalog for a full check.
// Report occurrences, never a sum of per-page distinct account counts.
export async function* scanPrimaryEvidence({ sql }, limit = 16) {
  if (!Number.isSafeInteger(limit) || limit < 1 || limit > 32) throw new RangeError("Invalid inventory limit");
  const home = readPrimaryHome(sql), now = Date.now();
  const pages = sources(sql).map(source => ({ source, cursor: 0,
    ceiling: sql(`SELECT coalesce(max(rowid),0) AS last FROM ${source}`)[0].last }))
    .filter(page => page.ceiling > 0);
  const counts = { complete: false, homeAvailable: !!home, scanned: 0, eligibleRows: 0,
    verifiedRows: 0, missingRows: 0, invalidRows: 0, unverifiedRows: 0 };
  do {
    if (readPrimaryHome(sql) !== home) throw new Error("Namespace home changed during inventory");
    const page = pages[0];
    if (page) {
      const rows = evidenceRows(sql, page.source, limit, now, page);
      const actors = rows.filter(row => eligible(page.source, row)).map(row => row.actor);
      const tally = await receiptCounts(sql, home, actors);
      counts.scanned += rows.length;
      counts.eligibleRows += actors.length;
      counts.verifiedRows += tally.verified;
      counts.missingRows += tally.missing;
      counts.invalidRows += tally.invalid;
      counts.unverifiedRows += tally.unverified;
      if (rows.length < limit || rows.at(-1).position === page.ceiling) pages.shift();
      else page.cursor = rows.at(-1).position;
    }
    counts.complete = !pages.length;
    yield { ...counts };
  } while (pages.length);
}

function enrolledHome(accounts) {
  if (!accounts.sql("SELECT 1 FROM namespace_signer WHERE slot=1").length)
    throw new Error("Primary backfill requires the existing namespace signer");
  return accounts.namespaces;
}

export async function backfillPrimaryNamespaces(accounts, limit = 16) {
  if (!Number.isSafeInteger(limit) || limit < 1 || limit > 32) throw new RangeError("Invalid backfill limit");
  const { sql } = accounts;
  sql(`CREATE TABLE IF NOT EXISTS primary_backfill(
    source TEXT PRIMARY KEY, cursor INTEGER NOT NULL, ceiling INTEGER NOT NULL)`);
  // Freeze the upper bound once per source. New sign-ins enroll themselves.
  // Publisher tokens are optional on stores predating catalog initialization.
  for (const source of sources(sql)) {
    if (sql("SELECT 1 FROM primary_backfill WHERE source=?", source).length) continue;
    sql(`INSERT INTO primary_backfill SELECT ?,0,coalesce(max(rowid),0) FROM ${source}`, source);
  }
  const pending = () => sql("SELECT * FROM primary_backfill WHERE cursor<ceiling ORDER BY source LIMIT 1")[0];
  const page = pending();
  if (!page) return { scanned: 0, done: true };
  const { source, ceiling } = page;
  if (!Object.hasOwn(inventory, source)) throw new Error("Unknown primary backfill source");
  const rows = evidenceRows(sql, source, limit, Date.now(), page);
  const actors = new Set(rows.filter(row => eligible(source, row)).map(row => row.actor));
  for (const actor of actors) await enrolledHome(accounts).primary(actor);
  // A failed page replays existing immutable receipts. A slower concurrent
  // pass cannot rewind a newer checkpoint after the signing awaits.
  const next = rows.length < limit ? ceiling : rows.at(-1).position;
  sql("UPDATE primary_backfill SET cursor=? WHERE source=? AND cursor<?", next, source, next);
  return { scanned: rows.length, done: !pending() };
}

// Pre-registry public binds checked the signed-in owner against the full
// spelling. Only those rows on the authoritative names shard may cause a
// public projection. The indexed range shrinks as each atomic batch commits,
// so even a lost response needs no cross-store checkpoint.
export async function backfillLegacyPrimary(accounts, env) {
  const { db } = resolveGraphShard(env, "names", { write: true });
  const first = () => db.prepare(`SELECT namespace FROM graph_names
    WHERE namespace>='u-' AND namespace<'u.' ORDER BY namespace LIMIT 1`).first();
  const row = await first();
  if (!row) return { done: true };
  const actor = row.namespace;
  if (!validPersonID(actor)) throw new Error("Invalid legacy primary owner");
  if (await db.prepare("SELECT 1 FROM graph_names WHERE namespace=? LIMIT 1 OFFSET ?")
    .bind(actor, MAX_BINDINGS).first()) throw new Error("Legacy primary exceeds binding limit");
  const check = (ok, message) => { if (!ok) throw new Error(message); };
  await publishPrimary(db, enrolledHome(accounts), actor, actor, check);
  const next = await first();
  if (next?.namespace === actor) throw new Error("Incomplete legacy primary projection");
  return { done: !next };
}

// Private maintenance only. Recheck retained enrollment evidence and every
// immutable primary, including legacy owners with no surviving login. Only
// the trusted catalog supplies the checkpoint, never a request. Keep no IDs
// or counts of principals in it. The caller commits it with the tick clock.
export async function checkPrimaryPage({ sql }, saved) {
  const home = readPrimaryHome(sql);
  if (!home || (saved && saved.home !== home)) throw Error("Namespace home changed during verification");
  const state = saved ? structuredClone(saved) : {
    home, at: Date.now(), pages: [...sources(sql), "primary_namespaces"].map(source => ({
      source, cursor: 0, ceiling: sql(`SELECT coalesce(max(rowid),0) AS last FROM ${source}`)[0].last,
    })).filter(page => page.ceiling > 0),
  };
  const page = state.pages[0];
  if (!page) return state;
  const { source, cursor, ceiling } = page;
  const registry = source === "primary_namespaces";
  if (!registry && !Object.hasOwn(inventory, source)) throw Error("Invalid verification source");
  const rows = registry
    ? sql("SELECT rowid AS position,actor FROM primary_namespaces WHERE rowid>? AND rowid<=? ORDER BY rowid LIMIT 16",
      cursor, ceiling)
    : evidenceRows(sql, source, 16, state.at, page);
  const actors = new Set(rows.filter(row => registry || eligible(source, row)).map(row => row.actor));
  const tally = await receiptCounts(sql, home, actors);
  if (tally.verified !== actors.size) throw Error("Incomplete primary enrollment");
  if (rows.length < 16 || rows.at(-1).position === ceiling) state.pages.shift();
  else page.cursor = rows.at(-1).position;
  return state;
}
