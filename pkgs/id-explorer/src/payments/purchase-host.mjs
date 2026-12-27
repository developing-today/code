// #32542. Private coordination between a hosted checkout, its issuer
// and the provisional unit. Neither payment callbacks nor browser return
// parameters are ledger inputs. All receipts come from LedgerCore.
import { issuanceTrace } from "./issuance-trace.mjs";
import { cloudflareLedger } from "./ledger-core.mjs";
import { provisionalWindow } from "./provisional-policy.mjs";
import { reversalOps } from "./provisional-reversal.mjs";
import { PurchaseService } from "./purchase-service.mjs";
import { registeredPolicy } from "./registered-unit.mjs";
import { commitment, verifies } from "./signing.mjs";
import { requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "purchase-host-unavailable");

export function purchaseHost(storage, { env, policy, methods, catalog, sign, object, resolve,
  entitlements, exchange, treasury, commerce, now = Date.now }) {
  const unit = policy.provisional, caller = policy.owner;
  const ledger = cloudflareLedger(env, unit);
  const { authority } = registeredPolicy(env, unit);
  const live = () => {
    const row = registeredPolicy(env, unit, true);
    check(row.issuer === caller && row.operator === caller && row.authority === authority &&
      row.provisional_policy === policy.id);
    return row;
  };
  live();
  // A provider return may touch several orders. Persist every stop before
  // submitting the first refund, including across lost replies and restarts.
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  sql("CREATE TABLE IF NOT EXISTS purchase_returns(hold_id TEXT PRIMARY KEY,purchase_id TEXT NOT NULL)");
  const returning = id => sql("SELECT purchase_id FROM purchase_returns WHERE hold_id=?", id)[0]?.purchase_id ?? null;
  const projection = { policy, commerce, exchange, treasury, returning };
  async function post(ops, key) {
    live();
    const intent = { unit, caller, ops, idempotency_key: key, submission_id: key, valid_until: Number.MAX_SAFE_INTEGER };
    const signature = await sign(caller, "intent", structuredClone(intent));
    check(await verifies(caller, signature, "intent", intent));
    return ledger.submit({ intent, signatures: [{ signer: caller, signature }] });
  }

  // Pin a complete prefix before deriving the reversal. New movements
  // invalidate this prefix at commit. A retry will use a fresh prefix.
  async function history() {
    const checkpoint = await ledger.checkpoint();
    if (!checkpoint) return null;
    const journal = [], recordings = [], settlements = [];
    const { count } = checkpoint.record;
    while (journal.length < count) {
      const page = await ledger.log(journal.length, Math.min(100, count - journal.length));
      check(page.length > 0);
      for (const entry of page) {
        journal.push(entry);
        if (entry.record.state !== "settled") continue;
        const id = entry.record.tx_id;
        const { recording } = await ledger.verify(id);
        recordings.push(await object(recording));
        settlements.push(id);
      }
    }
    const trace = await issuanceTrace({ unit, trueUnit: policy.currency, operator: caller, authority, checkpoint,
      resolve, lookup: (name, id) => cloudflareLedger(env, name).verify(id), journal, recordings,
      entitlements, exchange, treasury });
    return { trace, settlements };
  }

  async function issued(purchase_id) {
    const entry = (await history())?.trace.byPurchase(purchase_id);
    return entry ? ledger.transaction(entry.tx_id) : null;
  }
  async function issue(op, key) {
    check(op.kind === "purchase-issuance" && key === "purchase-" + op.purchase_id.split(".").at(-1) &&
      projection.confirmed(op) === true);
    const result = await post([op], key);
    if (result.status === "settled") {
      const published = await issued(op.purchase_id);
      check(published?.tx_id === result.tx_id);
    }
    return result;
  }
  async function reverse(purchase_id, key) {
    check(key === "reverse-" + purchase_id.split(".").at(-1));
    for (;;) {
      const { trace, settlements } = await history();
      const entry = trace.byPurchase(purchase_id);
      check(entry);
      const plan = trace.plan(purchase_id);
      check(plan.exchanged === "0");
      const pending = sql("SELECT hold_id FROM purchase_returns WHERE purchase_id=? ORDER BY hold_id LIMIT 1",
        purchase_id)[0];
      if (plan.held.length || pending) {
        check(projection.reversed(purchase_id, entry.recording) === true &&
          provisionalWindow(policy, entry.method, entry.at, now()).reversible);
        storage.transactionSync(() => {
          for (const { hold_id } of plan.held) {
            sql("INSERT OR IGNORE INTO purchase_returns VALUES(?,?)", hold_id, purchase_id);
            check(returning(hold_id) === purchase_id);
          }
        });
        projection.trace = trace;
        // A posted refund can disappear from the plan before its market
        // order acknowledged it. Drive that order to completion first.
        const { hold_id } = pending ?? plan.held[0];
        const result = await env.MARKET_ESCROW.unwind(purchase_id, hold_id, unit);
        check(result.proof.state === "closed" && ["refunded", "completed"].includes(result.order.state) &&
          (await ledger.hold(hold_id))?.remaining === "0");
        sql("DELETE FROM purchase_returns WHERE hold_id=? AND purchase_id=?", hold_id, purchase_id);
        continue;
      }
      if (!plan.balances.length) {
        // Includes a lost response after the final debit was published.
        check(plan.revoked === entry.amount);
        for (const id of settlements.reverse()) {
          const tx = await ledger.transaction(id);
          if (tx.ops.every(op => op.kind === "revocation" && op.purchase_id === purchase_id &&
              op.issuance === entry.recording)) return tx;
        }
        check(false);
      }
      check(projection.reversed(purchase_id, entry.recording) === true &&
        provisionalWindow(policy, entry.method, entry.at, now()).reversible);
      const freezes = new Map();
      for (const { account } of plan.balances.slice(0, 64))
        freezes.set(account, (await ledger.account(account)).frozen_by);
      const ops = reversalOps(trace, purchase_id, live(), account => freezes.get(account));
      projection.trace = trace;
      const nonce = "reverse-" + commitment("purchase-reversal", { key, tip: trace.tip }).split(".").at(-1);
      const result = await post(ops, nonce);
      check(result.status === "settled");
    }
  }

  const service = new PurchaseService(storage, { registry: env.CURRENCY_REGISTRY, policy, methods,
    catalog, authority, issue, issued, reverse, now });
  projection.confirmed = service.confirmed;
  projection.reversed = service.reversed;
  return Object.freeze({ service, projection, history });
}
