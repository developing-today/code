// Private catalog index. Only committed server activity may call record().
// The host supplies the same pinned Unicode normalizer used for named claims.
import { descriptor, digest } from "../graph/pack.mjs";
import { primaryGenesis, stableId } from "./namespace-registry.mjs";

const utf8 = new TextEncoder();
const graphId = id => typeof id === "string" && stableId.test(id);
const validSkeleton = s => typeof s === "string" && s.length > 0 && s.length <= 2048 &&
  utf8.encode(s).length <= 2048;

function check(ok) {
  if (!ok) throw Object.assign(new Error("Invalid primary namespace activity"), { code: "evidence" });
}

// Enrollment already verified the signature before writing this immutable
// row. Check its home, genesis and claim commitments synchronously without
// creating an account, signing a new receipt or trusting an event timestamp.
function enrollment(row, normalize) {
  const { actor, home, id, claim, claim_id, genesis } = row;
  const root = primaryGenesis(home, actor);
  check(root.id === id && digest(new Uint8Array(genesis)) === root.file.hash);
  const bytes = utf8.encode(claim);
  check(descriptor({ kind: "file", format: "record", label: "id.namespace.provenance/v1",
    sources: [], hash: digest(bytes), size: bytes.length }) === claim_id);
  const { event } = JSON.parse(claim);
  check(event.actor === actor && event.home === home && event.namespace === id &&
    event.raw === actor && event.normalized === actor && event.claimClass === "primary" &&
    Number.isSafeInteger(event.timestamp) && event.timestamp >= 0);
  const name = normalize(actor);
  check(name?.raw === actor && name.normalized === actor && validSkeleton(name.skeleton));
  return { skeleton: name.skeleton, created: event.timestamp };
}

export function primaryActivity(authority, normalize) {
  const { sql, atomic } = authority;
  check(typeof normalize === "function" && typeof atomic === "function" && typeof sql === "function");
  sql(`CREATE TABLE IF NOT EXISTS active_primary_namespaces(
    namespace TEXT PRIMARY KEY NOT NULL REFERENCES primary_namespaces(id),
    skeleton TEXT NOT NULL, created INTEGER NOT NULL)`);
  sql("CREATE INDEX IF NOT EXISTS active_primary_skeleton ON active_primary_namespaces(skeleton,created)");
  sql(`CREATE TABLE IF NOT EXISTS primary_namespace_activity(
    namespace TEXT NOT NULL REFERENCES active_primary_namespaces(namespace),
    source TEXT NOT NULL, PRIMARY KEY(namespace,source))`);

  function record(id, source) {
    check(graphId(id) && graphId(source));
    return atomic(() => {
      if (!sql("SELECT 1 FROM active_primary_namespaces WHERE namespace=?", id).length) {
        const row = sql(`SELECT p.*,s.home FROM primary_namespaces p
          LEFT JOIN namespace_signer s ON s.slot=1 WHERE p.id=?`, id)[0];
        if (!row) return false;
        const { skeleton, created } = enrollment(row, normalize);
        sql("INSERT INTO active_primary_namespaces VALUES(?,?,?)", id, skeleton, created);
      }
      return sql(`INSERT OR IGNORE INTO primary_namespace_activity(namespace,source)
        VALUES(?,?) RETURNING namespace`, id, source).length === 1;
    });
  }

  // Invoked within the caller's claim transaction. Count for each primary
  // separately, even if distinct account IDs happen to share a skeleton.
  function established(skeleton, cutoff, threshold) {
    check(validSkeleton(skeleton) && Number.isSafeInteger(cutoff) &&
      Number.isSafeInteger(threshold) && threshold > 0);
    return sql(`SELECT 1 FROM active_primary_namespaces n
      WHERE n.skeleton=? AND n.created<=? AND
      (SELECT count(*) FROM primary_namespace_activity a WHERE a.namespace=n.namespace)>=?
      LIMIT 1`, skeleton, cutoff, threshold).length === 1;
  }

  return Object.freeze({ record, established });
}
