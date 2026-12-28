// Private #32463 adapter for the executable release index. Only the host
// chooses the index, release, current policy and durable verification path.
import { NamespaceSearch } from "./namespace-search.mjs";
import { isNamedRelease } from "./named-release.mjs";
import { checkedGraphFile } from "./graph-provenance.mjs";
import { verifyClosure } from "./public-closure.mjs";

const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export function publishedAppSearch(authority, trust, lookup) {
  return new NamespaceSearch(authority, { ...trust, async prepareEvidence(bases, reader) {
    const prepared = new Map();
    // Bound the whole query. Never report a winner over a partial prefix.
    let remaining = 64 << 20;
    for (const base of bases) {
      const selected = await lookup(base, reader);
      if (!selected) continue;
      const { release, host, id, permitted } = selected;
      if (!isNamedRelease(release) || release.binding !== base.binding ||
        release.namespace !== base.namespace || release.name !== base.path ||
        release.manifest !== base.target || host.names.home !== base.home ||
        permitted(base, reader) !== true || !release.current()) continue;
      const closure = await verifyClosure(release, id, host);
      if (closure.purpose !== "publish") continue;
      const current = () => closure.current() && permitted(base, reader) === true;
      const packet = checkedGraphFile(id, await host.verifier.read(id), 1 << 20);
      const doc = JSON.parse(text.decode(packet.bytes));
      const objects = new Map();
      const effects = doc.objects.filter(row => row.roles.includes("effect")).map(row => row.id);
      for (const row of doc.objects) {
        if ((remaining -= row.size) < 0) throw Error("release-search-budget");
        const { file, bytes, streamed } = await closure.read(row.id);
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
