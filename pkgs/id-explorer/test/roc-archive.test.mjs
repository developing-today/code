import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { privateRocArchives } from "../scripts/roc-archive.mjs";
import { reopenSubmittedRoc } from "../scripts/roc-submission.mjs";
import { Catalog } from "../src/catalog.mjs";
import { storageHost } from "../src/storage-host.mjs";
import { StorageUsage } from "../src/storage-usage.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { setup } from "./roc-submission-fixture.mjs";

const encode = text => new TextEncoder().encode(text);
const signal = new AbortController().signal;
const access = { allowed: reader => reader === "reader", sourceAllowed: () => true };
const empty = { storedBytes: 0, egressBytes: 0, replicaRequests: 0, pinRequests: 0 };
const denied = /private-archive-unavailable|publication-unavailable/;

test("a durable private archive reopens with independent authority after restart and logout", async t => {
  const dir = await mkdtemp(join(tmpdir(), "roc-storage-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const filename = join(dir, "owned.sqlite");
  const { warm, submit, logout, ledger, host, catalog, source, files, wasm, decision } =
    await setup(t, { first: true, filename });
  const original = await warm();
  const result = await submit();
  await result.publishFirst();
  const reference = JSON.parse(JSON.stringify(result.reference));
  const { size } = catalog.one("SELECT size FROM roc_archives");
  assert.ok(size > wasm.length);
  assert.deepEqual(ledger.report().usage, { ...empty, storedBytes: size });
  assert.equal(ledger.report().rate.uploads, 1);
  const expected = new Uint8Array(files.get(source).bytes);
  files.delete(source);
  await logout();
  host.storage.reopen();
  const storage = catalogDb(filename);
  t.after(storage.close);
  const admission = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const restarted = {
    storage, catalog: new Catalog(storage.sql, []), archives: privateRocArchives(storage, ledger.config),
    profile: { ...host.profile, admissionKey: admission.privateKey },
  };
  const open = (ref = reference) => reopenSubmittedRoc(ref, restarted, access);
  ledger.state.actions.length = 0;
  decision.allowed = false;
  await assert.rejects(open(), /entry-denied/);
  assert.ok(!ledger.state.actions.includes("entry") && !ledger.state.actions.includes("read"));
  decision.allowed = true;
  const archive = await open();
  assert.ok(ledger.state.actions.indexOf("entry") < ledger.state.actions.indexOf("read"));
  assert.deepEqual((await archive.read("reader", source, signal)).bytes, expected);
  assert.deepEqual((await archive.read("reader", original.artifact, signal)).bytes, wasm);
  assert.equal(await archive.read("another", original.artifact, signal), null);
  const fresh = archive.admission("reader", original.artifact, signal);
  assert.ok(await crypto.subtle.verify("Ed25519", admission.publicKey, fresh.signature, encode(fresh.record)));
  assert.notDeepEqual(fresh.signature, original.signature);
  assert.equal(ledger.report().rate.uploads, 1);
  assert.equal(ledger.report().usage.egressBytes, 0);
  await assert.rejects(open({ ...reference, actor: "u-" + "f".repeat(64) }), denied);
  await assert.rejects(open({ ...reference, key: "private-roc-builds/v1/" + "a".repeat(64) }), denied);
  await assert.rejects(open({ ...reference, artifact: digest(encode("other")) }), /build-inactive/);
  ledger.state.ceiling = "internal";
  assert.equal(await archive.read("reader", original.artifact, signal), null);
  await assert.rejects(open(), denied);
  ledger.state.ceiling = "private";
  ledger.state.allowed = false;
  await assert.rejects(open(), denied);
});

test("archive bytes and ordinary graph files spend the same signed operator budget exactly once", async t => {
  const { actor, accounts, warm, submit, host, catalog, ledger } = await setup(t);
  const { report, limits, namespace, account, meter, config } = ledger;
  await limits({ storedBytes: 1 });
  await assert.rejects(warm(), { code: "storage-denied" });
  await limits({ uploadsPerMinute: 0 });
  await assert.rejects(warm(), { code: "storage-denied" });
  assert.deepEqual(report().accountUsage, empty);
  assert.equal(report().rate.uploads, 0);
  assert.equal(catalog.one("SELECT count(*) AS n FROM roc_archives").n, 0);
  await limits({});
  await warm();
  const { size, object } = catalog.one("SELECT size,object FROM roc_archives");
  await limits({ storedBytes: size });
  assert.ok((await submit()).cacheHit);
  assert.ok((await submit()).cacheHit);
  const ordinary = storageHost(host.storage, { ...config, authority: accounts.namespaces,
    actor: session => session, authorize: () => true, classification: () => "private" });
  const bytes = encode("additional object");
  const file = { kind: "file", label: "other", format: "bytes", hash: digest(bytes), size: bytes.length, sources: [] };
  const put = () => ordinary.store(actor.id, namespace, { file, object: descriptor(file), bytes });
  assert.throws(put, { code: "storage-denied" });
  assert.throws(() => ordinary.drop(actor.id, namespace, object));
  await assert.rejects(ordinary.serve(actor.id, namespace, object));
  assert.equal(catalog.one("SELECT count(*) AS n FROM graph_holdings").n, 0);
  await limits({ storedBytes: size + bytes.length });
  put();
  const total = size + bytes.length;
  assert.equal(report().accountUsage.storedBytes, total);
  assert.equal(report().usage.storedBytes, total);
  assert.equal(report().rate.uploads, 2);
  assert.deepEqual(meter.report().series.storage.map(s => s.storedBytes), [size, bytes.length]);
  const usage = new StorageUsage(host.storage, { publisher: () => account });
  assert.throws(() => usage.apply({ id: digest(encode("drop")), namespace, object, kind: "drop" }), /retained/);
  assert.equal(report().usage.storedBytes, total);
});

test("multi-part archive faults roll back all charges and damage never becomes a compiler miss", async t => {
  const { catalog, ledger, warm, wasm, submit, cache } = await setup(t);
  const large = new Uint8Array(wasm.length + (128 << 10) + 4);
  large.set(wasm);
  large.set([0, 128, 128, 8, 0], wasm.length);
  assert.ok(WebAssembly.validate(large));
  catalog.rows(`CREATE TRIGGER fail_archive BEFORE INSERT ON roc_archive_parts WHEN NEW.position>0
    BEGIN SELECT RAISE(ABORT,'archive-fault'); END`);
  await assert.rejects(warm(large), /archive-fault/);
  for (const table of ["roc_archives", "roc_archive_parts", "storage_gauges", "storage_items", "storage_receipts"])
    assert.equal(catalog.one("SELECT count(*) AS n FROM " + table).n, 0);
  assert.equal(ledger.report().rate.uploads, 0);
  catalog.rows("DROP TRIGGER fail_archive");
  ledger.state.lost = true;
  await warm(large);
  assert.deepEqual((await submit()).packet.bytes, large);
  const { size } = catalog.one("SELECT size FROM roc_archives");
  assert.equal(ledger.report().accountUsage.storedBytes, size);
  assert.equal(catalog.one("SELECT max(length(payload)) AS n FROM roc_archive_parts").n, 128 << 10);
  catalog.rows("UPDATE roc_archive_parts SET payload=zeroblob(length(payload)) WHERE position>0");
  await assert.rejects(submit(), /private-archive-unavailable/);
  assert.equal(cache.size, 1);
  assert.equal(ledger.report().rate.uploads, 1);
});

test("an ownership change cuts off the previous archive without moving or dropping its charge", async t => {
  const { warm, submit, publish, ledger, host, catalog } = await setup(t, { group: true });
  await warm();
  const result = await submit();
  publish(result.packet.bytes);
  const archive = await result.openArchive(access);
  assert.ok(archive.admission("reader", result.packet.artifact, signal));
  const { size } = catalog.one("SELECT size FROM roc_archives");
  assert.equal(ledger.report().usage.storedBytes, size);
  await ledger.restore();
  assert.equal(archive.admission("reader", result.packet.artifact, signal), null);
  await assert.rejects(result.openArchive(access), denied);
  await assert.rejects(submit(), denied);
  const report = host.archives.allowances.account(ledger.admin, ledger.account);
  assert.equal(report.accountUsage.storedBytes, size);
  assert.equal(report.rate.uploads, 1);
});
