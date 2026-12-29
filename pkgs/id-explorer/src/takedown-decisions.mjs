// #32530. Actor authentication, operator permission, ceiling checks,
// countersigning and transaction boundaries live in TakedownIntake.
// No remote notice or unsigned input can write the private decision log.
import { noticeOwner, queueNotice } from "./takedown-counters.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { stableId } from "./namespace-registry.mjs";
import { activeAccount, catalogRoot } from "./namespace-state.mjs";

const graph = id => typeof id === "string" && stableId.test(id);
const classes = ["impersonation", "misattribution", "fraud-deception", "abusive-content",
  "not-substantiated", "other-with-note"];
const allegations = { T1: classes[0], T2: classes[1], T3: classes[3], T4: classes[3] };

function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

export function indexFiling(sql, filing, event, review) {
  event.data.targets.forEach(({ scope, id, namespace }, item) => {
    sql(`INSERT INTO takedown_items(filing,item,scope,subject,namespace,initial,rationale)
      VALUES(?,?,?,?,?,?,?)`, filing, item, scope, id, scope === "object" ? "" : namespace,
    review.credible && !review.silent ? "annotated" : "clear", allegations[event.data.type]);
  });
}

export function initializeDecisions({ sql, atomic }) {
  atomic(() => {
    const installed = sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='takedown_items'").length;
    sql(`CREATE TABLE IF NOT EXISTS takedown_items(
      filing TEXT NOT NULL REFERENCES takedown_filings(id), item INTEGER NOT NULL,
      scope TEXT NOT NULL, subject TEXT NOT NULL, namespace TEXT NOT NULL,
      initial TEXT NOT NULL, rationale TEXT NOT NULL, PRIMARY KEY(filing,item))`);
    sql("CREATE INDEX IF NOT EXISTS takedown_subject ON takedown_items(scope,subject,namespace)");
    sql(`CREATE TABLE IF NOT EXISTS takedown_decisions(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, filing TEXT NOT NULL, item INTEGER NOT NULL,
      actor TEXT NOT NULL, nonce TEXT NOT NULL, state TEXT NOT NULL, rationale TEXT NOT NULL,
      signed TEXT NOT NULL, review TEXT NOT NULL, receipt TEXT NOT NULL, UNIQUE(actor,nonce),
      FOREIGN KEY(filing,item) REFERENCES takedown_items(filing,item))`);
    sql("CREATE INDEX IF NOT EXISTS takedown_timeline ON takedown_decisions(filing,item,seq)");
    for (const table of ["takedown_items", "takedown_decisions"]) {
      for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_${table}_${op}
        BEFORE ${op} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable takedown'); END`);
    }
    // Support a catalog created by S1. Installation and indexing commit together.
    if (!installed) {
      let seq = 0;
      for (;;) {
        const rows = sql("SELECT seq,id,signed,review FROM takedown_filings WHERE seq>? ORDER BY seq LIMIT 32", seq);
        if (!rows.length) break;
        for (const row of rows) {
          indexFiling(sql, row.id, JSON.parse(row.signed).event, JSON.parse(row.review));
          seq = row.seq;
        }
      }
    }
  });
}

export function validateDecision(event) {
  const { data } = event;
  check((event.operation === "decide-takedown" ||
    (event.operation === "grant-takedown" && data.state === "suspended") ||
    (event.operation === "find-bad-faith" && data.state === "clear" &&
      ["bad-faith", "not-substantiated"].includes(data.rationale))) &&
    Object.keys(data).join() === "filing,item,prior,rationale,reason,state");
  const { filing, item, prior, rationale, reason, state } = data;
  check(graph(filing) && Number.isInteger(item) && item >= 0 && item < 16 && (prior === null || graph(prior)));
  check((classes.includes(rationale) || event.operation === "find-bad-faith") && ["clear", "annotated", "suspended"].includes(state) &&
    (state === "clear" || rationale !== "not-substantiated"));
  check(typeof reason === "string" && reason.trim().length && reason.length <= 2048 &&
    !/[\p{Bidi_Control}\u0000]/u.test(reason));
}

export function decisionCase(sql, filing, ceiling) {
  const row = sql(`SELECT f.case_id,f.signed,f.review,f.receipt,c.classification FROM takedown_filings f
    JOIN takedown_cases c ON c.id=f.case_id WHERE f.id=?`, filing)[0];
  check(row && canReadNamespace(row.classification, ceiling));
  return row;
}

// A decision is per exact reported item. Additional reports and independent
// cases cannot lift it. A lift must name the current decision and leaves
// unrelated reports intact. The owner must still represent the same era.
export function assessDecision(sql, trust, event, ceiling) {
  const { filing, item, prior, state } = event.data;
  const row = decisionCase(sql, filing, ceiling);
  const source = JSON.parse(row.signed).event, review = JSON.parse(row.review);
  const target = source.data.targets[item], proof = review.subjects[item];
  const last = sql(`SELECT id,state,receipt,signed FROM takedown_decisions
    WHERE filing=? AND item=? ORDER BY seq DESC LIMIT 1`, filing, item)[0];
  if (last) check(!sql("SELECT 1 FROM takedown_notices WHERE decision=? AND dispute IS NOT NULL", last.id).length);
  const current = last?.state ?? (review.credible && !review.silent ? "annotated" : "clear");
  const confirm = event.operation === "grant-takedown" && current === "suspended" &&
    JSON.parse(last.signed).event.operation === "decide-takedown";
  const finding = event.operation === "find-bad-faith";
  if (finding) check(!sql("SELECT 1 FROM takedown_findings WHERE filing=?", filing).length);
  check(target && proof && prior === (last?.id ?? null) && (current !== state || confirm || finding) &&
    event.at >= JSON.parse(last?.receipt ?? row.receipt).event.timestamp);
  const result = { decision: true, classification: row.classification, caseId: row.case_id,
    target, from: current, basis: "operator-call", evidence: null };
  // A lift must remain possible after a transfer, withdrawal or owner change.
  if (state === "clear" || (current === "suspended" && state === "annotated")) return result;
  const ref = trust.subject(target, event.actor);
  check(ref && ref.id === target.id && ref.namespace === target.namespace && ref.scope === target.scope &&
    ref.proof === proof.proof && canReadNamespace(ref.classification, ceiling));
  const root = target.namespace && catalogRoot(sql, target.namespace);
  if (target.namespace) check(root && root.era === proof.era && canReadNamespace(root.classification, ceiling));
  if (ref.classification === "private" || root?.classification === "private") result.classification = "private";
  if (state === "annotated") return result;
  result.owner = noticeOwner(trust, target, root);
  const { type } = source.data;
  if (type === "T3") {
    check(activeAccount(sql, source.actor) && review.tier === "ownership" &&
      (root?.owner === source.actor || (root?.owner.startsWith("group:") && graph(proof.membership) &&
        trust.membership?.(root.owner, source.actor, source.operation, target.namespace, root.era) === proof.membership)));
    return { ...result, basis: "ownership", evidence: root.era };
  }
  if (target.scope === "namespace-resolution") {
    // T4 alone can never shut down a namespace, even with an operator call.
    check(type !== "T4");
    const evidence = trust.pervasive?.(target.namespace, root.era, filing);
    check(graph(evidence));
    return { ...result, basis: "pervasive", evidence };
  }
  if (review.tier === "provenance") return { ...result, basis: "provenance", evidence: review.basis };
  // A statement or first-publish evidence alone never suspends. The signed
  // operator call and its required reason are the independent decision.
  return result;
}

export function appendDecision(sql, id, signed, review, receipt) {
  const { actor, nonce, data: { filing, item, state, rationale } } = signed.event;
  if (review.classification === "private")
    sql("UPDATE takedown_cases SET classification='private' WHERE id=?", review.caseId);
  sql(`INSERT INTO takedown_decisions(id,filing,item,actor,nonce,state,rationale,signed,review,receipt)
    VALUES(?,?,?,?,?,?,?,?,?,?)`, id, filing, item, actor, nonce, state, rationale,
  JSON.stringify(signed), JSON.stringify(review), JSON.stringify(receipt));
  if (state === "suspended") queueNotice(sql, id, review, receipt.event.timestamp);
}
