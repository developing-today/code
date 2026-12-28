// Fleet-only integration for the owned compiler smoke. Use the real private
// SQL catalog, namespace signatures, release resolver and isolation Worker.
// No network, provider credentials or public installation.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { Worker } from "node:worker_threads";
import { unpack } from "../graph/pack.mjs";
import { createRunMeter } from "../player/run-metering.mjs";
import { captureDemo, demoMeterScope, verifyDemo } from "../player/isolation/release-demo.mjs";
import { Catalog } from "../src/catalog.mjs";
import { isNamedRelease, releaseManifest, releaseNames, resolveRelease } from "../src/named-release.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { putPackage, reserve } from "../src/r2.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { signIn, verifyCompiledConnection } from "./roc-supervisor-connected.mjs";
import { catalogDb } from "./catalog-db.mjs";

const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const hex = bytes => Buffer.from(bytes).toString("hex");

function checklistWorker(progress) {
  const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: {} });
  const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
  thread.on("message", data => {
    if (data.progress) progress?.();
    adapter.onmessage({ data });
  });
  thread.on("error", err => adapter.onerror(err));
  return adapter;
}

// A second job verifies only the pinned builder archive and owned demo.
// It receives neither a catalog lease nor authority to republish a name.
export async function replayRebuild({ hit, source, authority, previous }) {
  const manifest = releaseManifest({ record: hit.record, artifact: hit.artifact, source,
    demos: [previous.demo.id] });
  assert.equal(manifest.id, previous.manifest);
  const { app } = previous.authority;
  const buildSha256 = previous.result.sha256;
  let active = true;
  const host = {
    authority, pins: new Map(), createWorker: () => checklistWorker(),
    budget: { source: "owned-rebuild", timeMs: 15_000 },
    status: (id, hash, signal, record) => active && id === app && hash === buildSha256 &&
      !signal.aborted && record === hit.record ? "active" : "revoked",
  };
  const verify = () => verifyDemo(hit, host, previous.demo.id, Buffer.from(previous.demo.script, "base64"));
  const checked = await verify();
  assert.deepEqual(checked.summary, { buildSha256, demo: previous.demo.id, steps: 2, touchCommands: 1,
    started: true, restored: true, replayed: true });
  assert.ok(checked.metering.every(row => row.fuel > 0 && row.bandwidthBytes === 0));
  active = false;
  await assert.rejects(verify(), /revoked/);
  console.log("Reinstalled signed build", hit.build, previous.archive, manifest.id, checked.summary);
}

// Exercise both an update and a first release without a placeholder.
// The source file must never become its public download or its history.
export async function checklistPublication(sourceBytes, submission = false, first = false, filename) {
  const actor = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const key = hex(await crypto.subtle.exportKey("raw", actor.publicKey));
  const publisher = "u-" + key;
  const db = catalogDb(filename);
  const catalog = new Catalog(db.sql, []);
  const listing = { namespace: publisher, name: "checklist", shards: 1 };
  const write = command => db.transactionSync(() => catalog.write({ id: publisher }, command));
  let upload;
  if (submission) {
    catalog.enablePrivateAllowances();
    const accounts = new PublisherAccounts(db);
    const { request, reader } = await signIn(accounts, actor);
    assert.equal(reader, publisher);
    upload = { accounts, storage: db, catalog, origin: new URL(request.url).origin,
      cookie: request.headers.get("cookie") };
  }
  const before = submission && !first ?
    new Uint8Array(await readFile(new URL("../../id/apps/checklist/README.md", import.meta.url))) : sourceBytes;
  if (first) {
    upload.draft = catalog.planPublication({ id: publisher }, { ...listing, kind: "app",
      description: "Keep a checklist", version: "1", primaryGenre: "productivity",
      platforms: ["Web"], topology: "local" });
  }
  const { id: app } = upload?.draft ?? write({ op: "publish", listing,
    filename: submission ? "README.md" : "main.roc", bytes: before.slice().buffer, sha256: sha(before) });

  async function publish(bytes) {
    const command = { listing: { ...listing, version: "1" },
      filename: "checklist.wasm", sha256: sha(bytes), size: bytes.length };
    if (bytes.length <= (1 << 20))
      return write({ op: "publish", ...command, bytes: bytes.slice().buffer });
    // Larger results take the regular reservation/finalization path. The
    // test bucket accepts only the full stream with its declared checksum.
    const who = { id: publisher };
    const { upload } = db.transactionSync(() => reserve(catalog, who, command));
    const origin = "https://checklist.invalid";
    const request = new Request(origin + "/package?upload=" + upload, {
      method: "PUT", body: bytes, headers: { origin,
        "content-type": "application/octet-stream", "content-length": String(bytes.length) },
    });
    return putPackage(request, catalog, db, who, {
      async put(path, stream, { sha256 }) {
        assert.equal(path, "launchpad/v1/" + upload);
        const received = new Uint8Array(await new Response(stream).arrayBuffer());
        assert.deepEqual(received, bytes);
        assert.equal(sha(received), hex(sha256));
        return { size: received.length };
      },
    });
  }

  async function verify({ hit, proof, source, archive, authority, openArchive, publishFirst, publishUpdate }) {
    const { objects, blobs } = unpack(archive);
    function archived(id) {
      const file = objects.get(id);
      assert.ok(file, "missing compiler archive object");
      return { file, bytes: blobs.get(file.hash) };
    }
    const evidence = JSON.parse(new TextDecoder().decode(archived(hit.build).bytes));
    assert.deepEqual(evidence, { record: proof.record, signature: proof.signature });
    const { recipe, result } = JSON.parse(evidence.record);
    assert.equal(recipe.app, app);
    assert.equal(recipe.publisher, publisher);
    assert.equal(recipe.source, source);
    assert.equal(recipe.sourceRoot, "checklist");
    assert.equal(recipe.options[3], "apps/checklist/web/main.roc");
    assert.equal(archived(source).file.label, recipe.options[3]);
    assert.equal(result.id, hit.artifact);
    assert.deepEqual(archived(source).bytes, sourceBytes);
    assert.deepEqual(archived(hit.artifact).bytes, hit.bytes);
    const buildSha256 = sha(hit.bytes);
    const admitted = JSON.parse(hit.record);
    assert.equal(admitted.route, "service-roc");
    assert.equal(admitted.buildSha256, buildSha256);
    assert.equal(admitted.compiler, recipe.compiler);
    assert.equal(admitted.source, sha(sourceBytes));
    assert.equal("content/raw-blake3-256." + admitted.build, hit.build);
    assert.equal(catalog.published(app, publisher, buildSha256), false);
    if (first) {
      assert.equal(catalog.one("SELECT count(*) AS n FROM releases").n, 0);
      assert.equal(catalog.one("SELECT count(*) AS n FROM release_history").n, 0);
      assert.equal((await publishFirst()).id, app);
      console.log("First Checklist release without placeholder", app);
    } else if (publishUpdate) assert.equal((await publishUpdate(hit)).id, app);
    else assert.equal((await publish(hit.bytes)).id, app);
    assert.equal(catalog.published(app, publisher, buildSha256), true);

    const registry = new NamespaceAuthority(db);
    const primary = await registry.primary(publisher);
    const namespace = primary.genesis.id;
    const name = "apps/checklist";
    const files = new Map([[hit.artifact, archived(hit.artifact)], [source, archived(source)]]);
    const delegates = new NamespaceDelegates(registry, {
      key: id => id === publisher ? key : null, ceiling: () => "public",
      exists: id => files.has(id),
    });
    const live = new AbortController();
    const receipts = [];
    const meter = createRunMeter({ ...demoMeterScope(hit.record), source: "owned-compiled", cache: "unknown" });
    let workers = 0, withdraw = false, withdrawals = 0;
    const host = {
      ...releaseNames(delegates, { home: primary.claim.event.home, ceiling: () => "public",
        eligible: (ns, path) => ns === namespace && path === name }),
      catalog, authority, pins: new Map(), releaseSignal: live.signal,
      read: id => files.get(id),
      buildEvidence: id => id === hit.build ? archived(id) : null,
      sourceAllowed: id => id === source,
      admission: id => id === hit.artifact ? hit : null,
      status: (id, hash, signal, record) => id === app && hash === buildSha256 && record === hit.record &&
        !signal.aborted && catalog.published(id, publisher, hash) ? "active" : "revoked",
      budget: { source: "owned-compiled", timeMs: 15_000 },
      observe(receipt, scope) {
        receipts.push({ receipt, pass: scope?.demoPass });
        if (scope) meter.observe(receipt, scope);
      },
      createWorker() {
        ++workers;
        return checklistWorker(() => {
          if (!withdraw) return;
          withdraw = false;
          ++withdrawals;
          db.transactionSync(() => catalog.write({ id: publisher, admin: true },
            { op: "hide", id: app, hidden: true }));
        });
      },
    };
    try {
      const actions = [
        { op: "input", participant: 1, text: "add checked Milk" },
        { op: "touch", participant: 1, text: "check checked" },
      ];
      const capture = await captureDemo(hit, host, { seed: "13", actions });
      const demo = capture.object;
      const manifest = releaseManifest({ record: hit.record, artifact: hit.artifact, source, demos: [demo.id] });
      if (publishUpdate) {
        const row = catalog.one("SELECT record FROM roc_reviews WHERE app=? AND state='published'", app);
        assert.equal(JSON.parse(row.record).manifest, manifest.id);
      }
      for (const object of [demo, manifest]) files.set(object.id, object);
      async function bind(version, target) {
        const signed = await signNamespaceAction(actor.privateKey, {
          schema: "id.namespace.action/v1", namespace, era: primary.proof.id, owner: publisher,
          actor: publisher, grant: null, at: Date.now(), nonce: crypto.randomUUID(),
          operation: "publish", path: name, version, target,
        });
        return delegates.commit(signed);
      }
      const binding = await bind("1", manifest.id);
      const query = { namespace, name, version: "1.0.0" };
      const damaged = hit.signature.slice();
      damaged[0] ^= 1;
      await assert.rejects(resolveRelease(query, { ...host,
        admission: () => ({ record: hit.record, signature: damaged }) }), /release-unavailable/);
      await assert.rejects(resolveRelease(query, { ...host, buildEvidence: () => archived(source) }),
        /release-unavailable/);
      assert.equal(workers, 3);
      const release = await resolveRelease(query, host);
      assert.ok(isNamedRelease(release));
      assert.equal(release.binding, binding.id);
      assert.equal(release.manifest, manifest.id);
      assert.equal(release.artifact, hit.artifact);
      assert.equal(release.source, source);
      assert.deepEqual((await release.readSource()).bytes, sourceBytes);
      const rehearsal = await release.checkDemo(demo.id);
      assert.deepEqual(rehearsal.summary, capture.summary);
      assert.deepEqual(rehearsal.summary, { buildSha256, demo: demo.id, steps: 2, touchCommands: 1,
        started: true, restored: true, replayed: true });
      assert.deepEqual(receipts.map(row => row.pass), ["run", "reload", "replay", "run", "reload", "replay"]);
      assert.ok(receipts.every(({ receipt }) => receipt.outcome === "complete" &&
        receipt.fuel > 0 && receipt.bandwidthBytes === 0));
      const report = meter.report();
      assert.equal(report.n, 6);
      for (const pass of ["run", "reload", "replay"]) {
        const { metrics } = report.demo[pass];
        assert.equal(metrics.firstViewMs.n, pass === "reload" ? 0 : 2);
        const stages = ["verificationMs", "instantiateMs", "initMs", "firstViewMs", "actionsMs"];
        for (const key of stages) if (key !== "firstViewMs") assert.equal(metrics[key].n, 2);
        console.log("Checklist worker stages", report.tags, pass,
          Object.fromEntries(stages.map(key => [key, metrics[key]])));
      }
      const played = await release.run({ seed: 13n, actions: [...actions, { op: "records" }, { op: "snapshot" }] });
      assert.ok(played.ok, played.reason);
      assert.ok(JSON.parse(played.results[0]).tasks.some(t => t.id === "checked" && t.text === "Milk" && t.done === true));
      assert.ok(played.results[1].length > 0);
      console.log("Verified archived build", hit.build, hit.artifact, played.metering);
      console.log("Signed Checklist rehearsal", { app, namespace, binding: binding.id, manifest: manifest.id,
        ...rehearsal.summary });

      // Withdraw mid-run on real Worker progress. No cached approval, saved
      // rehearsal result or exact historical pin may override this withdrawal.
      withdraw = true;
      await assert.rejects(release.checkDemo(demo.id), /demo-unavailable/);
      assert.equal(withdrawals, 1);
      assert.ok(release.signal.aborted && rehearsal.signal.aborted);
      assert.equal(receipts.at(-1).receipt.outcome, "revoked");
      assert.equal(catalog.published(app, publisher, buildSha256), false);
      await assert.rejects(release.run({ actions }), /release-unavailable/);
      await assert.rejects(release.readSource(), /release-unavailable/);
      await assert.rejects(resolveRelease({ ...query, pin: { binding: binding.id, target: manifest.id } }, host),
        /release-unavailable/);
      assert.equal(workers, 8);
      console.log("Withdrawn Checklist", { workers, outcome: receipts.at(-1).receipt.outcome });

      // A fresh connection must earn its own authorization. Restoring the
      // same package never revives the local player or its old rehearsal.
      function hide(hidden) {
        db.transactionSync(() => catalog.write({ id: publisher, admin: true }, { op: "hide", id: app, hidden }));
      }
      hide(false);
      assert.ok(!release.current() && rehearsal.signal.aborted);
      await verifyCompiledConnection({
        db, catalog, home: host.home, authority, app, publisher, query, source, sourceBytes, openArchive,
        artifact: hit.artifact, build: hit.build, buildSha256, actions, expected: played.results,
        demo: demo.id, summary: capture.summary, pin: { binding: binding.id, target: manifest.id },
        publication: id => files.get(id), hide,
        async advance() {
          const next = await captureDemo(hit, host, { seed: "14", actions: [
            { op: "input", participant: 1, text: "add next Bread" },
            { op: "touch", participant: 1, text: "check next" },
          ] });
          const changed = releaseManifest({ record: hit.record, artifact: hit.artifact,
            source, demos: [next.object.id] });
          for (const row of [next.object, changed]) files.set(row.id, row);
          const latest = await bind("2", changed.id);
          return { binding: latest.id, target: changed.id, demo: next.object.id };
        },
      });
      assert.equal(workers, 11);
      assert.equal(catalog.published(app, publisher, buildSha256), false);
      if (submission) {
        const history = catalog.rows("SELECT sha256 FROM release_history WHERE id=? ORDER BY seq", app);
        assert.deepEqual(history.map(row => row.sha256), first ? [buildSha256] : [sha(before), buildSha256]);
        assert.ok(!history.some(row => row.sha256 === sha(sourceBytes)));
        console.log("Private source stayed out of catalog history", history.length);
      }
      return { demo, manifest: manifest.id };
    } finally {
      live.abort("disconnected");
    }
  }
  return { app, publisher, verify, upload, close: db.close };
}
