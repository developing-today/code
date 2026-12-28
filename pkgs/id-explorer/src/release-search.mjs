// Private #32463 adapter for the executable release index. Only the host
// chooses the index, release, current policy and durable verification path.
import { NamespaceSearch } from "./namespace-search.mjs";
import { isNamedRelease } from "./named-release.mjs";
import { verifySearchClosure } from "./public-closure.mjs";

export function publishedAppSearch(authority, trust, lookup, maxBytes = 64 << 20) {
  if (!Number.isSafeInteger(maxBytes) || maxBytes <= 0 || maxBytes > 64 << 20)
    throw Error("release-search-budget");
  return new NamespaceSearch(authority, { ...trust, async prepareEvidence(bases, reader) {
    const prepared = new Map();
    // Bound the whole query. Never report a winner over a partial prefix.
    let remaining = maxBytes;
    for (const base of bases) {
      const selected = await lookup(base, reader);
      if (!selected) continue;
      const { release, host, id, permitted } = selected;
      if (!isNamedRelease(release) || release.binding !== base.binding ||
        release.namespace !== base.namespace || release.name !== base.path ||
        release.manifest !== base.target || host.names.home !== base.home ||
        permitted(base, reader) !== true || !release.current()) continue;
      const closure = await verifySearchClosure(release, id, host, remaining);
      remaining = closure.remaining;
      const { doc } = closure;
      if (doc.purpose !== "publish") continue;
      const current = () => closure.current() && permitted(base, reader) === true;
      const objects = new Map();
      const effects = doc.objects.filter(row => row.roles.includes("effect")).map(row => row.id);
      for (const row of doc.objects) {
        const { file, bytes, streamed } = closure.retained.get(row.id);
        const root = row.id === base.target;
        objects.set(row.id, {
          file, bytes, streamed, status: "verified", complete: true, retained: true, expires: release.expires,
          classification: "public", authority: base.binding, provenance: row.upload,
          custody: row.hold, verifier: id, kind: root ? "app" : "data", signature: null,
          executable: root, approved: root, build: root ? release.artifact : null,
          dependencies: row.dependencies, dynamic: root ? release.demos : [], effects: root ? effects : [],
        });
      }
      if (!current()) throw Error("release-search-stale");
      prepared.set(base.binding, { objects, current, base });
    }
    return {
      current: () => [...prepared.values()].every(item => item.current()),
      evidence(scope, actor) {
        const item = prepared.get(scope.binding);
        if (actor !== reader || !item ||
          !Object.keys(item.base).every(key => item.base[key] === scope[key])) return null;
        const proof = item.objects.get(scope.id);
        return proof ? { ...scope, ...proof } : null;
      },
    };
  } });
}
