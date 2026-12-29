// #32561 private user reports. A personal account is not a graph
// resolution target. No report or disposition changes access to it.
import { record } from "./account-notification-events.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";
import { activeAccount } from "./namespace-state.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";

const graph = value => typeof value === "string" && stableId.test(value);
function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

export function initializeAccountReports(sql) {
  sql("CREATE TABLE IF NOT EXISTS account_reports(" +
    "seq INTEGER PRIMARY KEY,id TEXT UNIQUE NOT NULL,actor TEXT NOT NULL,nonce TEXT NOT NULL," +
    "report TEXT UNIQUE REFERENCES account_reports(id),signed TEXT NOT NULL,review TEXT NOT NULL," +
    "receipt TEXT NOT NULL,UNIQUE(actor,nonce))");
  sql(`CREATE INDEX IF NOT EXISTS account_reports_by_case
    ON account_reports(json_extract(review,'$.caseId'),seq) WHERE report IS NULL`);
  for (const op of ["UPDATE", "DELETE"]) sql("CREATE TRIGGER IF NOT EXISTS preserve_account_reports_" + op +
    " BEFORE " + op + " ON account_reports BEGIN SELECT RAISE(ABORT,'immutable account report'); END");
}

export function validateAccountReport({ operation, data, actor }, ruling) {
  const { reason } = data;
  check(typeof reason === "string" && reason.trim().length && reason.length <= 2048 &&
    !/[\p{Bidi_Control}\u0000]/u.test(reason));
  if (ruling) {
    check(operation === "review-user-report" && Object.keys(data).join() === "decision,reason,report" &&
      ["refer", "dismiss"].includes(data.decision) && graph(data.report));
    return;
  }
  check(operation === "file-user-report" && Object.keys(data).join() === "evidence,reason,target" &&
    validPersonID(data.target) && data.target !== actor);
  check(Array.isArray(data.evidence) && data.evidence.length <= 32);
  const ids = new Set();
  for (const item of data.evidence) {
    check(item && Object.keys(item).join() === "id,kind" &&
      ["provenance", "first-publish", "support"].includes(item.kind) && graph(item.id) && !ids.has(item.id));
    ids.add(item.id);
  }
}

export function accountReportRows(sql, trust, session, id) {
  const actor = session.id;
  check(graph(id) && session.root === actor && trust.operator(actor) === true &&
    canReadNamespace("private", trust.ceiling(actor)) && trust.canReadReview?.(actor, id) === true);
  const rows = sql("SELECT * FROM account_reports WHERE (id=? AND report IS NULL) OR report=? ORDER BY seq", id, id);
  check(rows[0]?.id === id && rows.length <= 2);
  return rows;
}

// Do not let a graph case, a cursor or an unrelated report grant
// personal review rights. Consult the same ordered, filtered list from
// either side of a mixed case. A hidden report leaves no count or offset.
export function* visibleAccountReportIds(sql, trust, session, caseId, seq = 0, except = "") {
  const actor = session.id;
  if (session.root !== actor || trust.operator(actor) !== true ||
      !canReadNamespace("private", trust.ceiling(actor))) return;
  for (;;) {
    const rows = sql(`SELECT id,seq FROM account_reports WHERE report IS NULL
      AND json_extract(review,'$.caseId')=? AND seq>? AND id<>? ORDER BY seq LIMIT 16`,
    caseId, seq, except);
    for (const row of rows) {
      seq = row.seq;
      if (trust.canReadReview?.(actor, row.id) === true) yield row.id;
    }
    if (rows.length < 16) return;
  }
}

// Return only authorized report IDs from the same attested matter. The
// cursor is itself an authorized filing, never a hidden row or count.
export function relatedAccountReports(sql, trust, session, report, after) {
  const { caseId } = JSON.parse(report.review);
  if (caseId === undefined) {
    check(after === null);
    return null;
  }
  check(graph(caseId));
  let seq = 0;
  if (after !== null) {
    check(after !== report.id);
    const [anchor] = accountReportRows(sql, trust, session, after);
    check(JSON.parse(anchor.review).caseId === caseId);
    seq = anchor.seq;
  }
  const items = [];
  for (const id of visibleAccountReportIds(sql, trust, session, caseId, seq, report.id)) {
    if (items.length === 8) return { caseId, items, next: items.at(-1)[0].id };
    items.push(accountReportRows(sql, trust, session, id));
  }
  return { caseId, items, next: null };
}

// A trusted projection resolves a current, accessible account. Never
// infer a reporting right from the presence of an account in storage.
export function assessAccountReport(sql, trust, event, session, ruling) {
  const { actor, data } = event;
  if (ruling) {
    const [filing, decision] = accountReportRows(sql, trust, session, data.report);
    check(!decision && filing.actor !== actor && JSON.parse(filing.signed).event.data.target !== actor);
    return { classification: "private", accountReport: true, report: data.report };
  }
  check(trust.goodStanding(actor) === true);
  const account = trust.reportableAccount?.(actor, data.target), ceiling = trust.ceiling(actor);
  check(account?.id === data.target && graph(account.proof) &&
    canReadNamespace(account.classification, ceiling) && activeAccount(sql, data.target));
  const evidence = data.evidence.map(item => {
    const ref = trust.evidence(item, actor, event);
    check(ref?.id === item.id && ref.kind === item.kind && graph(ref.proof) &&
      canReadNamespace(ref.classification, ceiling));
    return ref.proof;
  });
  // The same normalized matter used for graph intake can join private
  // user reports. The filing itself cannot nominate a matter or a case.
  const matter = trust.accountReportMatter?.(event) ?? null;
  check(matter === null || graph(matter));
  const caseId = matter && graphRecord({ schema: "id.takedown.case/v1", matter }).id;
  return { classification: "private", accountReport: true, report: null, subject: account.proof, evidence,
    ...(caseId && { caseId }) };
}

export function appendAccountReport(sql, id, signed, review, receipt) {
  const { actor, nonce } = signed.event;
  sql("INSERT INTO account_reports(id,actor,nonce,report,signed,review,receipt) VALUES(?,?,?,?,?,?,?)",
    id, actor, nonce, review.report, JSON.stringify(signed), JSON.stringify(review), JSON.stringify(receipt));
  if (review.report === null)
    record(sql, id, "user", "private", receipt.event.timestamp);
}
