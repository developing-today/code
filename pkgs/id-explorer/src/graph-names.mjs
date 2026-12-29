// Names in the public graph. A name is a pointer that its owner may move; a
// graph ID is the thing itself. Every binding is kept, so an older version
// stays readable and a caller can always record the exact ID it was given.
//
// `<namespace>/<path>` is owned by the account whose public ID is the
// namespace. The version is optional: up to three numbers, no pre-releases.
import { NAMESPACE_TABLES, publishPrimary, stableId } from "./namespace-registry.mjs";

const PATH = /^[a-z0-9][a-z0-9_.-]{0,63}(?:\/[a-z0-9][a-z0-9_.-]{0,63}){0,7}$/;
const OWNER = /^u-[0-9a-f]{64}$/;
const VERSION = /^(?:0|[1-9]\d{0,8})(?:\.(?:0|[1-9]\d{0,8})){0,2}$/;
// Bounds one account's rows until per-user limits are configurable (#32441).
export const MAX_BINDINGS = 10_000;
// Only the verified checkpoint publisher writes this rank. It sorts above
// every numeric version and cannot be produced by versionRank. Old rows,
// including user-created names resembling ledger paths, stay ordinary.
export const CHECKPOINT_RANK = "ledger-checkpoint";
// Only the private registry publisher may advance this chain. Its rows
// still consume the ordinary namespace allowance.
export const CURRENCY_RANK = "currency-registry";

export const NAME_TABLES = [
  ...NAMESPACE_TABLES,
  `CREATE TABLE IF NOT EXISTS graph_names(
    seq INTEGER PRIMARY KEY, namespace TEXT NOT NULL, path TEXT NOT NULL,
    version TEXT NOT NULL, rank TEXT NOT NULL, target TEXT NOT NULL, created INTEGER NOT NULL)`,
  "CREATE INDEX IF NOT EXISTS graph_names_resolve ON graph_names(namespace,path,rank,seq)",
  "CREATE INDEX IF NOT EXISTS graph_names_target ON graph_names(target,seq)",
  `CREATE INDEX IF NOT EXISTS ordinary_names ON graph_names(namespace) WHERE rank!='${CHECKPOINT_RANK}'`,
  `CREATE UNIQUE INDEX IF NOT EXISTS ledger_name ON graph_names(namespace,path) WHERE rank='${CHECKPOINT_RANK}'`,
  `CREATE INDEX IF NOT EXISTS ledger_name_rate ON graph_names(namespace,substr(path,8,64),created)
    WHERE rank='${CHECKPOINT_RANK}'`,
];

// Fixed-width digits sort as text in version order. An unversioned binding
// sorts below every version, so versions win once a name starts using them.
export function versionRank(version) {
  if (version === "") return "";
  if (typeof version !== "string" || !VERSION.test(version)) return null;
  const parts = version.split(".");
  while (parts.length < 3) parts.push("0");
  return parts.map(part => part.padStart(9, "0")).join(".");
}

export function splitName(name) {
  // Preserve all 445 path characters of a 512-character primary name when
  // callers replace the 66-character spelling with its 87-character ID.
  if (typeof name !== "string" || name.length > 533) return null;
  const cut = name.indexOf("/", name.startsWith("content/") ? "content/".length : 0);
  const namespace = name.slice(0, cut), path = name.slice(cut + 1);
  return cut > 0 && path.length <= 445 && (OWNER.test(namespace) || stableId.test(namespace)) &&
    PATH.test(path) ? { namespace, path } : null;
}

// Project the current spelling at read time. Bindings and reverse indexes
// are keyed by the genesis ID. Rows predating the registry remain readable
// until the owning account projects them on an authenticated write.
const publicRows = `SELECT n.*, s.raw, s.claim_id FROM graph_names n
  LEFT JOIN graph_namespaces s ON s.id=n.namespace
  WHERE (s.visibility IN ('public','unlisted') OR (s.id IS NULL AND n.namespace GLOB 'u-*'))`;
const scope = ` AND n.namespace=CASE WHEN ?1 GLOB 'content/*' THEN ?1
  ELSE coalesce((SELECT id FROM graph_namespaces WHERE normalized=?1),?1) END
  AND n.path=?2`;
const row = r => ({
  name: (r.raw ?? r.namespace) + "/" + r.path, version: r.version || null, target: r.target,
  created: r.created, seq: r.seq,
  ...(r.rank === CHECKPOINT_RANK ? { ledgerCheckpoint: true } : {}),
  ...(r.rank === CURRENCY_RANK ? { currencyRegistry: true } : {}),
  ...(r.claim_id ? { namespaceId: r.namespace, claimId: r.claim_id } : {}),
});

export async function resolveName(db, name, version, { check }) {
  const at = splitName(name);
  check(at, "Expected a name such as u-<id>/art/hero");
  const rank = version == null ? null : versionRank(version);
  check(version == null || (version !== "" && rank !== null), "Expected a version such as 1.4.0");
  const found = await db.prepare(
    `${publicRows}${scope} ${rank == null ? "" : "AND n.rank=?3"}
     ORDER BY n.rank DESC,n.seq DESC LIMIT 1`,
  ).bind(at.namespace, at.path, ...(rank == null ? [] : [rank])).first();
  check(found, "Unknown graph name", 404);
  // Say which rule chose the target. Callers record it next to the exact ID.
  return { ...row(found), via: rank == null ? "newest" : "version" };
}

export async function nameHistory(db, name, limit, before, { check }) {
  const at = splitName(name);
  check(at, "Expected a name such as u-<id>/art/hero");
  const { results } = await db.prepare(
    `${publicRows}${scope} AND n.seq<?3 ORDER BY n.seq DESC LIMIT ?4`,
  ).bind(at.namespace, at.path, before, limit + 1).all();
  return { items: results.slice(0, limit).map(row), next: results.length > limit ? results[limit - 1].seq : null };
}

/** Names that point at `target` now. A name that has moved on is left out. */
export async function namesOf(db, target, limit, before) {
  const { results } = await db.prepare(
    `${publicRows} AND n.target=?1 AND n.seq<?2 AND NOT EXISTS(
       SELECT 1 FROM graph_names m WHERE m.namespace=n.namespace AND m.path=n.path AND
         (m.rank>n.rank OR (m.rank=n.rank AND m.seq>n.seq)))
     ORDER BY n.seq DESC LIMIT ?3`,
  ).bind(target, before, limit + 1).all();
  return { items: results.slice(0, limit).map(row), next: results.length > limit ? results[limit - 1].seq : null };
}

export async function bindName(db, message, actor, created, options) {
  const { check, exists, authority } = options;
  check(message && typeof message === "object" && !Array.isArray(message) &&
    Object.keys(message).every(key => ["name", "target", "version"].includes(key)),
  "Expected a name, a target and an optional version");
  const at = splitName(message.name);
  check(at, "Expected a name such as u-<id>/art/hero");
  check(authority, "Account authority unavailable", 503);
  check(at.namespace === actor || stableId.test(at.namespace), "You can only move names under your own ID", 403);
  const version = message.version ?? "";
  const rank = versionRank(version);
  check(rank !== null, "Expected a version such as 1.4.0");
  // A name must never lead to something this graph cannot serve.
  check(await exists(message.target), "Publish the object before naming it", 404);
  const primary = await publishPrimary(db, authority, actor, at.namespace, check);
  const decorate = result => row({ ...result, raw: actor, claim_id: primary.claimId });
  const current = await db.prepare(
    `SELECT * FROM graph_names WHERE namespace=? AND path=? AND rank IN (?,'${CHECKPOINT_RANK}','${CURRENCY_RANK}')
      ORDER BY rank DESC,seq DESC LIMIT 1`,
  ).bind(primary.id, at.path, rank).first();
  check(current?.rank !== CHECKPOINT_RANK, "This ledger checkpoint is immutable", 409);
  check(current?.rank !== CURRENCY_RANK, "Only the registry can advance this currency name", 409);
  if (current?.target === message.target) return decorate(current);
  const saved = await db.prepare(
    `INSERT INTO graph_names(namespace,path,version,rank,target,created)
     SELECT ?1,?2,?3,?4,?5,?6 WHERE
       (SELECT count(*) FROM graph_names WHERE namespace=?1 AND rank!='${CHECKPOINT_RANK}')<?7
       AND NOT EXISTS(SELECT 1 FROM graph_names WHERE namespace=?1 AND path=?2
         AND rank IN ('${CHECKPOINT_RANK}','${CURRENCY_RANK}'))
     RETURNING *`,
  ).bind(primary.id, at.path, version, rank, message.target, created, MAX_BINDINGS).first();
  check(saved, "This ID has reached its name limit", 409);
  return decorate(saved);
}
