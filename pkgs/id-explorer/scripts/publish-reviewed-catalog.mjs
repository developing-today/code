// Private release operator only. Neither the stage nor a client supplies
// the independent review records, storage handles or authority callbacks.
import { graphId } from "../graph/read-pull.mjs";
import { builtInPublications } from "../src/builtin-publications.mjs";
import { resolveRelease } from "../src/named-release.mjs";
import { browserRebuild } from "./browser-sources.mjs";
import { createHash } from "node:crypto";
import { versionRank } from "../src/graph-names.mjs";
import { verifyClosure } from "../src/public-closure.mjs";
import { readStagedCatalog, stageCatalog } from "./staged-builtins.mjs";

// The independent build inventory constrains the normal custody walk.
// The inventory cannot supply source bytes or authorize a transfer.
function reviewedInputs(pin, inputs) {
  const check = ok => { if (!ok) throw Error("builtin-inputs"); };
  check(Array.isArray(inputs) && inputs.length > 0 && inputs.length <= 256);
  const edges = new Map();
  for (const { id, dependencies } of inputs) {
    check(graphId(id) && !edges.has(id) && Array.isArray(dependencies) && dependencies.length <= 64 &&
      dependencies.every(graphId) && new Set(dependencies).size === dependencies.length);
    edges.set(id, Object.freeze([...dependencies].sort()));
  }
  const connected = new Set([pin.source, pin.platform]);
  for (const id of connected) {
    check(edges.has(id));
    for (const dependency of edges.get(id)) connected.add(dependency);
  }
  check(connected.size === edges.size);
  const inventory = Object.freeze(Array.from(edges, ([id, dependencies]) => Object.freeze({ id, dependencies })));
  function bind(host) {
    return { ...host, describe(id, policy) {
      const decision = host.describe(id, policy);
      if (edges.has(id)) {
        const expected = edges.get(id);
        const actual = decision?.dependencies;
        check(Array.isArray(actual) && actual.length === expected.length &&
          [...actual].sort().every((value, i) => value === expected[i]));
      }
      return decision;
    } };
  }
  return { inventory, bind };
}

function reviewedSlots(revision, reviews) {
  const slots = new Map();
  for (const { selection, storage, host, current, inputs } of reviews) {
    const pin = Object.freeze({ ...selection });
    if (slots.has(pin.id) || typeof current !== "function" || pin.revision !== revision) {
      throw Error("builtin-inventory");
    }
    const { inventory, bind } = reviewedInputs(pin, inputs);
    slots.set(pin.id, { pin, storage, host: bind(host), inventory,
      current: () => current(pin, inventory) === true });
  }
  return slots;
}

function pins(slots) {
  return new Map([...slots].map(([id, slot]) => [id, slot.pin]));
}

// Private, read-only audit of already retained publication evidence. The
// authority pins selection.evidence in addition to each release identity.
// Do not create the publication index (even its constructor writes SQL).
// No promotion receipt or lease escapes this point-in-time check.
export async function verifyReviewedCatalog(directory, {
  revision, catalogSha256, authorized, reviews, signal, rebuild,
}) {
  signal?.throwIfAborted();
  const slots = reviewedSlots(revision, reviews);
  const targets = new Set();
  if (!rebuild) throw Error("builtin-rebuild");
  const { scope, active, load, entries, readModule } = await readStagedCatalog(directory,
    { revision, catalogSha256, authorized, signal, expectedIds: [...slots.keys()] });
  for (const { pin, current } of slots.values()) {
    const key = JSON.stringify([pin.scope, pin.namespace, pin.name]);
    if (!graphId(pin.evidence) || targets.has(key) || !current()) throw Error("builtin-gate");
    targets.add(key);
  }
  const verify = await browserRebuild(rebuild, pins(slots), catalogSha256);
  const releases = [], proofs = [];
  try {
    for (const entry of entries) {
      const { pin, current, host, inventory } = slots.get(entry.id);
      const check = () => {
        active();
        if (!current()) throw Error("builtin-gate");
      };
      check();
      await verify(entry.id, inventory);
      check();
      const { namespace, name, version, binding, manifest } = pin;
      const release = await resolveRelease({ namespace, name, version,
        pin: { binding, target: manifest } }, host.names);
      releases.push(release);
      check();
      if (!release.current() || release.route !== "first-party" || !release.bootBytes ||
          !release.builtIn || release.builtIn.platform !== pin.platform ||
          !release.source || host.store.scope !== pin.scope || host.plan(release).purpose !== "publish" ||
          entry.version !== version || !versionRank(version) || versionRank(version) !== versionRank(release.version) ||
          entry.wasmSha256 !== pin.wasmSha256 || release.buildSha256 !== pin.wasmSha256 ||
          ["namespace", "name", "binding", "manifest", "source", "app", "publisher", "artifact"]
            .some(key => release[key] !== pin[key])) throw Error("builtin-release");
      const bytes = await readModule(entry, release.compiledBytes);
      check();
      if (createHash("sha256").update(bytes).digest("hex") !== pin.wasmSha256) throw Error("builtin-artifact");
      // Verification reads both archives and checks each signed upload
      // and hold. Never fetch a missing member from a peer or stage it.
      const proof = await verifyClosure(release, pin.evidence, {
        ...host, obtain: undefined, signer: { actor: host.signer.actor, scope: host.signer.scope },
        current(policy) {
          check();
          return host.current(policy) === true;
        },
      });
      if (proof.purpose !== "publish" || !proof.current()) throw Error("builtin-stale");
      proofs.push(proof);
    }
    await load();
    if (!proofs.every(proof => proof.current())) throw Error("builtin-stale");
    return Object.freeze({ ...scope, verifiedSlots: proofs.length });
  } finally {
    for (const release of releases) release.disconnect();
  }
}

export async function publishReviewedCatalog(directory, {
  revision, catalogSha256, authorized, reviews, signal, rebuild,
}) {
  const slots = reviewedSlots(revision, reviews);
  signal?.throwIfAborted();
  const verify = rebuild === undefined ? null : await browserRebuild(rebuild, pins(slots), catalogSha256);
  const releases = [];
  const disconnect = () => {
    for (const release of releases) release.disconnect();
  };
  try {
    const receipt = await stageCatalog(directory, {
      revision, catalogSha256, authorized, signal, expectedIds: [...slots.keys()],
      async resolve(entry, scope) {
        const { pin, storage, host, current, inventory } = slots.get(entry.id);
        const { namespace, name, version, binding, manifest, previous } = pin;
        if (!current()) throw Error("builtin-gate");
        if (verify) {
          await verify(pin.id, inventory);
          signal?.throwIfAborted();
          if (authorized(scope) !== true || !current()) throw Error("builtin-gate");
        }
        const release = await resolveRelease({ namespace, name, version,
          pin: { binding, target: manifest } }, host.names);
        releases.push(release);
        const { policy } = host.plan(release);
        for (const { id } of inventory) host.describe(id, policy);
        const approveStage = candidate => Object.keys(candidate).every(key =>
          Object.hasOwn(pin, key) && candidate[key] === pin[key]) && current();
        return { release, previous, index: builtInPublications(storage), host: { ...host, approveStage } };
      },
    });
    // Reopen from the actual promoted heads. Don't pass a historical
    // receipt to the release process if another publisher advanced one.
    const scope = Object.freeze({ revision, catalogSha256 });
    for (const row of receipt.entries) {
      signal?.throwIfAborted();
      const { storage, host, current } = slots.get(row.id);
      if (authorized(scope) !== true || !current()) throw Error("builtin-stale");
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
