// Oracles: the real device session and namespace authority, independent
// signed-receipt verification and a model grouping accepted actors by matter.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { digest } from "../graph/pack.mjs";
import { signControl, verifyControl } from "../src/namespace-control-signatures.mjs";
import { graphRecord, verifyActionReceipt } from "../src/namespace-registry.mjs";
import { origin, signIn } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const proof = n => digest(Uint8Array.of(n));
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const object = { scope: "object", id: proof(5), namespace: null };
const note = (actor, type, targets = [object], overrides = {}) => ({
  type, targets, reason: "private statement from " + actor.id,
  evidence: type === "T2" ? [{ kind: "first-publish", id: proof(2) }] : [],
  ...overrides,
});
const submit = (actor, data, overrides) => signControl(actor.keys.privateKey, {
  schema: "id.namespace.control/v1", actor: actor.actor, namespace: actor.id, era: actor.era,
  at: Date.now(), nonce: crypto.randomUUID(), operation: "request-takedown", data, ...overrides,
});

async function fixture(t) {
  const admin = await pair();
  const operator = "u-" + Buffer.from(await crypto.subtle.exportKey("raw", admin.publicKey)).toString("hex");
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import { PublisherAccounts } from "./src/identity.mjs";
      import { TakedownIntake } from "./src/takedown-intake.mjs";
      import { TakedownPolicy } from "./src/takedown-policy.mjs";
      import { descriptor, digest, unpack } from "./graph/pack.mjs";
      import { loadBatch } from "./graph/batch.mjs";
      const proof = n => digest(Uint8Array.of(n));
      const wall = Date.now;
      let offset = 0;
      Date.now = () => wall() + offset;
      export class CatalogFixture {
        constructor(state) {
          this.accounts = new PublisherAccounts(state.storage);
          this.intake = new TakedownIntake(this.accounts, {
            // Only this fixture issues device-key accounts exclusively.
            key: id => id.slice(2),
            operator: id => id === "${operator}" && !this.demoted,
            ceiling: () => this.restricted ? "internal" : "private",
            goodStanding: () => !this.badStanding,
            objectOwner: () => this.owner ?? "${operator}",
            ongoingFraud: () => this.fraud ? { proof: proof(38), expires: Date.now() + 120000 } : null,
            publicText: text => text === "reviewed",
            publicTarget: target => ({ ...target, username: "target-account",
              classification: this.sealed === target.id ? "internal" : "public" }),
            publicSpelling: () => "public-label",
            newTakedownEvidence: (actor, target, decision, refs) =>
              refs.find(ref => ref.id === proof(55))?.id,
            disputeEvidence: (actor, namespace, evidence, ground) =>
              ground === "takedown" && [proof(12),proof(13),proof(14)].includes(evidence),
            newEvidence: (id, evidence) => evidence === proof(14),
            reconsider: () => proof(42),
            pervasive: () => this.pervasive ? proof(66) : null,
            subject: target => target.id !== proof(99) &&
              { ...target, proof: proof(3), classification: target.id === proof(7) ? "private" : "public" },
            evidence: item => item.id !== proof(99) && {
              ...item, proof: item.id, classification: item.id === proof(4) ? "private" : "internal",
            },
            assess: event => {
              const ref = event.data.evidence.find(item => item.id === proof(2) && item.kind === "first-publish" ||
                item.id === proof(1) && item.kind === "provenance");
              return { matter: event.data.targets[0].id === proof(77) ? proof(77) : proof(40), grounds: proof(41),
                classification: "internal", tier: ref?.kind ?? "statement",
                basis: ref?.id, credible: event.data.reason !== "unassessed" };
            },
          });
          this.policy = new TakedownPolicy(this.accounts.namespaces);
        }
        async fetch(request) {
          const path = new URL(request.url).pathname;
          if (path === "/try/store/auth") return this.accounts.handle(request);
          const session = await this.accounts.sessionInfo(request);
          const { op, value, interrupt } = await request.json();
          const authority = this.accounts.namespaces;
          if (op === "id") {
            const primary = await authority.primary(session.id);
            return Response.json({ id: primary.genesis.id, era: primary.proof.id, home: primary.claim.event.home });
          }
          if (op === "model") {
            return Response.json({ freezes: authority.sql("SELECT COUNT(*) AS n FROM namespace_freeze")[0].n,
              count: authority.sql("SELECT COUNT(*) AS n FROM takedown_filings")[0].n });
          }
          if (op === "immutable") {
            const blocked = [];
            for (const sql of ["UPDATE takedown_filings SET actor='other'", "DELETE FROM takedown_filings"]) {
              try { authority.sql(sql); }
              catch (error) {
                if (!error.message.includes("immutable filing")) throw error;
                blocked.push(sql.split(" ")[0]);
              }
            }
            return Response.json(blocked);
          }
          // Fault injection is confined to this test worker.
          const original = authority.attestAction;
          const change = () => {
            if (interrupt === "logout")
              authority.sql("DELETE FROM web_sessions WHERE hash=?", session.sessionHash);
            if (interrupt === "switch") {
              this.accounts.links.join(session.root, "${operator}");
              this.accounts.links.choose(session.sessionHash, session.root, "${operator}");
            }
            if (interrupt === "standing") this.badStanding = true;
            if (interrupt === "demote") this.demoted = true;
            if (interrupt === "scope") this.pervasive = false;
            if (interrupt === "fraud") this.fraud = false;
            if (interrupt === "ceiling") this.restricted = true;
          };
          if (interrupt) authority.attestAction = async (...args) => {
            const result = await original.call(authority, ...args);
            change();
            return result;
          };
          try {
            if (op === "restrict") this.restricted = value;
            else if (op === "demote") this.demoted = value;
            else if (op === "queue") return Response.json(await this.intake.queue(request, value));
            else if (op === "reports") return Response.json(await this.intake.reports(request, value.id, value.page));
            else if (op === "file") return Response.json(await this.intake.file(request, value));
            else if (op === "decide") return Response.json(await this.intake.decide(request, value));
            else if (op === "clock") offset = value;
            else if (op === "fraud") this.fraud = value;
            else if (op === "owner") this.owner = value;
            else if (op === "seal") this.sealed = value;
            else if (op === "pending") return Response.json(await this.intake.pending(request, value));
            else if (op === "moderate") return Response.json(await this.intake.moderate(request, value));
            else if (op === "log") return Response.json(this.intake.publicLog(value));
            else if (op === "review") return Response.json(await this.intake.review(request, value));
            else if (op === "reviews") return Response.json(await this.intake.reviews(request, value.id, value.page));
            else if (op === "notices") return Response.json(await this.intake.notices(request, value));
            else if (op === "dispute") return Response.json(authority.sql(
              "SELECT case_id,namespace,status,freeze,round,deadline FROM namespace_disputes WHERE case_id=?", value)[0]);
            else if (op === "history") return Response.json(await this.intake.decisions(request, value.id, value.page));
            else if (op === "pervasive") this.pervasive = value;
            else if (op === "inspect") return Response.json(this.policy.inspect(value));
            else if (op === "publishable")
              return Response.json(this.policy.canPublish(value, row => row.denied !== true));
            else if (op === "rank") {
              const { namespace } = value;
              const row = { ...value, kind: "record", name: "notes", version: "1", created: 1, era: proof(9),
                signals: { home: "a".repeat(64), asOf: 1, era: proof(9), namespace, canonical: false,
                  classification: "public", claimClass: "standard" } };
              return Response.json(this.policy.rank({ namespace, name: "notes" }, [row],
                { asOf: 1, mode: "live", admit: () => true }));
            } else if (op === "bytes") return Response.json(await this.bytes());
            return Response.json({});
          } catch (error) {
            if (error.message !== "takedown-intake-refused" && error.code !== "dispute") throw error;
            return Response.json({ refused: true });
          } finally { authority.attestAction = original; }
        }
        async bytes() {
          const files = [5, 6].map(id => ({ kind: "file", format: "bytes", size: 1, label: "item " + id,
            hash: proof(id), sources: [] }));
          const objects = new Map(files.map(file => [descriptor(file), file]));
          const blobs = new Map(files.map((file, i) => [file.hash, Uint8Array.of(i + 5)]));
          const link = { kind: "link", from: descriptor(files[0]), to: descriptor(files[1]), relation: "next", note: "" };
          const property = { kind: "property", subject: descriptor(link), key: "label", value: "next" };
          for (const item of [link, property]) objects.set(descriptor(item), item);
          const packed = unpack(this.policy.pack({ objects, blobs }, true));
          const items = files.map((file, i) => ({ id: "i" + i, priority: "soon", args: { ref: descriptor(file) } }));
          const policy = "catalog", authorize = () => true, reads = [];
          const result = await loadBatch({ items, store: new Map(), policy, authorize,
            send: body => this.policy.batch(body, { policy, authorize, resolve: args => ({
              status: "ok", object: args.ref, file: objects.get(args.ref),
            }), source: row => { reads.push(row.hash); return blobs.get(row.hash); } }),
          });
          const held = { eligible: true, safe: true, held: true, publishable: true, retracted: false };
          return { packed: packed.objects.size, hashes: [...packed.blobs.keys()].sort(), reads,
            statuses: result.items.map(item => item.status),
            local: this.policy.local(descriptor(files[0]), held, files[0].hash) };
        }
      }
      export default {
        fetch(request, env) { return env.STORE.get(env.STORE.idFromName("catalog")).fetch(request); },
      };
    ` },
    bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:*"],
  });
  const path = await mkdtemp(join(tmpdir(), "id-intake-"));
  let runtime;
  t.after(async () => {
    try { await runtime?.dispose(); } finally { await rm(path, { recursive: true, force: true }); }
  });
  async function restart() {
    await runtime?.dispose();
    const options = { cf: {}, resourcePersistencePath: path, isolatedResourcePersistencePath: path,
      durableObjectsPersist: path, workers: [{
        name: "intake-fixture", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "catalog.mjs", contents: outputFiles[0].text }],
        durableObjects: { STORE: { className: "CatalogFixture", useSQLite: true } },
      }] };
    runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await runtime.ready;
  }
  async function send(user, op, value = {}, interrupt, site = origin) {
    const response = await runtime.dispatchFetch(origin + "/fixture", {
      method: "POST", headers: { cookie: user?.cookie ?? "", origin: site },
      body: JSON.stringify({ op, value, interrupt }),
    });
    if (!response.ok) assert.fail(response.status + " " + await response.text());
    return response.json();
  }
  async function login(keys) {
    const user = await signIn(runtime, keys);
    return { ...user, keys, ...await send(user, "id") };
  }
  await restart();
  return { send, restart, login, operator: await login(admin), a: await login(await pair()), b: await login(await pair()) };
}

test("workerd: four report types, one merged matter, immutable signatures, private queue after restart", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  const targets = [
    { scope: "binding", id: proof(6), namespace: a.id },
    { scope: "name", id: proof(8), namespace: a.id },
    { scope: "namespace-resolution", id: a.id, namespace: a.id },
  ];
  const cases = [
    [a, note(a, "T1", [object], { evidence: [{ kind: "provenance", id: proof(1) }] }), "provenance"],
    [b, note(b, "T2", [object, targets[0]]), "first-publish"],
    [a, note(a, "T3", targets), "ownership"],
    [b, note(b, "T4"), "statement"],
  ];
  const expected = new Map();
  for (const [actor, data, tier] of cases) {
    const signed = await submit(actor, data);
    const saved = await send(actor, "file", signed);
    assert.deepEqual(Object.keys(saved), ["id"]);
    assert.deepEqual(await send(actor, "file", signed), saved);
    expected.set(saved.id, { actor, tier, signed });
  }
  assert.deepEqual(await send(operator, "immutable"), ["UPDATE", "DELETE"]);
  await restart();
  assert.deepEqual(await send(a, "queue"), { refused: true });
  const queue = await send(operator, "queue");
  assert.equal(queue.length, 1);
  const [summary] = queue;
  assert.equal(summary.accuser, a.actor);
  assert.equal(summary.filings, 4);
  assert.equal(summary.classification, "internal");
  assert.equal(JSON.stringify(summary).includes("private statement"), false);
  assert.deepEqual(await send(a, "reports", summary), { refused: true });
  const first = await send(operator, "reports", { id: summary.id, page: { limit: 2 } });
  assert.deepEqual(first.ladder, ["provenance", "first-publish", "statement", "ownership"]);
  const second = await send(operator, "reports", { id: summary.id, page: { after: first.reports.at(-1).seq } });
  for (const row of [...first.reports, ...second.reports]) {
    const { actor, tier, signed } = expected.get(row.id);
    assert.equal(row.accuser, actor.actor);
    assert.equal(row.review.tier, tier);
    assert.equal(row.review.credible, true);
    assert.deepEqual(row.signed, signed);
    assert.ok(await verifyControl(actor.keys.publicKey, row.signed));
    assert.ok(await verifyActionReceipt(row.receipt, actor.home));
    assert.equal(row.receipt.event.action, graphRecord({ schema: "id.takedown.request/v1", signed }).id);
    assert.equal(row.receipt.event.chain, graphRecord({ schema: "id.takedown.assessment/v1", review: row.review }).id);
    expected.delete(row.id);
  }
  assert.equal(expected.size, 0);
  assert.deepEqual(await send(operator, "model"), { freezes: 0, count: 4 });

  // New private evidence raises the visibility floor for the whole matter.
  await send(a, "file", await submit(a, note(a, "T4", [{ ...object, id: proof(7) }])));
  assert.equal((await send(operator, "queue"))[0].classification, "private");
  await send(operator, "restrict", true);
  assert.deepEqual(await send(operator, "queue"), []);
  assert.deepEqual(await send(operator, "reports", summary), { refused: true });
  await send(operator, "restrict", false);
  await send(operator, "demote", true);
  assert.deepEqual(await send(operator, "queue"), { refused: true });
});

test("workerd: standing, exact typed targets, reasons, account keys and private evidence fail closed", async t => {
  const { a, b, operator, send } = await fixture(t);
  const signed = await submit(a, note(a, "T4"));
  const refused = { refused: true };
  assert.deepEqual(await send(null, "file", signed), refused);
  assert.deepEqual(await send(b, "file", signed), refused);
  assert.deepEqual(await send(a, "file", signed, null, "https://other.test"), refused);
  assert.deepEqual(await send(a, "file", { ...signed, signature: "00".repeat(64) }), refused);
  assert.deepEqual(await send(a, "file", await submit({ ...a, keys: b.keys }, note(a, "T4"))), refused);
  const malformed = [
    note(a, "T0"), note(a, "T2", [object], { evidence: [] }),
    note(a, "T2", [object], { evidence: [{ kind: "first-publish", id: proof(77) }] }),
    note(a, "T3", [{ scope: "name", namespace: b.id, id: proof(6) }]),
    note(a, "T3"), note(a, "T4", [object, object]), note(a, "T1", []),
    note(a, "T4", [{ ...object, scope: "account" }]), note(a, "T1", [{ ...object, id: proof(99) }]),
    note(a, "T4", [object], { reason: " " }), note(a, "T1", [object], { reason: "x".repeat(2049) }),
    note(a, "T4", [object], { credible: true }), note(a, "T1", [object], { matter: proof(40) }),
    note(a, "T1", [object], { evidence: [{ kind: "support", id: "https://other.test/" }] }),
    note(a, "T1", [object], { evidence: [{ kind: "support", id: proof(99) }] }),
  ];
  for (const data of malformed) assert.deepEqual(await send(a, "file", await submit(a, data)), refused);
  assert.deepEqual(await send(a, "file", await submit(a, note(a, "T1"), { era: b.era })), refused);
  await send(operator, "restrict", true);
  const sealed = note(a, "T4", [object], { evidence: [{ kind: "support", id: proof(4) }] });
  assert.deepEqual(await send(a, "file", await submit(a, sealed)), refused);
  assert.deepEqual(await send(a, "file", await submit(a, note(a, "T1", [{ ...object, id: proof(7) }]))), refused);
  await send(operator, "restrict", false);
  assert.deepEqual(await send(a, "file", signed, "logout"), refused);
  assert.deepEqual(await send(b, "file", await submit(b, note(b, "T1")), "switch"), refused);
  assert.deepEqual(await send(operator, "file", await submit(operator, note(operator, "T4")), "standing"), refused);
  assert.deepEqual(await send(operator, "model"), { freezes: 0, count: 0 });
});

test("workerd: duplicate delivery plus altered-nonce reuse follows the unique filing model", async t => {
  const { a, b, operator, send } = await fixture(t);
  const signed = await submit(a, note(a, "T4"));
  const results = await Promise.all(Array.from({ length: 6 }, () => send(a, "file", signed)));
  assert.ok(results[0].id);
  assert.ok(results.every(result => result.id === results[0].id));
  const reuse = await submit(a, note(a, "T1"), { nonce: signed.event.nonce });
  assert.deepEqual(await send(a, "file", reuse), { refused: true });
  const report = await submit(b, note(b, "T1", [{ ...object, id: proof(77) }], { reason: "unassessed" }));
  await send(b, "file", report);
  const first = await send(operator, "queue", { limit: 1 });
  const next = await send(operator, "queue", { after: first[0].seq, limit: 1 });
  assert.equal(first.length, 1);
  assert.equal(next.length, 1);
  assert.notEqual(first[0].id, next[0].id);
  assert.equal((await send(operator, "reports", next[0])).reports[0].review.credible, false);
  assert.deepEqual(await send(operator, "model"), { freezes: 0, count: 2 });
});

test("workerd: generated filings match a per-matter union and maximum classification model", async t => {
  const { a, b, operator, send } = await fixture(t);
  let seed = 32529;
  const draw = n => (seed = Math.imul(seed, 1664525) + 1013904223 >>> 0) >>> (32 - n);
  const model = new Map();
  for (let i = 0; i < 48; i++) {
    const actor = draw(1) ? a : b;
    const id = [5, 7, 8, 77][draw(2)];
    const attachment = draw(3) === 0;
    const data = note(actor, draw(1) ? "T1" : "T4", [{ ...object, id: proof(id) }], {
      evidence: attachment ? [{ kind: "support", id: proof(4) }] : [],
    });
    const signed = await submit(actor, data);
    const saved = await send(actor, "file", signed);
    assert.ok(saved.id);
    if (draw(1)) assert.deepEqual(await send(actor, "file", signed), saved);
    const matter = id === 77 ? 77 : 40;
    if (!model.has(matter)) model.set(matter, { accuser: actor.actor, filings: 0, classification: "internal" });
    const row = model.get(matter);
    row.filings++;
    if (id === 7 || attachment) row.classification = "private";
    const rows = await send(operator, "queue");
    assert.deepEqual(rows.map(({ accuser, filings, classification }) => ({ accuser, filings, classification })),
      [...model.values()]);
  }
  assert.deepEqual(await send(operator, "model"), { freezes: 0, count: 48 });
});

const decision = (operator, filing, item, overrides = {}, envelope = {}) =>
  submit(operator, { filing, item, state: "suspended", prior: null, rationale: "abusive-content",
    reason: "private operator determination", ...overrides }, { operation: "decide-takedown", ...envelope });

const named = a => [
  { scope: "binding", id: proof(6), namespace: a.id },
  { scope: "name", id: proof(8), namespace: a.id },
  { scope: "namespace-resolution", id: a.id, namespace: a.id },
];

test("workerd: credible T4 annotates, explicit signed object suspension gates batch, pack and exact replay", async t => {
  const { a, operator, send, restart } = await fixture(t);
  const { id } = await send(a, "file", await submit(a, note(a, "T4")));
  const lookup = { target: object.id };
  const annotation = { scope: "object", state: "annotated", rationale: "abusive-content", label: "under takedown review" };
  assert.deepEqual(await send(a, "inspect", lookup), {
    resolution: "allow", withheld: false, eligible: true, takedowns: [annotation],
  });
  const allowed = await send(a, "bytes");
  assert.equal(allowed.packed, 4);
  assert.deepEqual(allowed.reads, [proof(5), proof(6)]);
  const command = await decision(operator, id, 0, { rationale: "fraud-deception" });
  const saved = await send(operator, "decide", command);
  assert.ok(saved.id);
  assert.deepEqual(await send(operator, "decide", command), saved);
  await restart();
  assert.deepEqual(await send(a, "inspect", lookup), {
    resolution: "withhold-object", withheld: true, eligible: false,
    takedowns: [{ scope: "object", state: "suspended", rationale: "fraud-deception" }],
  });
  assert.deepEqual(await send(a, "bytes"), {
    packed: 1, hashes: [proof(6)], reads: [proof(6)], statuses: ["denied-by-classification", "ok"],
    local: { eligible: true, held: true, safe: true, retracted: true, publishable: false },
  });
  const lift = await decision(operator, id, 0, { state: "clear", prior: saved.id, rationale: "not-substantiated" });
  assert.ok((await send(operator, "decide", lift)).id);
  assert.deepEqual(await send(a, "bytes"), allowed);
  assert.deepEqual(await send(a, "history", { id }), { refused: true });
  const { decisions } = await send(operator, "history", { id });
  assert.deepEqual(decisions.map(row => row.signed), [command, lift]);
  for (const row of decisions) {
    assert.equal(row.operator, operator.actor);
    assert.ok(await verifyActionReceipt(row.receipt, operator.home));
    assert.ok(await verifyControl(operator.keys.publicKey, row.signed));
    assert.equal(row.receipt.event.action, graphRecord({ schema: "id.takedown.operator/v1", signed: row.signed }).id);
    assert.equal(row.receipt.event.chain, graphRecord({ schema: "id.takedown.assessment/v1", review: row.review }).id);
  }
});

test("workerd: binding, name and owner namespace restrictions compose independently before ranking", async t => {
  const { a, operator, send } = await fixture(t);
  const { id } = await send(a, "file", await submit(a, note(a, "T3", named(a))));
  const row = { target: object.id, namespace: a.id, binding: proof(6), nameId: proof(8) };
  const direct = { target: row.target };
  assert.equal(await send(a, "publishable", [direct, row]), true);
  assert.equal(await send(a, "publishable", [{ ...row, denied: true }]), false);
  const ranked = await send(a, "rank", row);
  assert.equal(ranked.winner.target, object.id);
  assert.equal(ranked.trace.takedowns.length, 3);
  const current = [];
  for (const [item, action] of ["skip-binding", "unresolved-name", "unresolved-namespace"].entries()) {
    const { id: prior } = await send(operator, "decide", await decision(operator, id, item));
    assert.ok(prior);
    current.push(prior);
    assert.equal((await send(a, "inspect", row)).resolution, action);
    assert.equal((await send(a, "rank", row)).winner, null);
    assert.equal(await send(a, "publishable", [direct, row]), false);
    assert.equal(await send(a, "publishable", [direct]), true);
    assert.equal((await send(a, "inspect", { target: row.target })).eligible, true);
    const alternate = { ...row, binding: proof(10), nameId: proof(11) };
    assert.equal((await send(a, "inspect", alternate)).eligible, item !== 2);
  }
  const { decisions } = await send(operator, "history", { id });
  assert.deepEqual(decisions.map(row => row.review.basis), ["ownership", "ownership", "ownership"]);
  for (const item of [0, 2, 1]) {
    assert.ok((await send(operator, "decide", await decision(operator, id, item, {
      state: "clear", prior: current[item],
    }))).id);
    assert.equal((await send(a, "inspect", row)).eligible, item === 1);
  }
  assert.deepEqual((await send(a, "rank", row)).trace.takedowns, []);
  assert.equal(await send(a, "publishable", [direct, row]), true);
  assert.deepEqual(await send(a, "model"), { freezes: 0, count: 1 });
});

test("workerd: no foreign authority, unsigned rationale, stale scope proof or T4 namespace suspension", async t => {
  const { a, b, operator, send } = await fixture(t);
  const ns = [named(a)[2]], refused = { refused: true };
  const { id } = await send(b, "file", await submit(b, note(b, "T1", ns)));
  const apply = async (user, changes = {}, interrupt) =>
    send(user, "decide", await decision(user, id, 0, changes), interrupt);
  assert.deepEqual(await apply(operator), refused);
  await send(operator, "pervasive", true);
  const t4 = await send(b, "file", await submit(b, note(b, "T4", ns)));
  assert.deepEqual(await send(operator, "decide", await decision(operator, t4.id, 0)), refused);
  assert.deepEqual(await apply(a), refused);
  for (const changes of [{ rationale: "unsupported" }, { reason: " " }, { state: "ban" },
    { evidence: proof(66) }, { prior: proof(36) }, { item: 1 }, { filing: proof(90) }])
    assert.deepEqual(await apply(operator, changes), refused);
  const forged = await decision(operator, id, 0);
  assert.deepEqual(await send(operator, "file", forged), refused);
  assert.deepEqual(await send(operator, "decide", { ...forged, signature: "0".repeat(128) }), refused);
  assert.deepEqual(await apply(operator, {}, "demote"), refused);
  await send(operator, "demote", false);
  assert.deepEqual(await apply(operator, {}, "scope"), refused);
  assert.deepEqual((await send(operator, "history", { id })).decisions, []);
  await send(operator, "pervasive", true);
  assert.ok((await apply(operator)).id);
  assert.deepEqual(await apply(operator, { state: "clear" }), refused);
  const history = await send(operator, "history", { id });
  assert.equal(history.decisions.length, 1);
  assert.equal(history.decisions[0].review.basis, "pervasive");
  assert.equal(history.decisions[0].review.evidence, proof(66));
});

test("workerd: competing operator commands, sealed cases and independent filings follow the active-set model", async t => {
  const { a, b, operator, send } = await fixture(t);
  const lookup = { target: proof(7) };
  const file = async actor => send(actor, "file", await submit(actor, note(actor, "T1",
    [{ ...object, id: lookup.target }], { reason: "unassessed" })));
  const one = await file(a), two = await file(b);
  assert.deepEqual((await send(a, "inspect", lookup)).takedowns, []);
  assert.deepEqual(await send(operator, "decide", await decision(operator, one.id, 0), "ceiling"), { refused: true });
  await send(operator, "restrict", false);
  const active = new Map();
  for (const { id } of [one, two]) {
    const commands = await Promise.all(["misattribution", "impersonation"].map(rationale =>
      decision(operator, id, 0, { rationale })));
    const results = await Promise.all(commands.map(command => send(operator, "decide", command)));
    const winners = results.filter(result => result.id);
    assert.equal(winners.length, 1);
    active.set(id, winners[0].id);
  }
  for (const [id, prior] of active) {
    const signed = await decision(operator, id, 0, { state: "clear", prior });
    assert.ok((await send(operator, "decide", signed)).id);
    active.delete(id);
    assert.equal((await send(a, "inspect", lookup)).withheld, active.size !== 0);
  }
});

test("workerd: generated scope transitions match the maximum effect of independent filings", async t => {
  const { a, b, operator, send } = await fixture(t);
  const rows = [];
  for (const actor of [a, b, a]) {
    const { id } = await send(actor, "file", await submit(actor, note(actor, "T4")));
    rows.push({ id, prior: null, state: "annotated" });
  }
  let seed = 32530;
  const draw = n => (seed = Math.imul(seed, 1664525) + 1013904223 >>> 0) % n;
  const states = ["clear", "annotated", "suspended"];
  for (let i = 0; i < 36; i++) {
    const row = rows[draw(rows.length)];
    const state = states[(states.indexOf(row.state) + 1 + draw(2)) % states.length];
    const signed = await decision(operator, row.id, 0, { state, prior: row.prior });
    const saved = await send(operator, "decide", signed);
    assert.ok(saved.id);
    row.state = state;
    row.prior = saved.id;
    const actual = await send(a, "inspect", { target: object.id });
    assert.equal(actual.withheld, rows.some(row => row.state === "suspended"));
    assert.deepEqual(actual.takedowns.map(mark => mark.state).sort(),
      [...new Set(rows.map(row => row.state).filter(state => state !== "clear"))].sort());
  }
});

// Oracle: one owner inbox record per grant, authenticated by the operator
// event, plus the shared #32494 dispute state and its fourteen-day clock.
const review = (actor, decision, prior, action, details = {}, offset = 0) =>
  submit(actor, { decision, prior, action, details }, { operation: "review-takedown", at: Date.now() + offset });

test("workerd: signed grant and delayed fraud notice persist until operator send, with no reporter exposure", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  const denied = { refused: true };
  await send(operator, "owner", b.actor);
  const filing = await send(a, "file", await submit(a, note(a, "T1")));
  const { id } = await send(operator, "decide", await decision(operator, filing.id, 0,
    { rationale: "fraud-deception" }, { operation: "grant-takedown" }));
  const pending = { pending: true };
  assert.equal((await send(operator, "notices", pending))[0].owner, b.actor);
  assert.deepEqual(await send(b, "notices", pending), denied);
  assert.deepEqual(await send(b, "notices"), []);
  const until = Date.now() + 60_000;
  const delay = await review(operator, id, id, "delay", { reason: "active diversion", until });
  assert.deepEqual(await send(operator, "review", delay), denied);
  await send(operator, "fraud", true);
  assert.deepEqual(await send(operator, "review", delay, "fraud"), denied);
  await send(operator, "fraud", true);
  const saved = await send(operator, "review", delay);
  assert.ok(saved.id);
  assert.equal((await send(operator, "notices", pending))[0].due, until);
  const again = await review(operator, id, saved.id, "delay", { reason: "active diversion", until });
  assert.deepEqual(await send(operator, "review", again), denied);
  await restart();
  assert.deepEqual(await send(a, "review", await review(a, id, saved.id, "send")), denied);
  const sendNow = await review(operator, id, saved.id, "send");
  const sent = await send(operator, "review", sendNow);
  assert.ok(sent.id);
  assert.deepEqual(await send(operator, "review", sendNow), sent);
  assert.deepEqual(await send(operator, "notices", pending), []);
  assert.deepEqual(await send(a, "notices"), []);
  const inbox = await send(b, "notices");
  assert.equal(inbox.length, 1);
  assert.equal(inbox[0].sent, sent.id);
  assert.deepEqual(inbox[0].target, object);
  assert.match(inbox[0].instructions, /counter-notice/);
  for (const hidden of [a.actor, "active diversion", "private operator", proof(38)])
    assert.equal(JSON.stringify(inbox).includes(hidden), false);
});

test("workerd: counter keeps suspension, temporary lift is explicit, dismissal and one appeal drive restoration", async t => {
  let { a, b, operator, send, login } = await fixture(t);
  const denied = { refused: true };
  await send(operator, "owner", b.actor);
  const filing = await send(a, "file", await submit(a, note(a, "T4")));
  const { id } = await send(operator, "decide", await decision(operator, filing.id, 0));
  let prior = id, offset = 0;
  const act = async (user, action, details = {}, ok = true) => {
    const signed = await review(user, id, prior, action, details, offset);
    const result = await send(user, "review", signed);
    if (!ok) return assert.deepEqual(result, denied);
    assert.ok(result.id, action);
    prior = result.id;
    return result.id;
  };
  const advance = async days => {
    offset += days * 86400000;
    await send(operator, "clock", offset);
    b = await login(b.keys);
    operator = await login(operator.keys);
  };
  const state = () => send(operator, "inspect", { target: object.id });
  await act(operator, "send");
  await act(a, "counter", { evidence: proof(12) }, false);
  const counter = await act(b, "counter", { evidence: proof(12) });
  const screen = { accepted: true, rationale: "reviewed" };
  await act(operator, "screen", screen);
  assert.equal((await state()).withheld, true);
  const row = await send(operator, "dispute", counter);
  assert.equal(row.namespace, id);
  assert.equal(row.status, "evidence");
  assert.equal(row.freeze, "none");
  await act(operator, "decide-lift", { approve: true, reason: "verified" }, false);
  await act(b, "request-lift", { reason: "supporting record" });
  assert.equal((await state()).withheld, true);
  await act(operator, "decide-lift", { approve: true, reason: "verified" });
  assert.equal((await state()).takedowns[0].state, "annotated");
  await act(b, "evidence", { evidence: proof(13) });
  const dismiss = { outcome: "dismiss", rationale: "reviewed" };
  await act(operator, "decide", dismiss, false);
  await act(operator, "extend", { rationale: "reviewed" });
  await act(operator, "extend", { rationale: "reviewed" }, false);
  assert.equal((await send(operator, "dispute", counter)).deadline - row.deadline, 14 * 86400000);
  await advance(29);
  await act(operator, "decide", dismiss);
  assert.equal((await state()).withheld, true);
  await act(b, "appeal", { evidence: proof(12) }, false);
  await act(b, "appeal", { evidence: proof(14) });
  await act(operator, "screen", screen);
  await advance(15);
  await act(operator, "decide", { outcome: "restore", rationale: "reviewed" });
  assert.deepEqual((await state()).takedowns, []);
  assert.equal((await send(operator, "bytes")).packed, 4);
  assert.equal((await send(operator, "dispute", counter)).round, 1);
  await act(b, "appeal", { evidence: proof(14) }, false);
  const events = await send(operator, "reviews", { id, page: { limit: 16 } });
  assert.equal(events.reviews.at(-1).dispute, counter);
  assert.equal(events.reviews.at(-1).reconsidered, proof(42));
  assert.equal(events.reviews.at(-1).effect, "clear");
  assert.equal(events.reviews.length, 11);
  const log = (await send(null, "log")).cases[0].entries;
  assert.deepEqual(log.map(entry => entry.action), ["suspended", "temporary-lift", "confirmed", "restored"]);
  assert.equal(log.at(-1).status, "reversed-on-appeal");
  assert.equal(log.at(-1).original, id);
  assert.deepEqual(await send(operator, "model"), { freezes: 0, count: 1 });
});

const moderate = (actor, operation, data) =>
  submit(actor, { ...data, reason: "private operator rationale" }, { operation });

test("workerd: decision log groups adjudicated items and redacts names, private evidence and accusers", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  const rejected = { refused: true }, empty = { cases: [], after: null };
  const targets = [object, named(a)[1]];
  const first = await send(a, "file", await submit(a, note(a, "T4", [targets[0]])));
  const second = await send(b, "file", await submit(b, note(b, "T1", [targets[1]])));
  assert.deepEqual(await send(null, "log"), empty);
  const d1 = await send(operator, "decide", await decision(operator, first.id, 0));
  const d2 = await send(operator, "decide", await decision(operator, second.id, 0, { rationale: "misattribution" }));
  const rows = await send(null, "log");
  assert.equal(rows.cases.length, 1);
  const [{ caseId, entries }] = rows.cases;
  assert.deepEqual(entries.map(entry => entry.hash), targets.map(target => target.id));
  assert.deepEqual(entries.map(entry => entry.provenance), [d1.id, d2.id]);
  assert.deepEqual(entries.map(entry => entry.reason), ["Abusive content", "Misattribution"]);
  for (const { id, ...event } of entries) {
    assert.equal(event.username, "target-account");
    assert.equal(id, graphRecord({ schema: "id.takedown.transparency/v1", event }).id);
  }
  for (const hidden of [a.actor, b.actor, operator.actor, "private", "public-label", "evidence", "accuser"])
    assert.equal(JSON.stringify(rows).includes(hidden), false);
  assert.deepEqual((await send(null, "log", { caseId, after: d1.id })).cases[0].entries, [entries[1]]);
  const change = async (actor, mode, prior = d2.id) => send(actor, "moderate", await moderate(actor,
    "set-takedown-publicity", { caseId, mode, prior }));
  assert.deepEqual(await change(b, "anonymize"), rejected);
  assert.deepEqual(await change(operator, "include-accuser"), rejected);
  assert.deepEqual(await change(operator, "show-string"), rejected);
  assert.deepEqual(await change(operator, "anonymize", d1.id), rejected);
  await send(operator, "seal", object.id);
  const filtered = await send(null, "log", { limit: 1 });
  assert.deepEqual(filtered.cases[0].entries, [entries[1]]);
  assert.equal(filtered.after, d2.id);
  await send(operator, "seal", null);
  const action = await change(operator, "anonymize");
  assert.ok(action.id);
  await restart();
  const redacted = (await send(null, "log")).cases[0].entries;
  assert.equal(redacted.at(-1).action, "anonymize");
  assert.equal(JSON.stringify(redacted).includes("target-account"), false);
  assert.equal(redacted.length, 3);
  await send(b, "file", await submit(b, note(b, "T1", [{ ...object, id: proof(7) }])));
  assert.deepEqual(await send(null, "log"), empty);
  assert.deepEqual(await send(null, "log", { caseId }), empty);
});

test("workerd: findings silence interim annotations and then require an operator screen before opening", async t => {
  const { a, operator, send, restart } = await fixture(t);
  const denied = { refused: true };
  const file = async n => send(a, "file", await submit(a, note(a, "T1", [{ ...object, id: proof(n) }])));
  const find = async (filing, rationale) => send(operator, "decide", await decision(operator,
    filing.id, 0, { state: "clear", rationale }, { operation: "find-bad-faith" }));
  const one = await file(5);
  assert.ok((await find(one, "bad-faith")).id);
  const two = await file(6);
  assert.deepEqual((await send(a, "inspect", { target: proof(6) })).takedowns, []);
  assert.ok((await find(two, "not-substantiated")).id);
  const held = await file(77);
  assert.deepEqual(Object.keys(held), ["id"]);
  await restart();
  assert.equal((await send(operator, "queue")).length, 1);
  assert.deepEqual(await send(a, "pending"), denied);
  const [pending] = await send(operator, "pending");
  assert.equal(pending.accuser, a.actor);
  assert.equal(pending.id, held.id);
  assert.equal((await send(operator, "model")).count, 2);
  const screen = async (user, filing, accepted) => moderate(user, "screen-takedown", { filing, accepted });
  assert.deepEqual(await send(a, "moderate", await screen(a, held.id, true)), denied);
  const approval = await screen(operator, held.id, true);
  assert.deepEqual(await send(operator, "moderate", approval, "demote"), denied);
  await send(operator, "demote", false);
  const result = await send(operator, "moderate", approval);
  assert.ok(result.id);
  assert.deepEqual(await send(operator, "moderate", approval), result);
  assert.deepEqual(await send(operator, "pending"), []);
  assert.equal((await send(operator, "queue")).length, 2);
  assert.deepEqual((await send(a, "inspect", { target: proof(77) })).takedowns, []);
  const more = await file(91);
  assert.ok((await send(operator, "moderate", await screen(operator, more.id, false))).id);
  assert.deepEqual(await send(operator, "pending"), []);
  assert.deepEqual(await send(operator, "model"), { freezes: 0, count: 3 });
});

test("workerd: rewording a decided allegation fails without genuinely new corroboration", async t => {
  const { a, b, operator, send } = await fixture(t);
  const denied = { refused: true };
  const file = async (actor, reason, evidence = []) =>
    send(actor, "file", await submit(actor, note(actor, "T1", [object], { reason, evidence })));
  const one = await file(a, "original");
  await send(operator, "decide", await decision(operator, one.id, 0));
  assert.deepEqual(await file(a, "different wording"), denied);
  assert.deepEqual(await file(a, "unverified claim", [{ id: proof(54), kind: "support" }]), denied);
  assert.ok((await file(b, "independent witness")).id);
  const evidence = [{ id: proof(55), kind: "support" }];
  const next = await file(a, "new source", evidence);
  assert.ok(next.id);
  await send(operator, "decide", await decision(operator, next.id, 0));
  assert.deepEqual(await file(a, "recycled", evidence), denied);
  assert.deepEqual(await send(operator, "model"), { freezes: 0, count: 3 });
});
