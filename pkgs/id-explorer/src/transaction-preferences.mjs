// Shared private account setting. Commands bind the wallet and the exact
// preceding decision. No payment domain or capability is authorized here.
import { snapshotControl, verifyControl } from "./namespace-control-signatures.mjs";
import { catalogRoot } from "./namespace-state.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { graphRecord } from "./namespace-registry.mjs";
import { checkTransactionChoice } from "./transaction-notices.mjs";
import { publicKey } from "./payments/stage.mjs";

const check = ok => { if (!ok) throw Error("notification-refused"); };
const address = signed => graphRecord({ schema: "id.account.transaction-preference/v1", signed }).id;
const key = pin => crypto.subtle.importKey("raw", Uint8Array.from(pin.match(/../g), byte => parseInt(byte, 16)),
  "Ed25519", false, ["verify"]);

export function initializeTransactionPreferences(sql) {
  sql(`CREATE TABLE IF NOT EXISTS transaction_preferences(
    id TEXT PRIMARY KEY, owner TEXT NOT NULL, wallet TEXT NOT NULL, revision INTEGER NOT NULL,
    nonce TEXT NOT NULL, signed TEXT NOT NULL, UNIQUE(owner,wallet,revision), UNIQUE(owner,nonce))`);
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS keep_transaction_preferences_${op}
    BEFORE ${op} ON transaction_preferences BEGIN SELECT RAISE(ABORT,'immutable notification setting'); END`);
}

function head(sql, owner, wallet) {
  const row = sql(`SELECT id,revision,signed FROM transaction_preferences
    WHERE owner=? AND wallet=? ORDER BY revision DESC LIMIT 1`, owner, wallet)[0];
  if (!row) return { id: null, revision: 0 };
  const signed = JSON.parse(row.signed);
  const { enabled, mode, revision } = signed.event.data;
  check(row.id === address(signed) && owner === signed.event.actor && wallet === signed.event.data.wallet &&
    revision === row.revision && signed.event.operation === "set-transaction-notifications");
  checkTransactionChoice({ wallet, enabled, mode });
  return { id: row.id, revision, enabled, mode };
}

function access(trust, owner, wallet) {
  check(publicKey(wallet) && trust.transactions?.walletFor(owner) === wallet &&
    canReadNamespace("private", trust.ceiling(owner)));
}

export function transactionPreference(sql, trust, owner, wallet) {
  access(trust, owner, wallet);
  return head(sql, owner, wallet);
}

// An older or unsigned client may narrow a saved choice. It cannot
// override it. A stale card must also pass the new choice on resolve.
export function savedFilter(sql, owner, choice) {
  const saved = head(sql, owner, choice.wallet);
  if (saved.revision === 0 || saved.mode === "all") return saved.enabled === false ? undefined : choice;
  if (!saved.enabled || (choice.mode !== "all" && choice.mode !== saved.mode)) return undefined;
  return { ...choice, mode: saved.mode };
}

export async function saveTransactionPreference(catalog, trust, owner, envelope, live) {
  try {
    const signed = snapshotControl(envelope);
    const { event } = signed, { data, actor, nonce } = event;
    const { sql, atomic } = catalog;
    const { wallet, revision, previous } = data;
    check(actor === owner && event.operation === "set-transaction-notifications" &&
      Object.keys(data).join() === "enabled,mode,previous,revision,wallet" &&
      Number.isSafeInteger(revision) && revision > 0);
    checkTransactionChoice(data);
    access(trust, owner, wallet);
    const pin = trust.key(owner);
    check(publicKey(pin) && await verifyControl(await key(pin), signed));
    const id = address(signed);
    return atomic(() => {
      live();
      access(trust, owner, wallet);
      const primary = sql("SELECT id FROM primary_namespaces WHERE actor=?", actor)[0];
      check(pin === trust.key(owner) && event.at <= Date.now() && primary?.id === event.namespace &&
        catalogRoot(sql, primary.id).era === event.era);
      const prior = head(sql, owner, wallet);
      if (prior.id === id) return prior;
      check(prior.id === previous && prior.revision + 1 === revision &&
        !sql("SELECT 1 FROM transaction_preferences WHERE owner=? AND nonce=?", owner, nonce).length);
      sql("INSERT INTO transaction_preferences VALUES(?,?,?,?,?,?)", id, owner, wallet, revision, nonce,
        JSON.stringify(signed));
      return head(sql, owner, wallet);
    });
  } catch { throw Error("notification-refused"); }
}
