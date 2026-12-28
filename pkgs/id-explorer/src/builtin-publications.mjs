// Trusted publisher host only. The index is a pointer to evidence, never
// an admission, a cache of the program or a public lookup by object ID.
import { isNamedRelease } from "./named-release.mjs";
import { stageClosure, verifyClosure } from "./public-closure.mjs";
import { graphId } from "../graph/read-pull.mjs";

function check(value, reason) {
  if (!value) throw Error(reason);
}

function subject(release, host) {
  check(isNamedRelease(release) && release.route === "first-party" &&
    release.builtIn && release.source && release.bootBytes > 0 && release.current() &&
    graphId(host.store.scope) && host.plan(release).purpose === "publish", "builtin-release");
  return [host.store.scope, release.namespace, release.name];
}

// The host supplies one Durable Object storage instance per authority.
// No asynchronous work runs inside the compare-and-append transaction.
export function builtInPublications(storage) {
  const query = (sql, ...params) => storage.sql.exec(sql, ...params).toArray();
  query(`CREATE TABLE IF NOT EXISTS builtin_publications(
    seq INTEGER PRIMARY KEY, scope TEXT NOT NULL, namespace TEXT NOT NULL, name TEXT NOT NULL,
    binding TEXT NOT NULL, manifest TEXT NOT NULL, evidence TEXT NOT NULL,
    UNIQUE(scope,namespace,name,binding))`);
  query("CREATE INDEX IF NOT EXISTS builtin_latest ON builtin_publications(scope,namespace,name,seq)");
  const select = "SELECT binding,manifest,evidence FROM builtin_publications WHERE scope=? AND namespace=? AND name=?";
  function head(key) {
    return query(select + " ORDER BY seq DESC LIMIT 1", ...key)[0];
  }
  return Object.freeze({
    async promote(release, host, expected) {
      const key = subject(release, host);
      check(expected === null || graphId(expected), "builtin-expected");
      const matches = () => (head(key)?.binding ?? null) === expected;
      check(matches(), "builtin-conflict");
      const proof = await stageClosure(release, host);
      check(proof.purpose === "publish" && proof.current(), "builtin-stale");
      const { binding, manifest } = release;
      return storage.transactionSync(() => {
        check(matches(), "builtin-conflict");
        check(!query(select + " AND binding=?", ...key, binding).length, "builtin-reused");
        query(`INSERT INTO builtin_publications(scope,namespace,name,binding,manifest,evidence)
          VALUES(?,?,?,?,?,?)`, ...key, binding, manifest, proof.id);
        return Object.freeze({ binding, manifest, evidence: proof.id });
      });
    },
    async open(release, host, { pinned = false } = {}) {
      const key = subject(release, host);
      check(typeof pinned === "boolean", "builtin-pin");
      const row = pinned ? query(select + " AND binding=?", ...key, release.binding)[0] : head(key);
      check(row && row.binding === release.binding && row.manifest === release.manifest, "builtin-unknown");
      const proof = await verifyClosure(release, row.evidence, host);
      const current = () => proof.current() && (pinned || head(key)?.binding === row.binding);
      check(proof.purpose === "publish" && current(), "builtin-stale");
      return Object.freeze({ ...row, current, async read(id) {
        check(current(), "builtin-stale");
        const item = await proof.read(id);
        check(current(), "builtin-stale");
        return item;
      } });
    },
  });
}
