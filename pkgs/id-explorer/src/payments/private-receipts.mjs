// Private, same-origin wallet only. No pass-through ledger or public router.
import { graphId } from "./evidence.mjs";
import { walletReply, walletRequests } from "./private-wallet.mjs";
import { verifyPublicPayment } from "./public-verification.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, publicKey } from "./stage.mjs";

const check = ok => { if (!ok) throw Error("receipt-unavailable"); };
const exact = (row, keys) => row && typeof row === "object" && !Array.isArray(row) &&
  keys.length === Object.keys(row).length && keys.every(key => Object.hasOwn(row, key));
const targets = ["site", "world", "both"];

export function privateReceipts({ ledger, operator, authority, allowed, audiences, resolveName, readBlob, ...wallet }) {
  const authenticate = walletRequests(wallet, "/private/receipts");
  const { unit } = ledger;
  check(identifier(unit) && publicKey(operator) && publicKey(authority) && typeof allowed === "function");

  async function fetch(request) {
    try {
      const { buyer, current, action, input } = await authenticate(request);
      check(input.account === buyer && input.unit === unit);
      const permitted = id => graphId(id) && current() && allowed(buyer, unit, id) === true;
      function project(row) {
        const { tx_id, digest, at, class: type, state, deadline, recording, escalations } = row;
        const sent = escalations.map(item => item.target);
        const routes = audiences?.(buyer, unit, tx_id) ?? [];
        check(graphId(digest) && ["A", "B"].includes(type) && ["pending", "absent"].includes(state) &&
          (recording === null || graphId(recording)) && sent.every(t => targets.includes(t)) && Array.isArray(routes));
        const choices = targets.filter(t => routes.includes(t) && !sent.some(s => s === t || t === "both" || s === "both"));
        return { tx_id, digest, at, class: type, state, deadline, recording, sent, choices };
      }
      if (action === "locate") {
        const { tx_id } = input;
        check(exact(input, ["account", "unit", "tx_id"]) && permitted(tx_id));
        const { item, after } = await ledger.pendingReceipt(buyer, tx_id);
        check(permitted(tx_id));
        if (item === null) return walletReply({ item: null });
        check(item.tx_id === tx_id && Number.isSafeInteger(after) && after >= 0);
        const row = project(item);
        check(permitted(tx_id));
        return walletReply({ item: row, after });
      }
      const fields = ["account", "unit", "after"];
      if (action !== "queue") fields.push("tx_id", "digest");
      if (action === "escalate") fields.push("proof");
      check(["queue", "verify", "escalate"].includes(action) && exact(input, fields) &&
        Number.isSafeInteger(input.after) && input.after >= 0);
      // Reopen the exact authenticated page for a selection. A transaction
      // ID, even one found in a public recording, is never authorization.
      const { items, next } = await ledger.queue(buyer, input.after, 16);
      check(current());
      if (action === "queue") {
        const rows = items.filter(row => permitted(row.tx_id)).map(project);
        check(rows.every(row => permitted(row.tx_id)) && current());
        return walletReply({ items: rows, next });
      }
      const { tx_id, digest } = input;
      const selected = items.find(row => row.tx_id === tx_id && row.digest === digest);
      check(selected && permitted(tx_id));
      if (action === "verify") {
        const report = await verifyPublicPayment({ unit, operator, tx_id, resolveName, readBlob,
          async lookup(expected, id) {
            check(expected === unit && permitted(tx_id));
            const result = await ledger.verify(id);
            if (id === tx_id) check(result?.record?.authority === authority && result.digest === digest &&
              result.recording === selected.recording);
            return result;
          } });
        check(permitted(tx_id));
        const { verified, elements, contested, countersignatures, counts } = report;
        return walletReply({ verified, elements, contested, countersignatures, counts, recording: selected.recording });
      }
      const { record, signature } = input.proof;
      check(record.unit === unit && record.tx_id === tx_id && record.digest === digest && record.account === buyer &&
        project(selected).choices.includes(record.target) && await verifies(buyer, signature, "escalate", record));
      check(project(selected).choices.includes(record.target) && permitted(tx_id));
      const event = await ledger.escalate(input.proof);
      const entry = event.record;
      check(entry.unit === unit && entry.tx_id === tx_id && entry.authority === authority &&
        entry.state === "escalate" && entry.detail.signature === signature &&
        commitment("entry", { record: entry, signature: event.signature }) === event.hash &&
        await verifies(authority, event.signature, "event", entry) &&
        await verifies(buyer, signature, "escalate", entry.detail.record) && permitted(tx_id));
      // Never forward the journal's reviewer list or case routing evidence.
      return walletReply({ event: event.hash, target: record.target });
    } catch {
      return walletReply({ error: "receipt-unavailable" }, 403);
    }
  }
  return Object.freeze({ fetch });
}
