// Private publication/verification host. A reader, peer, browser or run
// submission cannot supply this authority or select a storage key.
// Ordinary private or offline play never enters the promotion path.
import { descriptor, digest, MAX_PACK, pack, unpack } from "../graph/pack.mjs";
import { graphId, natural } from "../graph/read-pull.mjs";
import { checkedGraphFile, observeGraphFile, reviewObservations } from "./graph-provenance.mjs";
import { isNamedRelease, publicationGuard, releaseBindingEvidence } from "./named-release.mjs";
import { digest as sha256 } from "./run-evidence.mjs";
import { defaultBudget } from "../player/isolation/sandbox.mjs";
import { privateChunks, readBuild, retainBuild, retainTree, verifyTree } from "./closure-tree.mjs";

const schema = "id.graph.public-closure/v1";
const decode = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const encode = value => new TextEncoder().encode(JSON.stringify(value));
const limit = 256;
const order = (a, b) => a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
function requireProof(ok, reason) {
  if (!ok) throw Object.assign(Error(reason), { code: reason });
}

function document(value) {
  const bytes = encode(value);
  const file = { kind: "file", label: schema, format: "record", size: bytes.length, hash: digest(bytes), sources: [] };
  return { id: descriptor(file), file, bytes };
}

// Only executable roots selected by the approved release or rank plan can
// use the module storage budget. A host listing extra roles is insufficient.
function moduleLimit(roles, ceiling) {
  return roles.includes("build") || roles.includes("validator") ? ceiling : 0;
}

// Keep the flat pack ceiling intact, including its descriptor header.
function buildStorage(id, file, buildLimit) {
  requireProof(natural(buildLimit) && file.format === "bytes" && file.label !== "id.chunked/v1" &&
    file.size <= Math.min(buildLimit, defaultBudget.moduleBytes), "closure-budget");
  return file.size + pack({ objects: new Map([[id, file]]) }).length > MAX_PACK;
}

// Single-file packs retain the exact descriptor as well as the payload.
// An absent pack differs from a malformed or inaccessible one. Never
// overwrite the latter, or substitute bytes from a transient cache.
export function closureArchive(bucket, scope) {
  requireProof(graphId(scope), "closure-scope");
  function key(id) {
    requireProof(graphId(id), "closure-object");
    return "id-private/closure/v1/" + scope.slice(-64) + "/" + id.slice(-64);
  }
  async function read(id, { buildLimit = 0, fresh = () => {} } = {}) {
    const row = await bucket.get(key(id));
    if (row === null) return null;
    requireProof(natural(row?.size) && row.size > 0 && row.size <= MAX_PACK, "closure-archive");
    const bytes = new Uint8Array(await row.arrayBuffer());
    requireProof(bytes.length === row.size, "closure-archive");
    const { objects, blobs } = unpack(bytes);
    const file = objects.get(id);
    requireProof(file?.kind === "file", "closure-archive");
    if (objects.size === 2 && !blobs.size) {
      requireProof(buildStorage(id, file, buildLimit), "closure-archive");
      objects.delete(id);
      fresh();
      const tree = objects.values().next().value;
      return { id, file, bytes: await readBuild(file, tree, bucket, scope, fresh) };
    }
    requireProof(objects.size === 1, "closure-archive");
    if (file.label === "id.chunked/v1" && !blobs.size)
      return { id, file, chunks: privateChunks(bucket, scope, () => {}) };
    requireProof(blobs.size === 1, "closure-archive");
    return checkedGraphFile(id, { file, bytes: blobs.get(file.hash) }, MAX_PACK);
  }
  return Object.freeze({ scope, read, async retain(item, fresh, buildLimit = 0) {
    if (item.streamed) {
      await retainTree(item, bucket, scope, fresh);
      const data = pack({ objects: new Map([[item.id, item.file]]), blobs: new Map() });
      fresh();
      await bucket.put(key(item.id), data, { onlyIf: { etagDoesNotMatch: "*" } });
      return;
    }
    const { id, file, bytes } = checkedGraphFile(item.id, item,
      buildLimit ? Math.min(buildLimit, defaultBudget.moduleBytes) : MAX_PACK);
    const objects = new Map([[id, file]]);
    if (buildLimit && buildStorage(id, file, buildLimit)) {
      // Commit the root only after reading every chunk back. The ordinary
      // verifier then reopens that root independently before signing a hold.
      const tree = await retainBuild({ file, bytes }, bucket, scope, fresh);
      objects.set(tree.id, tree.file);
      fresh();
      await bucket.put(key(id), pack({ objects }), { onlyIf: { etagDoesNotMatch: "*" } });
      return;
    }
    const data = pack({ objects, blobs: new Map([[file.hash, bytes]]) }, true);
    await bucket.put(key(id), data, { onlyIf: { etagDoesNotMatch: "*" } });
  } });
}

function roots(release, plan) {
  requireProof(graphId(plan?.policy) && ["publish", "rank"].includes(plan.purpose) &&
    Array.isArray(plan.effects) && plan.effects.length <= limit &&
    plan.effects.every(graphId) && new Set(plan.effects).size === plan.effects.length,
  "closure-plan");
  const ranking = plan.purpose === "rank";
  if (ranking) requireProof(graphId(plan.validator) && graphId(plan.ledger) &&
    typeof plan.validatorSha256 === "string" && /^[0-9a-f]{64}$/.test(plan.validatorSha256), "closure-validator");
  const entries = [
    [release.manifest, "manifest"], [release.artifact, "build"],
    ...release.demos.map(id => [id, "demo"]),
    ...plan.effects.map(id => [id, "effect"]),
  ];
  if (release.builtIn) {
    requireProof(graphId(release.source) && release.bootBytes > 0, "closure-built-in");
    entries.push([release.source, "source"], [release.builtIn.platform, "platform"],
      ...release.builtIn.shared.map(item => [item.object, item.kind]));
  }
  if (ranking) entries.push([plan.validator, "validator"], [plan.ledger, "ledger"]);
  return entries;
}

// The policy projection is taken from the trusted host. It includes
// verified dynamic effect roots and transitive dependency edges. Its
// revision covers all eligibility, trust, retention and delegation changes.
async function walk(release, host, restore, retained) {
  const { archive, store, policy, signer } = host;
  requireProof(isNamedRelease(release) && release.current(), "closure-release");
  const { scope } = store;
  requireProof(graphId(scope) && archive.scope === scope && signer.scope === scope && host.verifier.scope === scope, "closure-scope");
  const plan = structuredClone(host.plan(release));
  const start = roots(release, plan);
  let permitted = () => true;
  const current = () => release.current() && host.current(plan.policy) === true && permitted();
  const fresh = () => requireProof(current(), "closure-stale");
  fresh();
  const pin = { binding: release.binding, target: release.manifest };
  const binding = await releaseBindingEvidence({ namespace: release.namespace, name: release.name,
    version: release.version, pin }, host.names);
  fresh();
  requireProof(binding.status === "verified" && binding.binding === pin.binding &&
    host.permitBinding(binding, plan.policy) === true, "closure-binding");

  const pending = new Map(), rows = new Map();
  function add(id, role) {
    requireProof(graphId(id), "closure-edge");
    if (!pending.has(id)) pending.set(id, new Set());
    pending.get(id).add(role);
    requireProof(pending.size <= limit, "closure-budget");
  }
  for (const [id, role] of start) add(id, role);

  // Preflight *every* edge and every role before even the first upload.
  // No recursive expansion from user-supplied labels, URLs or JSON.
  for (const [id] of pending) {
    const decision = structuredClone(host.describe(id, plan.policy));
    fresh();
    requireProof(decision != null, "closure-unknown");
    requireProof(decision.state !== "retracted", "closure-retracted");
    requireProof(decision.state === "active" && decision.visibility === "public" &&
      decision.retain === true && Array.isArray(decision.roles), "closure-denied");
    const { upload, dependencies } = decision;
    requireProof(graphId(upload) && Array.isArray(dependencies) && dependencies.length <= 64 &&
      dependencies.every(graphId) && new Set(dependencies).size === dependencies.length, "closure-edges");
    for (const dep of dependencies) add(dep, "dependency");
    rows.set(id, { decision, upload, dependencies: dependencies.sort() });
  }
  for (const [id, roles] of pending) {
    const row = rows.get(id);
    row.roles = [...roles].sort();
    requireProof(row.roles.every(role => row.decision.roles.includes(role)), "closure-denied");
  }

  if (release.builtIn) {
    const { dependencies, decision } = rows.get(release.manifest);
    requireProof([release.source, release.builtIn.platform, decision.bootObject,
      ...release.builtIn.shared.map(item => item.object)].every(root => dependencies.includes(root)),
    "closure-built-in");
  }
  // All roles and transitive edges are now authorized. Apply the local
  // catalog veto before demo execution, transfers or retained object reads.
  permitted = publicationGuard(release, Array.from(rows, ([target, row]) => ({
    target, file: row.decision.file,
  })));
  fresh();
  if (release.builtIn && !restore) {
    // A listed demo is only a proposal until the actual admitted app
    // restores and replays it. This route requires first-party admission.
    requireProof((await release.readSource()).id === release.source, "closure-source");
    fresh();
    for (const id of release.demos) {
      const { summary } = await release.checkDemo(id);
      fresh();
      requireProof(summary.restored && summary.replayed, "closure-demo");
    }
  }

  let remaining = 32 << 20;
  let boot;
  const objects = [];
  const members = new Map();
  for (const [id, { decision, roles, dependencies, upload }] of rows) {
    fresh();
    if (restore) requireProof(restore.has(id), "closure-history");
    const ceiling = Math.min(remaining, policy.maxBytes);
    const buildLimit = moduleLimit(roles, ceiling);
    let item = await archive.read(id, { buildLimit, fresh });
    fresh();
    const absent = item === null;
    if (absent && !restore) {
      requireProof(decision.transfer === true, "closure-transfer-denied");
      item = await host.obtain(id, remaining);
      fresh();
    }
    requireProof(item && item.status !== "missing", "closure-missing");
    requireProof(!item.status, item.status === "denied" ? "closure-denied" : "closure-unavailable");
    if (restore) requireProof(item.file?.size === restore.get(id).size, "closure-history");
    requireProof(item.file?.size <= remaining, "closure-budget");
    requireProof(Boolean(item.chunks) === (item.file.label === "id.chunked/v1"), "closure-format");
    if (item.chunks) requireProof(roles.every(role => ["dependency", "effect"].includes(role)) &&
      item.file.label === "id.chunked/v1", "closure-stream-role");
    const exact = item.chunks ? await verifyTree(id, item, ceiling, fresh) : checkedGraphFile(id, item, ceiling);
    const { hash, size } = exact.file;
    remaining -= size;
    const subject = { object: id, hash, scope };
    const evidence = await reviewObservations(subject, [upload], store, policy);
    fresh();
    const author = evidence.observations?.[0];
    requireProof(evidence.status === "verified" && author.operation === "upload" &&
      author.actor === decision.uploader && author.grant === decision.grant, "closure-upload");
    if (id === release.manifest) {
      const manifest = JSON.parse(decode.decode(exact.bytes));
      requireProof(manifest.artifact === release.artifact && manifest.buildSha256 === release.buildSha256 &&
        (!manifest.boot || dependencies.includes(decision.bootObject)), "closure-manifest");
      if (release.builtIn) {
        requireProof(manifest.source === release.source && manifest.boot, "closure-built-in");
      }
      if (manifest.boot) boot = { id: decision.bootObject, hash: manifest.boot };
    }
    if (boot?.id === id) {
      requireProof(hash === boot.hash, "closure-boot");
      const [tag, spec] = JSON.parse(decode.decode(exact.bytes));
      requireProof(tag === "id.boot/v1" && graphId(spec.hash) && Array.isArray(spec.rows) &&
        spec.rows.length <= limit && spec.rows.every(row => descriptor(row.file) === row.object &&
          dependencies.includes(row.object)) && dependencies.includes(decision.bundle), "closure-boot");
      boot.bundle = decision.bundle;
      boot.bytes = spec.hash;
    }
    if (boot?.bundle === id) {
      requireProof(hash === boot.bytes, "closure-boot");
    }
    // Chunked inputs are identified by the descriptor and whole BLAKE3
    // digest. Builds and validators still require their additional SHA-256.
    const sha = exact.streamed ? null : await sha256(exact.bytes);
    if (roles.includes("build")) requireProof(sha === release.buildSha256, "closure-build");
    if (roles.includes("validator")) requireProof(sha === plan.validatorSha256, "closure-validator");
    fresh();
    if (absent) await archive.retain(exact, fresh, buildLimit);
    fresh();
    // Reopen through the actual verifier adapter even after a successful
    // write. A signed hold never substitutes for this independent read.
    const verified = await host.verifier.read(id, { buildLimit, fresh });
    fresh();
    requireProof(verified, "closure-unavailable");
    requireProof(verified.file?.size === size, "closure-history");
    requireProof(Boolean(verified.chunks) === Boolean(exact.streamed), "closure-format");
    const held = verified.chunks ? await verifyTree(id, verified, ceiling, fresh) :
      checkedGraphFile(id, verified, ceiling);
    if (roles.includes("art") || roles.includes("code")) members.set(id, held.file);
    let hold;
    if (restore) {
      hold = restore.get(id).hold;
      requireProof(graphId(hold), "closure-history");
      const proof = await reviewObservations(subject, [hold], store, policy);
      const custody = proof.observations?.[0];
      requireProof(proof.status === "verified" && custody.operation === "hold" &&
        custody.actor === signer.actor && custody.previous.length === 1 && custody.previous[0] === upload,
      "closure-history");
    } else {
      const note = await observeGraphFile(held, "hold", [upload], signer, policy);
      fresh();
      hold = await store.retain(note, subject, policy);
    }
    fresh();
    // The search host keeps the independently verified value for this
    // query only. A streamed value carries its proof, never the body.
    if (retained) retained.set(id, { file: held.file, bytes: held.bytes, streamed: held.streamed });
    objects.push({ id, roles, hash, size, sha256: sha, dependencies, upload, hold });
  }
  if (boot) requireProof(boot.bundle && objects.some(row => row.id === boot.bundle && row.hash === boot.bytes),
    "closure-boot");
  const result = document({ schema, scope, policy: plan.policy, purpose: plan.purpose,
    binding: release.binding, manifest: release.manifest, artifact: release.artifact, objects: objects.sort(order) });
  requireProof(result.bytes.length <= 1 << 20, "closure-budget");
  return { result, current, fresh, members };
}

// Staging can leave policy-eligible bytes in private storage. Only the
// second, read-only walk can return a live evidence handle. The caller
// still needs its own atomic promotion or score/witness decision.
export async function stageClosure(release, host) {
  const { result, fresh } = await walk(release, host);
  fresh();
  await host.archive.retain(result);
  fresh();
  return verifyClosure(release, result.id, host);
}

export async function verifyClosure(release, id, host) {
  return verify(release, id, host);
}

// Internal ranking path. Consume the receipt and each logical member once
// per candidate. The archive and verifier still read independently. No
// evidence escapes until the reconstructed document and live lease agree.
export async function verifySearchClosure(release, id, host, remaining) {
  requireProof(natural(remaining) && remaining > 0 && remaining <= 64 << 20, "release-search-budget");
  return verify(release, id, host, remaining);
}

async function verify(release, id, host, remaining) {
  requireProof(isNamedRelease(release) && release.current() && graphId(id) &&
    host.verifier.scope === host.store.scope, "closure-release");
  const record = await host.verifier.read(id);
  requireProof(record, "closure-missing");
  const exact = checkedGraphFile(id, record, 1 << 20);
  const doc = JSON.parse(decode.decode(exact.bytes));
  requireProof(doc.schema === schema && doc.manifest === release.manifest &&
    doc.binding === release.binding && Array.isArray(doc.objects) && doc.objects.length <= limit,
  "closure-history");
  requireProof(doc.purpose === host.plan(release).purpose, "closure-purpose");
  const retained = remaining === undefined ? null : new Map();
  if (retained) {
    requireProof(exact.bytes.length <= remaining, "release-search-budget");
    remaining -= exact.bytes.length;
    for (const row of doc.objects) {
      requireProof(natural(row?.size) && row.size <= remaining, "release-search-budget");
      remaining -= row.size;
    }
  }
  const restore = new Map(doc.objects.map(row => [row.id, row]));
  requireProof(restore.size === doc.objects.length, "closure-history");
  const { result, current, fresh, members } = await walk(release, host, restore, retained);
  requireProof(result.id === id, "closure-history");
  fresh();
  if (retained) return { current, doc, remaining, retained };
  // Expose only the already reverified rank roots. Never trust an unrelated
  // plan supplied later by a caller, or promote a publication into rank evidence.
  const rank = doc.purpose === "rank" ? Object.freeze({
    validatorSha256: doc.objects.find(row => row.roles.includes("validator")).sha256,
    ledger: doc.objects.find(row => row.roles.includes("ledger")).id,
    effects: Object.freeze(doc.objects.filter(row => row.roles.includes("effect"))
      .map(row => Object.freeze({ object: row.id, ref: row.hash }))),
  }) : null;
  return Object.freeze({ id, purpose: doc.purpose, policy: doc.policy, current, rank,
    member(object) {
      fresh();
      requireProof(members.has(object), "closure-denied");
      return structuredClone(members.get(object));
    },
    async read(object) {
      fresh();
      requireProof(restore.has(object), "closure-denied");
      const row = restore.get(object);
      const buildLimit = moduleLimit(row.roles, Math.min(row.size, host.policy.maxBytes));
      const item = await host.verifier.read(object, { buildLimit, fresh });
      fresh();
      requireProof(item, "closure-missing");
      if (item.chunks) return verifyTree(object, item, host.policy.maxBytes, fresh);
      return checkedGraphFile(object, item, host.policy.maxBytes);
    } });
}
