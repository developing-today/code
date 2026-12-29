// Two separate SQLite Durable Objects. The test-only route provisions
// fixture accounts and ledger entries. No live wallet or payment provider.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { build } from "esbuild";
import { hex } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { signIn, origin } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

export async function transactionFixture(t) {
  const [authority, operator, payer, seller, other] = await Promise.all(Array.from({ length: 5 }, signer));
  const unit = "credits";
  const source = (await build({ stdin: { resolveDir: process.cwd(), contents: `
    import { AccountNotifications } from "./src/account-notifications.mjs";
    import { PublisherAccounts } from "./src/identity.mjs";
    import { cloudflareLedger } from "./src/payments/ledger-core.mjs";
    export { CurrencyLedger } from "./src/payments/currency-ledger.mjs";
    export class Inbox {
      constructor(ctx, env) {
        this.accounts = new PublisherAccounts(ctx.storage);
        const ledger = this.ledger = cloudflareLedger(env, "credits");
        this.state = {};
        const read = async id => {
          const tx = await ledger.transaction(id);
          if (this.state.corrupt === id) tx.signature = "0".repeat(128);
          if (this.state.withdraw === id) this.state.changed = true;
          return tx;
        };
        this.notifications = new AccountNotifications(this.accounts, {
          key: actor => actor.slice(2), operator: () => false, ceiling: () => this.state.restricted ? "public" : "private",
          transactions: {
            ledger: { unit: ledger.unit, statement: ledger.statement.bind(ledger), transaction: read },
            authority: env.LEDGER_UNITS.credits.authority,
            walletFor: owner => this.state.changed ? null : owner.slice(2),
            canRead: (actor, account, name, id) => name === ledger.unit &&
              actor === "u-" + account && this.state.blocked !== id,
            facts: (_, unit, id) => ({ offlineParty: id === this.state.offline ? true : undefined }),
          },
        });
      }
      async fetch(request) {
        if (new URL(request.url).pathname === "/try/store/auth") return this.accounts.handle(request);
        const { op, data } = await request.json();
        const session = await this.accounts.sessionInfo(request);
        if (!session) return Response.json({ refused: true });
        const { genesis, proof } = await this.accounts.namespaces.primary(session.id);
        if (op === "principal") return Response.json({ namespace: genesis.id, era: proof.id });
        if (op === "notify") {
          try { return Response.json(await this.notifications.handle(request, data)); }
          catch (error) {
            if (error.message !== "notification-refused") throw error;
            return Response.json({ refused: true });
          }
        }
        if (op === "change") { Object.assign(this.state, data); return Response.json(true); }
        if (op === "submit") {
          const { tx_id, status } = await this.ledger.submit(data);
          return Response.json({ tx_id, status });
        }
        if (op === "queue") return Response.json((await this.ledger.queue(session.id.slice(2))).items.length);
        throw Error("Unexpected fixture operation");
      }
    }
    export default { fetch(request, env) { return env.STORE.get(env.STORE.idFromName("catalog")).fetch(request); } };
  ` }, bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:*"] })).outputFiles[0].text;
  const directory = await mkdtemp(join(tmpdir(), "id-receipts-"));
  const key = hex(await crypto.subtle.exportKey("pkcs8", authority.key));
  let worker;
  t.after(async () => {
    try { await worker?.dispose(); } finally { await rm(directory, { recursive: true, force: true }); }
  });
  async function restart() {
    await worker?.dispose();
    const options = { cf: {}, resourcePersistencePath: directory, isolatedResourcePersistencePath: directory,
      durableObjectsPersist: directory, workers: [{
        name: "transaction-inbox", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "test.mjs", contents: source }],
        bindings: { LEDGER_SIGNER: key, LEDGER_UNITS: { [unit]: {
          authority: authority.id, issuer: operator.id, operator: operator.id, operator_capability: "issue" } } },
        durableObjects: { STORE: { className: "Inbox", useSQLite: true },
          LEDGER: { className: "CurrencyLedger", useSQLite: true } },
      }] };
    worker = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await worker.ready;
  }
  await restart();
  for (const user of [payer, seller, other]) {
    const publicKey = await crypto.subtle.importKey("raw", Buffer.from(user.id, "hex"), "Ed25519", true, ["verify"]);
    Object.assign(user, await signIn(worker, { publicKey, privateKey: user.key }));
  }
  async function send(user, op, data, site = origin) {
    const response = await worker.dispatchFetch(origin + "/fixture", { method: "POST",
      headers: { origin: site, cookie: user.cookie }, body: JSON.stringify({ op, data }) });
    assert.equal(response.status, 200);
    return response.json();
  }
  const change = data => send(payer, "change", data);
  const direct = p => ({ mode: "direct", principal: p.id, signer: p.id });
  async function submit(nonce, op, keys, expected = "settled") {
    const request = await proposal(unit, nonce, [op], keys);
    const tx = await send(payer, "submit", request);
    assert.equal(tx.status, expected);
    return tx.tx_id;
  }
  const fund = await submit("fund", { kind: "issuance", from: "issuance", to: payer.id, amount: "99",
    actor: direct(operator) }, [operator]);
  const transfer = (nonce, amount = "2", expected) => submit(nonce, { kind: "transfer", from: payer.id,
    to: seller.id, amount, actor: direct(payer) }, [payer, seller], expected);
  const settled = await transfer("ordinary");
  const failed = await transfer("underfunded", "101", "failed");
  const staged = await submit("phase", { kind: "hold", from: payer.id, to: seller.id, amount: "7",
    actor: direct(payer), custodian: "escrow", hold_id: "order", conditions: "private instructions",
    expires: Date.now() + 300_000, on_expiry: "refund" }, [payer]);
  await change({ offline: settled });
  const notify = (user, op, data = {}) => send(user, "notify", { owner: user.actor, op, ...data });
  const sync = user => notify(user, "sync-transactions", { wallet: user.id });
  const selection = (user, mode = "all") => ({ transactions: { wallet: user.id, enabled: true, mode } });
  const read = (user, mode) => notify(user, "inbox", selection(user, mode));
  return { payer, seller, other, fund, settled, failed, staged, transfer, send, notify, sync, change,
    restart, read, selection };
}
