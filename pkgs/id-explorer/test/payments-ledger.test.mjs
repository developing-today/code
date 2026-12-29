import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { descriptor, digest } from "../graph/pack.mjs";
import { verifyPublicPayment } from "../src/payments/public-verification.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { publishCheckpoint } from "../src/payments/checkpoints.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { commitment, hex, verifyParties } from "../src/payments/signing.mjs";
import { stage } from "../src/payments/stage.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { conformance, proposal, signer } from "./payments/conformance.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const secret = async pair => hex(await crypto.subtle.exportKey("pkcs8", pair.key));

test("#32536 CloudflareLedger conformance with SQLite Durable Objects and D1 graph", async t => {
  const authority = await signer();
  const key = await secret(authority);
  // Test-only private bridge. The actual Launchpad has no payment route.
  const { outputFiles } = await build({
    stdin: {
      contents: `
        export { PublicLaunchpad } from "./src/public.ts";
        export { CurrencyLedger } from "./src/payments/currency-ledger.mjs";
        import { paymentAuthority } from "./src/payments/authority.mjs";
        import { graphResponse } from "./src/graph.mjs";
        export default {
          async fetch(request, env) {
            if (new URL(request.url).pathname.startsWith("/payments/")) return paymentAuthority(request, env);
            if (request.method === "GET") return graphResponse(request, env);
            const unit = new URL(request.url).pathname.slice(1);
            return env.LEDGER.get(env.LEDGER.idFromName(unit)).fetch(request);
          }
        };
      `,
      resolveDir: fileURLToPath(new URL("../", import.meta.url)),
    },
    bundle: true, write: false, format: "esm", external: ["cloudflare:*", "node:*"],
  });
  let mf;
  const ledgers = [];
  await conformance(t, async (unit, policy) => {
    if (!mf) {
      const units = Object.fromEntries(["journal", "intents", "holds", "delegation"].map(id =>
        [id, { ...policy, authority: authority.id }]));
      const options = { cf: {}, workers: [{
        name: "payments-test",
        modules: [{ type: "ESModule", path: "internal.mjs", contents: outputFiles[0].text }],
        compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        bindings: { LEDGER_UNITS: units, LEDGER_SIGNER: key },
        durableObjects: {
          LEDGER: { className: "CurrencyLedger", useSQLite: true },
          STORE: { className: "PublicLaunchpad", useSQLite: true },
        },
        d1Databases: { GRAPH: "ledger-checkpoints" }, r2Buckets: ["GRAPH_BLOBS"],
      }] };
      mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
      t.after(() => mf.dispose());
    }
    const ledger = cloudflareLedger({ LEDGER: {
      idFromName: id => id,
      get: id => ({ fetch: (_, init) => mf.dispatchFetch("https://test.invalid/" + id, init) }),
    } }, unit);
    ledgers.push(ledger);
    return { unit, ledger, authority: authority.id };
  });
  // Oracle: the namespace resolves to the exact descriptor of the signed
  // commitment and the stored payload verifies against its BLAKE3 address.
  const journal = ledgers.find(ledger => ledger.unit === "journal");
  const { record, signature, binding } = await journal.checkpoint();
  const read = params => mf.dispatchFetch("https://test.invalid/?" + new URLSearchParams(params));
  const byName = await (await read({ name: binding.name })).json();
  assert.equal(byName.target, binding.target);
  const path = unit => "u-" + record.operator + "/ledger/" + commitment("unit", unit).split(".").at(-1);
  assert.equal(binding.name, path("journal") + "/" + record.count);
  const bytes = new Uint8Array(await (await read({ blob: binding.target })).arrayBuffer());
  assert.equal(descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
    hash: digest(bytes), size: bytes.length, sources: [] }), binding.target);
  assert.deepEqual(JSON.parse(new TextDecoder().decode(bytes)), { record, signature });
  // Starting with only an operator and transaction ID, fetch the
  // authority from its independent service name, then check the graph
  // bytes, outputs and receipt state. No private RPC in these readers.
  const lookup = async (unit, id) => {
    const response = await mf.dispatchFetch("https://test.invalid/payments/" + unit + "/verify/" + encodeURIComponent(id));
    assert.equal(response.status, 200);
    return response.json();
  };
  const resolveName = async name => (await read({ name })).json();
  const readBlob = async blob => new Uint8Array(await (await read({ blob })).arrayBuffer());
  const settled = (await journal.log(0, 100)).filter(e => e.record.state === "settled");
  assert.equal(settled.length, 3);
  for (const { record: entry } of settled) {
    const inputs = { operator: record.operator, unit: "journal", tx_id: entry.tx_id, lookup, resolveName, readBlob };
    const report = await verifyPublicPayment(inputs);
    assert.ok(report.verified, JSON.stringify(report));
    assert.equal(report.elements.checkpoint, "verified");
    assert.equal(report.elements.amounts, "verified");
    const ordinary = await verifyPublicPayment({ ...inputs, resolveName: async path =>
      ({ ...await resolveName(path), ledgerCheckpoint: undefined }) });
    assert.equal(ordinary.verified, false);
    assert.equal(ordinary.elements.checkpoint, "broken");
    const proof = await lookup(inputs.unit, inputs.tx_id);
    const publicText = new TextDecoder().decode(await readBlob(proof.recording));
    assert.doesNotMatch(publicText, /idempotency_key|submission_id|conditions|valid_until|privateKey/);
    assert.equal(JSON.parse(publicText).record.tx_id, entry.tx_id);
  }
  t.diagnostic(JSON.stringify({ graphRecordings: settled.length, publicVerification: true,
    namespaceOnlyLookalikesRefused: settled.length }));
  // Same operator, two independent histories. A second currency must not
  // inherit the journal tip or change the first currency's binding.
  const other = await ledgers.find(ledger => ledger.unit === "holds").checkpoint();
  assert.equal(other.record.operator, record.operator);
  assert.equal(other.record.previous, null);
  assert.equal(other.binding.name, path("holds") + "/" + other.record.count);
  assert.notEqual(other.binding.target, binding.target);
  for (const expected of [binding, other.binding]) {
    const actual = await (await read({ name: expected.name })).json();
    assert.equal(actual.target, expected.target);
  }
});

test("oracle: revocation blocks the operator instrument even with a valid operator signature", async () => {
  const operator = await signer(), buyer = await signer(), seller = await signer();
  const policy = { operator: operator.id, operator_capability: "operator-1" };
  const release = await proposal("test", "release", [{
    kind: "release", from: buyer.id, to: seller.id, hold_id: "h1", amount: "3", rationale: "delivery",
    actor: { mode: "direct", signer: operator.id, principal: operator.id, capability_id: "operator-1" },
  }], [operator]);
  const now = Date.now();
  await verifyParties(release, policy, now);
  await assert.rejects(verifyParties(release, { ...policy, revoked_grants: ["operator-1"] }, now),
    /operator-only/);
});

test("oracle: injected journal failure rolls back all projections and retry survives actor restart", async t => {
  const { ctx, setExecHook, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  const authority = await signer(), issuer = await signer(), buyer = await signer();
  let alarm = null;
  ctx.id = "test";
  ctx.storage.getAlarm = async () => alarm;
  ctx.storage.setAlarm = async value => { alarm = value; };
  const env = {
    LEDGER_SIGNER: await secret(authority),
    LEDGER_UNITS: { test: { issuer: issuer.id, operator: authority.id, authority: authority.id } },
    LEDGER: {
      idFromName: id => id,
      get: () => ({ fetch: (url, init) => object.fetch(new Request(url, init)) }),
    },
  };
  let object = new CurrencyLedger(ctx, env);
  const ledger = cloudflareLedger(env, "test");
  const mint = await proposal("test", "once", [{
    kind: "issuance", from: "issuance", to: buyer.id, amount: "21",
    actor: { mode: "direct", signer: issuer.id, principal: issuer.id },
  }], [issuer]);
  setExecHook(sql => { if (sql.startsWith("INSERT INTO ledger_log")) throw Error("journal fault"); });
  await assert.rejects(ledger.submit(mint), /journal fault/);
  setExecHook(null);
  assert.equal((await ledger.account(buyer.id)).available, "0");
  assert.deepEqual(await ledger.log(), []);
  const receipt = await ledger.submit(mint);
  assert.equal(receipt.status, "settled");
  assert.ok(alarm);
  object = new CurrencyLedger(ctx, env);
  assert.deepEqual(await ledger.submit(mint), receipt);
  assert.equal((await ledger.account(buyer.id)).available, "21");
  assert.equal((await ledger.log()).length, 3);
  // Missing graph bindings must not silently discard the pending checkpoint.
  alarm = null;
  await assert.rejects(object.alarm());
  assert.ok(alarm);
  assert.equal(object.load("pending").record.count, 3);
  assert.equal(object.load("published"), null);
  const pending = object.load("pending");
  pending.record.tip = "tampered";
  await assert.rejects(publishCheckpoint(env, "test", pending), /Untrusted ledger checkpoint/);
});

test("oracle: seeded ordered settlement agrees with an independent integer balance model", () => {
  let seed = 32536;
  const random = max => ((seed = (Math.imul(1664525, seed) + 1013904223) >>> 0) % max);
  const ids = ["1", "2", "3", "4"].map(ch => ch.repeat(64));
  for (let sample = 0; sample < 2_000; sample++) {
    const initial = new Map(ids.map(id => [id, random(100)]));
    const balances = new Map(initial);
    const ops = [];
    let possible = true, fees = 0;
    for (let n = 0; n < 5; n++) {
      const index = random(4);
      const from = ids[index], to = ids[(index + random(3) + 1) % 4], amount = random(50) + 2;
      const fee = Math.floor(amount / 10) + (n === 0 ? 1 : 0);
      possible &&= balances.get(from) >= amount;
      balances.set(from, balances.get(from) - amount);
      balances.set(to, balances.get(to) + amount - fee);
      fees += fee;
      ops.push({ kind: "transfer", from, to, amount: String(amount), fee: String(fee) });
    }
    const run = () => stage(ops, { account: id => ({ available: String(initial.get(id) ?? 0) }) },
      0, { bps: 1000, flat: "1" });
    if (!possible) assert.throws(run, /insufficient-funds/);
    else {
      const result = run();
      for (const [id, expected] of balances)
        assert.equal(result.accounts.get(id)?.available ?? String(initial.get(id)), String(expected));
      assert.equal(result.accounts.get("fees").available, String(fees));
    }
  }
});
