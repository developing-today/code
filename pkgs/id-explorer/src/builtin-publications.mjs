// Trusted publisher host only. The index is a pointer to evidence, never
// an admission, a cache of the program or a public lookup by object ID.
import { isNamedRelease, releaseQuery, resolveRelease } from "./named-release.mjs";
import { stageClosure, verifyClosure } from "./public-closure.mjs";
import { sharedAssets } from "./builtin-assets.mjs";
import { versionRank } from "./graph-names.mjs";
import { digest as sha256 } from "./run-evidence.mjs";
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
  const index = Object.freeze({
    // Resolve the last promoted binding even if the namespace already
    // advertises a newer build that has not passed its checks. Current
    // authority, visibility, admission and closure checks still apply.
    async latest({ namespace, name }, host) {
      releaseQuery({ namespace, name });
      const row = head([host.store.scope, namespace, name]);
      check(row, "builtin-unknown");
      const pin = { binding: row.binding, target: row.manifest };
      const assets = host.assets && sharedAssets(host.assets);
      const names = assets ? { ...host.names, publicGraph: assets.graph } : host.names;
      const release = await resolveRelease({ namespace, name, pin }, names);
      try {
        const proof = await index.open(release, host);
        assets?.bind(release, proof);
        return Object.freeze({ release, proof });
      } catch (error) {
        release.disconnect();
        throw error;
      }
    },
    // Trusted release host only. Never take the candidate approval from the
    // player catalog. The host matches the exact selection to its independent
    // review and the completed catalog gate for this source revision.
    async checkStaged(release, host, { revision, entry, bytes, previous }) {
      const key = subject(release, host);
      const { id, service, version, wasmSha256 } = entry;
      check(typeof revision === "string" && /^[a-f0-9]{40}$/.test(revision) &&
        typeof id === "string" && /^[a-z0-9][a-z0-9_-]{0,127}$/.test(id) && service === false &&
        typeof version === "string" && versionRank(version) && versionRank(version) === versionRank(release.version) &&
        (previous === null || graphId(previous)) && typeof host.approveStage === "function",
      "builtin-candidate");
      check(wasmSha256 === release.buildSha256 && bytes instanceof Uint8Array &&
        bytes.byteLength === release.compiledBytes && await sha256(bytes) === wasmSha256, "builtin-artifact");
      const { namespace, name, binding, manifest, artifact, app, publisher, source } = release;
      const selection = Object.freeze({ revision, id, version, wasmSha256, previous, scope: key[0],
        namespace, name, binding, manifest, artifact, app, publisher, source, platform: release.builtIn.platform });
      const approved = () => host.approveStage(selection) === true && release.current() &&
        host.store.scope === key[0];
      check(approved(), "builtin-gate");
      const at = head(key)?.binding ?? null;
      check(at === previous || at === binding, "builtin-conflict");
      return Object.freeze({ selection, approved });
    },
    async promoteStaged(release, host, candidate) {
      const { selection, approved } = await index.checkStaged(release, host, candidate);
      const { binding, manifest, previous } = selection;
      const key = subject(release, host);
      check(approved(), "builtin-gate");
      const guarded = { ...host, current: policy => approved() && host.current(policy) === true };
      // A retry after an uncertain response checks the same retained closure.
      // Never interpret a historical binding as a successful current retry.
      if (head(key)?.binding === binding) {
        const proof = await index.open(release, guarded);
        check(proof.current() && approved(), "builtin-gate");
        return Object.freeze({ binding, manifest, evidence: proof.evidence });
      }
      return index.promote(release, guarded, previous);
    },
    async promote(release, host, expected) {
      const key = subject(release, host);
      check(expected === null || graphId(expected), "builtin-expected");
      const matches = () => (head(key)?.binding ?? null) === expected;
      check(matches(), "builtin-conflict");
      const proof = await stageClosure(release, host);
      const { binding, manifest } = release;
      // current() resolves authority in its own transaction. Check immediately
      // before the synchronous append, with no await or nested transaction.
      check(proof.purpose === "publish" && proof.current() && host.store.scope === key[0], "builtin-stale");
      return storage.transactionSync(() => {
        check(matches(), "builtin-conflict");
        check(!query(select + " AND binding=?", ...key, binding).length, "builtin-reused");
        query(`INSERT INTO builtin_publications(scope,namespace,name,binding,manifest,evidence)
          VALUES(?,?,?,?,?,?)`, ...key, binding, manifest, proof.id);
        return Object.freeze({ binding, manifest, evidence: proof.id });
      });
    },
    // Only the release host can opt individual dependencies into storage.
    // An existing build-only permission never extends to the full closure.
    async storageResolver(release, host, allow, { dependencies = [] } = {}) {
      check(typeof allow === "function" && Array.isArray(dependencies) && dependencies.length <= 256,
        "builtin-authority");
      const { namespace, binding, artifact } = release;
      const approved = [artifact, ...dependencies];
      check(approved.every(graphId) && new Set(approved).size === approved.length, "builtin-dependency");
      const proof = await index.open(release, host);
      // Keep only descriptors. Each must independently reopen from this
      // retained closure even if another app uses the same immutable file.
      const files = new Map();
      for (const object of approved) {
        const { file } = await proof.read(object);
        check(proof.current(), "builtin-stale");
        files.set(object, structuredClone(file));
      }
      return (actor, publication, action, dependency = null) => {
        if (publication !== binding || !["store", "serve", "pin", "replica"].includes(action)) return null;
        if (dependency !== null && (dependency === artifact || !files.has(dependency))) return null;
        const object = dependency ?? artifact;
        const scope = Object.freeze({ actor, action, namespace, binding, object });
        const current = () => allow(scope) === true && proof.current();
        if (!current()) return null;
        return Object.freeze({ binding, namespace, object, file: structuredClone(files.get(object)), current });
      };
    },
    async open(release, host, { pinned = false } = {}) {
      const key = subject(release, host);
      check(typeof pinned === "boolean", "builtin-pin");
      const row = pinned ? query(select + " AND binding=?", ...key, release.binding)[0] : head(key);
      check(row && row.binding === release.binding && row.manifest === release.manifest, "builtin-unknown");
      const proof = await verifyClosure(release, row.evidence, host);
      const current = () => proof.current() && (pinned || head(key)?.binding === row.binding);
      check(proof.purpose === "publish" && current(), "builtin-stale");
      return Object.freeze({ ...row, current, member(id) {
        check(current(), "builtin-stale");
        return proof.member(id);
      }, async read(id) {
        check(current(), "builtin-stale");
        const item = await proof.read(id);
        check(current(), "builtin-stale");
        return item;
      } });
    },
  });
  return index;
}
