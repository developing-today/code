// Delivery is a durable private inbox insert. A read mark belongs to one
// account, including when a group owns the namespace. Neither action
// acknowledges a dispute, changes a deadline or authorizes a transfer.
import { record } from "./account-notification-events.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { stableId } from "./namespace-registry.mjs";
import { catalogRoot } from "./namespace-state.mjs";

const graph = value => typeof value === "string" && stableId.test(value);
const group = value => typeof value === "string" && value.startsWith("group:") && graph(value.slice(6));
const dispute = "namespace-dispute", dormancy = "namespace-dormancy";
function check(ok) {
  if (!ok) throw Error("notification-refused");
}

// Join private source rows to the matching immutable command and receipt.
// No evidence, rationale, filing party or pending claimant is selected.
function source(sql, kind, ref) {
  const detail = kind === dispute ? `
    SELECT n.*,d.namespace,d.classification,d.status,d.deadline AS current_deadline,
      e.operation AS reason,e.round,d.round AS current_round
    FROM namespace_dispute_notices n JOIN namespace_disputes d ON d.case_id=n.case_id
    JOIN namespace_dispute_events e ON e.id=n.event_id AND e.case_id=n.case_id
    WHERE n.event_id=? AND d.ground<>'takedown' AND e.operation IN ('screen','extend')` : `
    SELECT n.*,d.namespace,d.classification
    FROM namespace_dormancy_notices n JOIN namespace_dormancy d ON d.detection=n.detection
    WHERE n.event_id=? AND n.recipient=d.owner AND n.reason IN ('detect','notice','request-claim')`;
  const [row] = sql(`SELECT notice.*,json_extract(c.signed,'$.event.era') AS era
    FROM (${detail}) notice JOIN namespace_controls c
    ON c.id=notice.event_id AND c.namespace=notice.namespace
    AND json_extract(c.signed,'$.event.operation')=notice.reason
    AND json_extract(c.receipt,'$.event.classification')=notice.classification`, ref);
  return row;
}

function enqueue(sql, kind, ref) {
  const row = source(sql, kind, ref);
  check(row && graph(row.era) && (validPersonID(row.recipient) || group(row.recipient)));
  record(sql, ref, kind, row.classification, row.created, null, null, null, row.recipient);
  const table = kind === dispute ? "namespace_dispute_notices" : "namespace_dormancy_notices";
  sql(`UPDATE ${table} SET delivered=? WHERE event_id=? AND delivered IS NULL`, Date.now(), ref);
}

export function deliverOwnerNotice(sql, ref, event) {
  if ((event.operation === "screen" && event.data.accepted) || event.operation === "extend")
    enqueue(sql, dispute, ref);
  if (["detect", "notice", "request-claim"].includes(event.operation)) enqueue(sql, dormancy, ref);
}

// Upgrade old catalogs a bounded page at a time. A missed response cannot
// duplicate the immutable event or erase anyone's prior read mark.
export function deliverPending(sql) {
  if (!sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='namespace_controls'").length) return 0;
  const page = sql(`SELECT * FROM (
      SELECT event_id,created,'namespace-dispute' AS kind FROM namespace_dispute_notices WHERE delivered IS NULL
      UNION ALL
      SELECT event_id,created,'namespace-dormancy' AS kind FROM namespace_dormancy_notices WHERE delivered IS NULL
    ) ORDER BY created,event_id LIMIT 32`);
  for (const { kind, event_id } of page) enqueue(sql, kind, event_id);
  return page.length;
}

export function ownerNotice(sql, trust, actor, event, ceiling) {
  const { kind, ref, recipient } = event;
  if (![dispute, dormancy].includes(kind) || (actor !== recipient && !group(recipient))) return null;
  const row = source(sql, kind, ref);
  if (!row || row.recipient !== recipient || row.classification !== event.classification ||
      row.created !== event.at || row.delivered === null) return null;
  const { namespace, era, reason } = row;
  const root = catalogRoot(sql, namespace);
  if (!root?.normalized || root.owner !== recipient || root.era !== era || root.freeze === "full" ||
      !canReadNamespace(root.classification, ceiling)) return null;
  if (group(recipient) && !graph(trust.membership?.(recipient, actor, "notice", namespace, era))) return null;
  const details = { destination: "namespace-owner", namespace, name: root.raw, reason };
  if (kind === dormancy) return details;
  // An extension updates the live deadline on both cards. An earlier
  // round must never advertise an evidence window on a later appeal.
  const deadline = row.status === "evidence" && row.round === row.current_round ? row.current_deadline : null;
  return { ...details, deadline };
}
