import assert from "node:assert/strict";
import { digest } from "../graph/pack.mjs";
import { observationStore, observeGraphFile } from "../src/graph-provenance.mjs";
import { closureArchive, stageClosure } from "../src/public-closure.mjs";
import { TakedownPolicy } from "../src/takedown-policy.mjs";
import { encode, file, key, setup, owner, sha } from "./release-fixture.mjs";

export const hash = name => digest(encode(name));
const blob = name => file(name, encode(name));
function memory() {
  const data = new Map();
  return {
    get(k) {
      const bytes = data.get(k);
      return bytes && { size: bytes.length, arrayBuffer: () => bytes.slice().buffer } || null;
    },
    put(k, bytes, options) {
      assert.equal(options.onlyIf.etagDoesNotMatch, "*");
      if (!data.has(k)) data.set(k, bytes.slice());
    },
    data,
  };
}

export async function scenario(t, bucket = memory(), route = "reviewed", owned) {
  const f = await setup(t, route, true, owned);
  const release = await f.open();
  const scope = hash("scope"), version = hash("policy");
  const store = observationStore(bucket, scope);
  const archive = closureArchive(bucket, scope);
  const verifier = closureArchive(bucket, scope);
  const uploader = await key(), server = await key();
  const signer = { actor: "archiver", grant: hash("retain"), scope, key: server.privateKey };
  const author = { actor: owner, grant: hash("author"), scope, key: uploader.privateKey };
  const policy = {
    takedowns: new TakedownPolicy(f.authority),
    maxBytes: owned?.maxBytes ?? 1 << 20, visible: () => true, retain: () => true,
    trust(record) {
      if (record.scope !== scope) return null;
      if (record.actor === owner && record.operation === "upload" && record.grant === author.grant)
        return uploader.publicKey;
      if (record.actor === signer.actor && record.operation === "hold" && record.grant === signer.grant)
        return server.publicKey;
    },
  };
  const verifierFile = blob("validator"), ledger = blob("ledger"), effect = blob("effect");
  const child = blob("child"), shared = blob("shared");
  const rows = new Map();
  async function add(item, roles, deps = []) {
    f.graph.set(item.id, item);
    const note = await observeGraphFile(item, "upload", [], author, policy);
    await store.retain(note, { scope, object: item.id, hash: item.file.hash }, policy);
    rows.set(item.id, { file: item.file, roles, dependencies: deps.map(x => x.id), upload: note.id, grant: author.grant,
      uploader: author.actor, visibility: "public", state: "active", transfer: true, retain: true });
  }
  await add(f.manifest, ["manifest"]);
  await add(f.wasm, ["build"], [shared]);
  await add(f.demo, ["demo"]);
  await add(verifierFile, ["validator"]);
  await add(ledger, ["ledger"]);
  await add(effect, ["effect"], [child]);
  await add(child, ["dependency"], [shared]);
  await add(shared, ["dependency"], [child]);
  const plan = { policy: version, purpose: "rank", validator: verifierFile.id,
    validatorSha256: sha(verifierFile.bytes), ledger: ledger.id, effects: [effect.id] };
  const transfers = [];
  let active = true;
  const host = {
    archive, store, verifier, policy, signer, plan: () => plan,
    current: versionId => active && versionId === version,
    names: { ...f.host, auditAllowed: () => true },
    permitBinding: binding => binding.actor === owner,
    describe: id => rows.get(id),
    obtain(id) { transfers.push(id); return f.graph.get(id); },
  };
  return { ...f, namesHost: f.host, host, release, plan, transfers, rows, add, shared, child, effect, verifierFile, bucket,
    stop() { active = false; }, stage: () => stageClosure(release, host) };
}
