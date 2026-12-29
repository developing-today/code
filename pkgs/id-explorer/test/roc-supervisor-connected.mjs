// Dedicated Fleet test for the owned service build. Authenticate a
// temporary reader independently of the signing publisher and builder.
import assert from "node:assert/strict";
import { once } from "node:events";
import { MessageChannel, Worker } from "node:worker_threads";
import { openConnectedRelease } from "../player/isolation/release-client.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { isNamedRelease } from "../src/named-release.mjs";
import { serveRelease } from "../src/release-service.mjs";

const stopped = signal => signal.aborted ? Promise.resolve() :
  once(signal, "abort", { signal: AbortSignal.timeout(8000) });
const refused = /release-unavailable/;
const hex = raw => Buffer.from(raw).toString("hex");

export async function signIn(accounts, keys) {
  const origin = "https://owned.invalid";
  const command = body => accounts.handle(new Request(origin + "/try/store/auth", {
    method: "POST", headers: { origin, "content-type": "application/json" }, body: JSON.stringify(body),
  }));
  keys ??= await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const id = hex(await crypto.subtle.exportKey("raw", keys.publicKey));
  const { options, ticket } = await (await command({ op: "key" })).json();
  const message = new TextEncoder().encode(options.challenge);
  const signature = hex(await crypto.subtle.sign("Ed25519", keys.privateKey, message));
  const finished = await command({ op: "finish", ticket, response: { id, signature } });
  assert.equal(finished.status, 200);
  const cookie = finished.headers.get("set-cookie").split(";")[0];
  const request = new Request(origin, { headers: { cookie } });
  const reader = (await accounts.sessionInfo(request)).id;
  assert.equal(reader, "u-" + id);
  return { reader, request };
}

export async function verifyCompiledConnection({
  db, catalog, home, authority, app, publisher, query, source, sourceBytes, openArchive,
  artifact, build, buildSha256, actions, expected, demo, summary, pin, publication, hide, advance,
}) {
  const accounts = new PublisherAccounts(db);
  const { reader, request } = await signIn(accounts);
  assert.notEqual(reader, publisher);
  const reads = [], receipts = [], sessions = [], workers = new Set();
  let starts = 0, withdrawals = 0, interrupt = false, text = false, evidence = true;
  const policy = {
    ceiling: () => "public",
    eligible: (who, namespace, name) => who === reader && namespace === query.namespace && name === query.name,
    sourceAllowed: (who, id) => text && who === reader && id === source,
    evidenceAllowed: (who, id) => evidence && who === reader && id === build,
  };
  const archive = await openArchive({
    ...policy,
    allowed: (who, row) => who === reader && row.app === app && row.publisher === publisher &&
      row.artifact === artifact && row.build === build && row.source === source && row.buildSha256 === buildSha256,
    read(who, id) {
      reads.push(id);
      return who === reader ? publication(id) : null;
    },
    status: who => who === reader && catalog.published(app, publisher, buildSha256) ? "active" : "revoked",
  });
  const runtime = {
    reader, home, authority, pins: new Map(), budget: { source: "owned-connected", timeMs: 15_000 },
    observe(receipt, scope) { receipts.push({ receipt, pass: scope?.demoPass }); },
    createWorker() {
      const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: {} });
      workers.add(thread);
      ++starts;
      const adapter = {
        postMessage: (...args) => thread.postMessage(...args),
        terminate() { workers.delete(thread); return thread.terminate(); },
      };
      thread.once("online", () => {
        if (!interrupt) return;
        interrupt = false;
        ++withdrawals;
        hide(true);
      });
      thread.on("message", data => adapter.onmessage({ data }));
      thread.on("error", error => adapter.onerror(error));
      return adapter;
    },
  };

  async function open(input, auth = request) {
    const { port1, port2 } = new MessageChannel();
    const service = serveRelease(port1, auth, {
      storage: db, accounts, home, authority, pins: runtime.pins, policy, archive,
    });
    const item = { service, client: port2 };
    sessions.push(item);
    item.release = await openConnectedRelease(port2, input, runtime);
    return item;
  }

  try {
    await assert.rejects(open(query, new Request(request.url)), refused);
    assert.deepEqual(reads, []);
    evidence = false;
    await assert.rejects(open(query), refused);
    evidence = true;
    const hidden = await open(query);
    assert.equal(hidden.release.sourceLabel, "source not available");
    await assert.rejects(hidden.release.readSource(), refused);
    hidden.release.disconnect();
    await stopped(hidden.service.signal);
    text = true;

    const floating = { namespace: query.namespace, name: query.name };
    const first = await open(floating);
    assert.equal(first.release.binding, pin.binding);
    const next = await advance();
    assert.notEqual(next.target, pin.target);
    await assert.rejects(first.release.run({ actions }), refused);
    await stopped(first.service.signal);
    const latest = await open(floating);
    assert.equal(latest.release.binding, next.binding);
    assert.equal(latest.release.manifest, next.target);
    assert.deepEqual(latest.release.demos, [next.demo]);
    latest.release.disconnect();
    await stopped(latest.service.signal);

    // Select the original release by both immutable IDs despite a newer
    // signed head. The player must recheck the evidence and replay itself.
    const historical = { ...query, pin };
    const { release, service } = await open(historical);
    assert.ok(isNamedRelease(release));
    assert.equal(release.route, "service-roc");
    assert.equal(release.binding, pin.binding);
    assert.equal(release.manifest, pin.target);
    assert.equal(release.artifact, artifact);
    assert.equal(release.buildSha256, buildSha256);
    assert.equal(release.source, source);
    assert.deepEqual((await release.readSource()).bytes, sourceBytes);
    assert.deepEqual(release.demos, [demo]);
    await assert.rejects(release.checkDemo(next.demo), /demo-unavailable/);
    await assert.rejects(release.run({ bytes: sourceBytes }), refused);
    assert.equal(starts, 0);
    const checked = await release.checkDemo(demo);
    assert.deepEqual(checked.summary, summary);
    const replay = await release.run({ replay: [], seed: 13n,
      actions: [...actions, { op: "records" }, { op: "snapshot" }] });
    assert.ok(replay.ok, replay.reason);
    assert.deepEqual(replay.results, expected);
    assert.deepEqual(replay.events, []);
    assert.deepEqual(receipts.map(row => row.pass), ["run", "reload", "replay", undefined]);
    assert.ok(receipts.every(({ receipt }) => receipt.outcome === "complete" &&
      receipt.fuel > 0 && receipt.bandwidthBytes === 0));
    assert.ok(reads.every(id => [pin.target, demo, next.target, next.demo].includes(id)));
    assert.equal(starts, 4);

    // A committed SQL withdrawal during the next worker must cross the
    // actual service port, stop execution and invalidate the rehearsal.
    interrupt = true;
    await assert.rejects(release.run({ actions }), refused);
    await stopped(service.signal);
    assert.equal(withdrawals, 1);
    assert.equal(service.signal.reason, "revoked");
    assert.ok(release.signal.aborted && checked.signal.aborted && !release.current());
    assert.equal(receipts.at(-1).receipt.outcome, "revoked");
    assert.equal(receipts.at(-1).receipt.partial, true);
    assert.equal(workers.size, 0);
    await assert.rejects(release.readSource(), refused);
    await assert.rejects(open(historical), refused);
    assert.equal(starts, 5);
    console.log("Connected compiled Checklist", { build, artifact, buildSha256, original: pin.target,
      latest: next.target, starts, replayFuel: replay.metering.fuel, withdrawals, outcome: service.signal.reason });
  } finally {
    for (const { service, release, client } of sessions) {
      release?.disconnect();
      service.disconnect();
      client.close();
    }
    for (const thread of workers) await thread.terminate();
  }
}
