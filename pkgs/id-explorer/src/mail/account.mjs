// Server-only bridge for #32560 and #32561. A verified retention outbox
// supplies the original time and an opaque reference per delivery. Neither
// a sender nor an account request can call this writer.
import { stableId } from "../namespace-registry.mjs";

function check(ok) {
  if (!ok) throw Error("notification-refused");
}

const valid = ref => typeof ref === "string" && stableId.test(ref);
const fields = ["ref", "source", "kind", "classification", "at"];

// Install in trust.notificationSource before constructing createTakedownHost.
// Keep the host's independent operator, ceiling and canReadReview checks.
// No address, content, Message-ID, storage key or credentials enter the catalog.
export function mailSource(accounts) {
  const { sql } = accounts.namespaces;
  sql("CREATE TABLE IF NOT EXISTS mail_review_receipts(ref TEXT PRIMARY KEY NOT NULL, at INTEGER NOT NULL)");
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_mail_receipts_${op}
    BEFORE ${op} ON mail_review_receipts BEGIN SELECT RAISE(ABORT,'immutable receipt'); END`);
  return ref => {
    check(valid(ref));
    const receipt = sql("SELECT at FROM mail_review_receipts WHERE ref=?", ref)[0];
    return receipt ? { ref, source: "retained-delivery", kind: "dmca-email",
      classification: "private", at: receipt.at } : null;
  };
}

// A retry after a lost reply must find the same timestamp and notice.
// Do not acknowledge a different catalog or an uncommitted/missing event.
export function mailNotifications({ accounts, notifications }) {
  const { sql, atomic } = accounts.namespaces;
  const lookup = mailSource(accounts);
  check(typeof notifications?.recordSource === "function");
  return receipt => {
    check(receipt && typeof receipt === "object" && !Array.isArray(receipt) &&
      Object.keys(receipt).length === fields.length && fields.every(name => Object.hasOwn(receipt, name)));
    const { ref, at, kind, classification, source } = receipt;
    check(valid(ref) && source === "retained-delivery" && kind === "dmca-email" &&
      classification === "private" && Number.isSafeInteger(at) && at >= 0 && at <= Date.now());
    return atomic(() => {
      sql("INSERT INTO mail_review_receipts(ref,at) VALUES(?,?) ON CONFLICT(ref) DO NOTHING", ref, at);
      check(lookup(ref)?.at === at);
      const id = notifications.recordSource(ref);
      check(valid(id) && sql(`SELECT 1 FROM notification_events WHERE id=? AND ref=? AND at=?
        AND kind='dmca-email' AND classification='private' AND actor IS NULL AND recipient IS NULL`,
      id, ref, at).length === 1);
      return id;
    });
  };
}
