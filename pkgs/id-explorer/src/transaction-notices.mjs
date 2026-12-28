// Only authenticated LedgerCore statements can add a transaction notice.
// The wallet's local preference affects presentation, never eligibility.
import { matchesTransaction } from "../player/isolation/notification-policy.mjs";
import { record } from "./account-notification-events.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { verifies } from "./payments/signing.mjs";
import { identifier, publicKey } from "./payments/stage.mjs";

const check = ok => { if (!ok) throw Error("notification-refused"); };
const graph = id => typeof id === "string" && stableId.test(id);

function initialize(sql) {
  sql(`CREATE TABLE IF NOT EXISTS transaction_notices(
    ref TEXT PRIMARY KEY, owner TEXT NOT NULL, wallet TEXT NOT NULL, unit TEXT NOT NULL,
    authority TEXT NOT NULL, tx TEXT NOT NULL, outcome TEXT NOT NULL, stages INTEGER NOT NULL,
    offline INTEGER NOT NULL)`);
  sql(`CREATE TABLE IF NOT EXISTS transaction_cursors(
    owner TEXT NOT NULL, wallet TEXT NOT NULL, unit TEXT NOT NULL, authority TEXT NOT NULL,
    position INTEGER NOT NULL, PRIMARY KEY(owner,wallet,unit,authority))`);
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS immutable_transaction_notices_${op}
    BEFORE ${op} ON transaction_notices BEGIN SELECT RAISE(ABORT,'immutable notice'); END`);
}

export function checkTransactionChoice(choice) {
  check(publicKey(choice.wallet));
  try { matchesTransaction(choice, {}); }
  catch { check(false); }
}

export async function syncTransactions(catalog, trust, owner, wallet, live) {
  const { sql, atomic } = catalog, host = trust.transactions;
  const { authority, ledger } = host ?? {}, unit = ledger?.unit;
  check(publicKey(wallet) && publicKey(authority) && identifier(unit));
  const scope = [owner, wallet, unit, authority];
  const current = () => {
    live();
    check(trust.transactions === host && host.ledger === ledger && ledger.unit === unit &&
      host.authority === authority && host.walletFor(owner) === wallet && canReadNamespace("private", trust.ceiling(owner)));
  };
  current();
  initialize(sql);
  const cursor = () => sql(`SELECT position FROM transaction_cursors
    WHERE owner=? AND wallet=? AND unit=? AND authority=?`, ...scope)[0]?.position ?? 0;
  const after = cursor();
  // Public verification omits failures. The statement is authoritative
  // for their audience, including the authenticated caller requirement.
  const { items, next } = await ledger.statement(wallet, after, 16);
  current();
  check(Array.isArray(items) && items.length <= 16 && (next === null || (Number.isSafeInteger(next) && next > after)));
  const batch = [];
  for (const { tx_id, at, status } of items) {
    check(graph(tx_id) && ["settled", "failed"].includes(status));
    const ref = graphRecord({ schema: "id.account.transaction/v1", owner, wallet, authority, unit, tx_id }).id;
    if (sql("SELECT 1 FROM transaction_notices WHERE ref=?", ref).length) continue;
    const { signature, ops, reversed_by, ...result } = await ledger.transaction(tx_id);
    current();
    check(result.unit === unit && result.tx_id === tx_id && result.status === status &&
      result.at === at && result.authority === authority && await verifies(authority, signature, "outputs", result));
    current();
    const facts = host.facts?.(owner, unit, tx_id);
    const stages = result.receipt?.class === "B" || !!result.phases?.length || facts?.multiStage === true;
    batch.push({ ref, tx_id, at, status, stages, offline: facts?.offlineParty === true });
  }
  return atomic(() => {
    current();
    if (cursor() !== after) return { more: true };
    for (const { ref, tx_id, at, status, stages, offline } of batch) {
      sql(`INSERT INTO transaction_notices VALUES(?,?,?,?,?,?,?,?,?)
        ON CONFLICT(ref) DO NOTHING`, ref, ...scope, tx_id, status, Number(stages), Number(offline));
      record(sql, ref, "transaction", "private", at, null, null, null, owner);
    }
    // Keep the start of the short final page. A later append is found
    // without rescanning older pages or inventing a ledger sequence.
    if (next !== null) sql(`INSERT INTO transaction_cursors VALUES(?,?,?,?,?)
      ON CONFLICT(owner,wallet,unit,authority) DO UPDATE SET position=excluded.position`, ...scope, next);
    return { more: next !== null };
  });
}

export function transactionCard(sql, trust, owner, event, choice) {
  const host = trust.transactions;
  if (!host || !choice?.enabled || event.recipient !== owner || event.classification !== "private") return null;
  const row = sql("SELECT * FROM transaction_notices WHERE ref=? AND owner=?", event.ref, owner)[0];
  if (!row || row.wallet !== choice.wallet || row.unit !== host.ledger?.unit || row.authority !== host.authority ||
      row.wallet !== host.walletFor?.(owner) || host.canRead?.(owner, row.wallet, row.unit, row.tx) !== true ||
      !matchesTransaction(choice, { failed: row.outcome === "failed", multiStage: row.stages === 1,
        offlineParty: row.offline === 1 })) return null;
  return { destination: "transaction", tx_id: row.tx, unit: row.unit, outcome: row.outcome };
}
