// Internal maintenance on the catalog's PublisherAccounts instance only.
// Neither pass takes a candidate ID or a cursor from a request.
import { resolveGraphShard } from "./graph.mjs";
import { MAX_BINDINGS } from "./graph-names.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { publishPrimary } from "./namespace-registry.mjs";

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
  for (const source of Object.keys(inventory)) {
    if (sql("SELECT 1 FROM primary_backfill WHERE source=?", source).length) continue;
    if (source === "publisher_tokens" &&
        !sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='publisher_tokens'").length) continue;
    sql(`INSERT INTO primary_backfill SELECT ?,0,coalesce(max(rowid),0) FROM ${source}`, source);
  }
  const pending = () => sql("SELECT * FROM primary_backfill WHERE cursor<ceiling ORDER BY source LIMIT 1")[0];
  const page = pending();
  if (!page) return { scanned: 0, done: true };
  const { source, cursor, ceiling } = page;
  if (!Object.hasOwn(inventory, source)) throw new Error("Unknown primary backfill source");
  const args = source === "web_sessions" ? [Date.now()] : [];
  const rows = sql(`SELECT s.rowid AS position,${inventory[source]} FROM ${source} s
    WHERE s.rowid>? AND s.rowid<=? ORDER BY s.rowid LIMIT ?`, ...args, cursor, ceiling, limit);
  const actors = new Set();
  for (const { actor, peer, reciprocal } of rows) {
    if (!validPersonID(actor)) continue;
    if (source === "id_links" && (!reciprocal || actor === peer || !validPersonID(peer))) continue;
    actors.add(actor);
  }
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
