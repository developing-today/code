// Private release operator only. Neither the stage nor a client supplies
// the independent review records, storage handles or authority callbacks.
import { builtInPublications } from "../src/builtin-publications.mjs";
import { resolveRelease } from "../src/named-release.mjs";
import { stageCatalog } from "./staged-builtins.mjs";

export async function publishReviewedCatalog(directory, {
  revision, catalogSha256, authorized, reviews, signal,
}) {
  const slots = new Map();
  for (const { selection, storage, host, current } of reviews) {
    const pin = Object.freeze({ ...selection });
    if (slots.has(pin.id) || typeof current !== "function" || pin.revision !== revision) {
      throw Error("builtin-inventory");
    }
    slots.set(pin.id, { pin, storage, host, current });
  }
  const releases = [];
  const disconnect = () => {
    for (const release of releases) release.disconnect();
  };
  try {
    const receipt = await stageCatalog(directory, {
      revision, catalogSha256, authorized, signal, expectedIds: [...slots.keys()],
      async resolve(entry) {
        const { pin, storage, host, current } = slots.get(entry.id);
        const { namespace, name, version, binding, manifest, previous } = pin;
        if (current(pin) !== true) throw Error("builtin-gate");
        const release = await resolveRelease({ namespace, name, version,
          pin: { binding, target: manifest } }, host.names);
        releases.push(release);
        const approveStage = candidate => Object.keys(candidate).every(key =>
          Object.hasOwn(pin, key) && candidate[key] === pin[key]) && current(pin) === true;
        return { release, previous, index: builtInPublications(storage), host: { ...host, approveStage } };
      },
    });
    // Reopen from the actual promoted heads. Don't pass a historical
    // receipt to the release process if another publisher advanced one.
    const scope = Object.freeze({ revision, catalogSha256 });
    for (const row of receipt.entries) {
      signal?.throwIfAborted();
      const { storage, host, pin, current } = slots.get(row.id);
      if (authorized(scope) !== true || current(pin) !== true) throw Error("builtin-stale");
      const { release, proof } = await builtInPublications(storage).latest(row, host);
      try {
        if (!proof.current() || proof.evidence !== row.evidence ||
          release.binding !== row.binding || release.manifest !== row.manifest) throw Error("builtin-stale");
      } finally {
        release.disconnect();
      }
    }
    if (!receipt.current()) throw Error("builtin-stale");
    return Object.freeze({ ...receipt, disconnect });
  } catch (error) {
    disconnect();
    throw error;
  }
}
