// Private operator adapter. Never published to the player. Read only an
// explicitly selected entry from a trusted, immutable release directory.
import { open, readFile } from "node:fs/promises";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { isNamedRelease } from "../src/named-release.mjs";

async function read(path, length, scan) {
  const handle = await open(path, "r");
  try {
    const stat = await handle.stat();
    if (!stat.isFile() || stat.size !== length) throw Error("builtin-artifact");
    const bytes = scan?.buffer ?? new Uint8Array(length);
    for (let offset = 0; offset < length;) {
      scan?.signal?.throwIfAborted();
      const { bytesRead } = await handle.read(bytes, scan ? 0 : offset, Math.min(bytes.length, length - offset), offset);
      if (!bytesRead) throw Error("builtin-artifact");
      if (scan) scan.hash.update(bytes.subarray(0, bytesRead));
      offset += bytesRead;
    }
    if ((await handle.stat()).size !== length) throw Error("builtin-artifact");
    if (!scan) return bytes;
  } finally {
    await handle.close();
  }
}

// Use the entries already read by the release process. The index and the
// release host own all checks on graph identity, evidence and approval.
export function stagedPlayer(directory, entries) {
  const rows = new Map();
  for (const { id, version, wasmSha256, service } of entries) {
    if (service !== false || typeof id !== "string" || !/^[a-z0-9][a-z0-9_-]{0,127}$/.test(id) ||
      rows.has(id)) throw Error("builtin-catalog");
    rows.set(id, Object.freeze({ id, version, wasmSha256, service }));
  }
  return async function promote(id, release, index, host, { revision, previous }) {
    const entry = rows.get(id);
    if (!entry || !isNamedRelease(release) || release.route !== "first-party" ||
      !release.builtIn || !release.current()) throw Error("builtin-release");
    const bytes = await read(join(directory, "apps", id + "-web.wasm"), release.compiledBytes);
    return index.promoteStaged(release, host, { revision, previous, entry, bytes });
  };
}

// Private release host. The approved catalog digest, revision and per-app
// records must come from the independent release authority. Local files
// cannot assert that a job passed or that an app is eligible to run.
function check(ok) {
  if (!ok) throw Error("builtin-catalog");
}

export async function readStagedCatalog(directory, { revision, catalogSha256, authorized, signal, expectedIds }) {
  check(typeof revision === "string" && /^[a-f0-9]{40}$/.test(revision) &&
    typeof catalogSha256 === "string" && /^[a-f0-9]{64}$/.test(catalogSha256));
  const scope = Object.freeze({ revision, catalogSha256 });
  const active = () => {
    signal?.throwIfAborted();
    check(authorized(scope) === true);
  };
  const load = async () => {
    active();
    const bytes = await readFile(join(directory, "catalog.json"), { signal });
    active();
    check(createHash("sha256").update(bytes).digest("hex") === catalogSha256);
    return bytes;
  };
  const catalog = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(await load()));
  check(Array.isArray(catalog));
  const ids = new Set(), entries = [];
  for (const { id, version, wasmSha256, service } of catalog) {
    check(typeof id === "string" && /^[a-z0-9][a-z0-9_-]{0,127}$/.test(id) && !ids.has(id));
    ids.add(id);
    if (service === true) {
      check(wasmSha256 == null);
      continue;
    }
    check(service === false && typeof wasmSha256 === "string" && /^[a-f0-9]{64}$/.test(wasmSha256));
    entries.push(Object.freeze({ id, version, wasmSha256, service }));
  }
  check(entries.length > 0);
  if (expectedIds !== undefined) {
    const expected = new Set(expectedIds);
    check(expected.size === expectedIds.length && expected.size === entries.length &&
      entries.every(entry => expected.has(entry.id)));
  }
  const readModule = (entry, length) => {
    check(entries.includes(entry));
    return read(join(directory, "apps", entry.id + "-web.wasm"), length);
  };
  // Later slots and proof reads can take time. Reopen the selected
  // files after those checks, with one bounded buffer for the catalog.
  // This samples the stage again. The operator still owns immutability.
  async function finish(releases) {
    check(releases.length === entries.length);
    const buffer = new Uint8Array(64 << 10);
    for (const [i, entry] of entries.entries()) {
      active();
      const hash = createHash("sha256");
      await read(join(directory, "apps", entry.id + "-web.wasm"), releases[i].compiledBytes, { buffer, hash, signal });
      active();
      if (hash.digest("hex") !== entry.wasmSha256) throw Error("builtin-artifact");
    }
    await load();
  }
  return { scope, active, load, finish, entries: Object.freeze(entries), services: ids.size - entries.length, readModule };
}

export async function stageCatalog(directory, { revision, catalogSha256, authorized, resolve, signal, expectedIds, checkHead }) {
  const { scope, active, finish, entries, services, readModule } = await readStagedCatalog(directory,
    { revision, catalogSha256, authorized, signal, expectedIds });
  const promote = stagedPlayer(directory, entries);
  const targets = new Set(), plans = [];
  // Check all modules before the first append. Retain the approval
  // handles, never the catalog's full set of Wasm buffers.
  for (const entry of entries) {
    active();
    const { release, index, host, previous } = await resolve(entry, scope);
    active();
    check(isNamedRelease(release) && release.current() && release.builtIn && release.route === "first-party");
    const guarded = { ...host, approveStage: item => {
      active();
      return host.approveStage(item) === true;
    } };
    const bytes = await readModule(entry, release.compiledBytes);
    const { selection, approved } = await index.checkStaged(release, guarded, { revision, entry, bytes, previous });
    const key = JSON.stringify([selection.scope, selection.namespace, selection.name]);
    check(!targets.has(key));
    targets.add(key);
    plans.push({ release, index, host: guarded, previous, selection, approved });
  }
  active();
  check(plans.every(plan => plan.approved()));
  const receipts = [], proofs = [];
  for (const { release, index, host, previous, selection, approved } of plans) {
    check(approved());
    const receipt = await promote(selection.id, release, index, host, { revision, previous });
    const proof = await index.open(release, host);
    check(approved() && proof.current() && proof.evidence === receipt.evidence &&
      proof.binding === selection.binding && proof.manifest === selection.manifest);
    receipts.push(Object.freeze({ ...selection, evidence: receipt.evidence }));
    proofs.push(proof);
  }
  if (checkHead) {
    for (const row of receipts) {
      active();
      await checkHead(row, scope);
      active();
    }
  }
  await finish(plans.map(plan => plan.release));
  // Per-app promotions are durable. A late interruption cannot return
  // a complete catalog receipt. Retrying reopens the unchanged bindings.
  const current = () => {
    try {
      active();
      return plans.every((plan, i) => plan.approved() && proofs[i].current());
    } catch { return false; }
  };
  check(current());
  return Object.freeze({ ...scope, services, entries: Object.freeze(receipts), current });
}
