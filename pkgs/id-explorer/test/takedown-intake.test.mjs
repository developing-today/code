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
      import { digest } from "./graph/pack.mjs";
      const proof = n => digest(Uint8Array.of(n));
      export class CatalogFixture {
        constructor(state) {
          this.accounts = new PublisherAccounts(state.storage);
          this.intake = new TakedownIntake(this.accounts, {
            // Only this fixture issues device-key accounts exclusively.
            key: id => id.slice(2),
            operator: id => id === "${operator}" && !this.demoted,
            ceiling: () => this.restricted ? "internal" : "private",
            goodStanding: () => !this.badStanding,
            subject: target => target.id !== proof(99) &&
              { ...target, proof: proof(3), classification: target.id === proof(7) ? "private" : "public" },
            evidence: item => item.id !== proof(99) && {
              ...item, proof: item.id, classification: item.id === proof(4) ? "private" : "internal",
            },
            assess: event => {
              const ref = event.data.evidence.find(item => item.id === proof(2) && item.kind === "first-publish" ||
                item.id === proof(1) && item.kind === "provenance");
              return { matter: event.data.targets[0].id === proof(77) ? proof(77) : proof(40),
                classification: "internal", tier: ref?.kind ?? "statement",
                basis: ref?.id, credible: event.data.reason !== "unassessed" };
            },
          });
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
            return Response.json({});
          } catch (error) {
            if (error.message !== "takedown-intake-refused") throw error;
            return Response.json({ refused: true });
          } finally { authority.attestAction = original; }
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
