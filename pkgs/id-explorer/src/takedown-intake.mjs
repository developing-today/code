// Private #32529 intake and #32530 operator decisions. Only the account
// catalog supplies session, trust projections and signing authority.
// Neither a report nor a notice can suspend a target or freeze control.
import { accountReportRows, appendAccountReport, assessAccountReport, relatedAccountReports,
  validateAccountReport, visibleAccountReportIds } from "./account-reports.mjs";
import { validateTakedownRequest } from "./takedown-request.mjs";
import { deliverPeerNotice, receivePeerDelivery } from "./takedown-delivery.mjs";
import { initializePeerNotices, issuePeerNotice, peerNotices, retainPeerNotice } from "./takedown-peers.mjs";
import { snapshotControl, verifyControl } from "./namespace-control-signatures.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { graphRecord, stableId, verifyActionReceipt } from "./namespace-registry.mjs";
import { activeAccount, catalogRoot, initializeControl } from "./namespace-state.mjs";
import { AccountNotifications, notifyIntake } from "./account-notifications.mjs";
import { assessCopyright, initializeCopyright, readContact, saveContact, validateCopyright } from "./takedown-copyright.mjs";
import { appendModeration, assessModeration, holdFiling, initializeTransparency, logAccountDisposition, logDecision, moderationSource,
  pendingFilings, publicTransparency, screenFiling, transparency, usernameHidden, validateModeration } from "./takedown-transparency.mjs";
import { appendReview, assessReview, initializeCounters, notices, reviewSource, validateReview } from "./takedown-counters.mjs";
import { appendDecision, assessDecision, decisionCase, indexFiling,
  initializeDecisions, validateDecision } from "./takedown-decisions.mjs";

const graph = s => typeof s === "string" && stableId.test(s);
const hex = s => typeof s === "string" && /^[a-f0-9]{64}$/.test(s);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const key = pin => crypto.subtle.importKey("raw", Uint8Array.from(pin.match(/../g), h => parseInt(h, 16)),
  "Ed25519", false, ["verify"]);
const requestId = signed => graphRecord({ schema: signed.event.operation === "file-user-report" ?
  "id.account.report/v1" : signed.event.operation === "review-user-report" ? "id.account.report-ruling/v1" :
  signed.event.operation === "review-takedown" ?
  "id.takedown.review/v1" : signed.event.operation !== "request-takedown" ?
  "id.takedown.operator/v1" : "id.takedown.request/v1", signed }).id;
const reviewId = review => graphRecord({ schema: "id.takedown.assessment/v1", review }).id;
const eventId = (signed, review, receipt) =>
  graphRecord({ schema: review.accountReport ? "id.account.report-event/v1" : review.moderation ? "id.takedown.moderation/v1" :
    review.workflow ? "id.takedown.review-event/v1" : review.decision ? "id.takedown.decision/v1" : "id.takedown.filing/v1", signed, review, receipt }).id;
const ladder = Object.freeze(["provenance", "first-publish", "statement", "ownership"]);

function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

export class TakedownIntake {
  #accounts;
  #authority;
  #trust;

  constructor(accounts, trust, activity = trust) {
    this.#accounts = accounts;
    this.#authority = accounts.namespaces;
    this.#trust = trust;
    const { sql } = this.#authority;
    initializeControl(sql);
    sql(`CREATE TABLE IF NOT EXISTS takedown_cases(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, matter TEXT UNIQUE NOT NULL,
      classification TEXT NOT NULL CHECK(classification IN ('internal','private')),
      opened INTEGER NOT NULL, filings INTEGER NOT NULL)`);
    sql(`CREATE TABLE IF NOT EXISTS takedown_filings(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, case_id TEXT NOT NULL REFERENCES takedown_cases(id),
      actor TEXT NOT NULL, nonce TEXT NOT NULL, signed TEXT NOT NULL, review TEXT NOT NULL, receipt TEXT NOT NULL,
      UNIQUE(actor,nonce))`);
    sql("CREATE INDEX IF NOT EXISTS filings_by_case ON takedown_filings(case_id,seq)");
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_filing_${op}
      BEFORE ${op} ON takedown_filings BEGIN SELECT RAISE(ABORT,'immutable filing'); END`);
    initializeDecisions(this.#authority);
    initializeCounters(sql);
    initializeTransparency(sql);
    initializePeerNotices(sql);
    initializeCopyright(sql);
    this.notifications = new AccountNotifications(accounts, trust, activity);
  }

  #session(session) {
    check(session && session.expires > Date.now());
    const active = this.#accounts.links.identity(session.sessionHash);
    check(active?.id === session.id && active.root === session.root && activeAccount(this.#authority.sql, session.id));
    return session.id;
  }

  #identity(session, event, pin, home) {
    const { sql } = this.#authority;
    const actor = this.#session(session);
    check(event.actor === actor && this.#trust.key(actor) === pin &&
      sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home === home);
    const primary = sql("SELECT id FROM primary_namespaces WHERE actor=?", actor)[0];
    check(primary.id === event.namespace && catalogRoot(sql, primary.id).era === event.era);
  }

  // The host resolves each reference for this account and supplies the
  // verified matter, evidence tier and credibility. Re-evaluate standing,
  // subject membership and ownership at commit after the issuer signs.
  #assessment(event) {
    const { actor, data } = event;
    const trust = this.#trust;
    const ceiling = trust.ceiling(actor);
    if (data.type === "T4") check(trust.goodStanding(actor) === true);
    let classification = "internal";
    const subjects = data.targets.map(target => {
      const ref = trust.subject(target, actor);
      check(ref && graph(ref.proof) && ref.namespace === target.namespace && ref.id === target.id &&
        ref.scope === target.scope && canReadNamespace(ref.classification, ceiling));
      if (ref.classification === "private") classification = "private";
      const root = target.namespace && catalogRoot(this.#authority.sql, target.namespace);
      if (target.namespace) {
        check(root && canReadNamespace(root.classification, ceiling));
        if (root.classification === "private") classification = "private";
      }
      let membership = null;
      if (data.type === "T3" && root?.owner !== actor) {
        check(root?.owner.startsWith("group:"));
        membership = trust.membership?.(root.owner, actor, event.operation, target.namespace, root.era);
        check(graph(membership));
      }
      return { proof: ref.proof, era: root?.era ?? null, membership };
    });
    const evidence = data.evidence.map(item => {
      const ref = trust.evidence(item, actor, event);
      check(ref && graph(ref.proof) && ref.id === item.id && ref.kind === item.kind &&
        canReadNamespace(ref.classification, ceiling));
      if (ref.classification === "private") classification = "private";
      return ref.proof;
    });
    const rights = assessCopyright(event, trust, ceiling);
    if (rights?.some(rule => rule.classification === "private")) classification = "private";
    const stamp = trust.assess(event);
    check(graph(stamp?.matter) && typeof stamp.credible === "boolean" &&
      ["internal", "private"].includes(stamp.classification));
    if (stamp.classification === "private") classification = "private";
    const tier = data.type === "T3" ? "ownership" : stamp.tier;
    check(ladder.includes(tier) && (tier !== "ownership" || data.type === "T3") &&
      (data.type !== "T2" || ["provenance", "first-publish"].includes(tier)));
    const corroborated = tier === "provenance" || tier === "first-publish";
    const basis = corroborated ? stamp.basis : null;
    if (corroborated)
      check(data.evidence.some(item => item.id === basis && item.kind === tier));
    const gate = screenFiling(this.#authority.sql, trust, event, stamp.grounds);
    return { matter: stamp.matter, subjects, evidence, classification, tier, basis, credible: stamp.credible, ...(rights ? { rights } : {}), ...gate };
  }

  async #authenticated(request) {
    check(request.method === "POST" && request.headers.get("origin") === new URL(request.url).origin);
    const session = await this.#accounts.sessionInfo(request);
    this.#session(session);
    return session;
  }

  file(request, input, contact = null) {
    return this.#record(request, input, "file", contact);
  }

  decide(request, input) {
    return this.#record(request, input, "decide");
  }

  review(request, input) {
    return this.#record(request, input, "review");
  }

  moderate(request, input) {
    return this.#record(request, input, "moderate");
  }

  reportUser(request, input) {
    return this.#record(request, input, "reportUser");
  }

  reviewUser(request, input) {
    return this.#record(request, input, "reviewUser");
  }

  // Re-verify both the original command and the home attestation before
  // revealing identities. Recheck the current review grant after every read.
  async accountReport(request, id, after = null) {
    const session = await this.#authenticated(request);
    const { result } = await this.#verifiedReport(session, id, after);
    return result;
  }

  async #verifiedReport(session, id, after) {
    const { sql, atomic } = this.#authority;
    const read = () => {
      this.#session(session);
      const rows = accountReportRows(sql, this.#trust, session, id);
      const related = relatedAccountReports(sql, this.#trust, session, rows[0], after);
      if (related) {
        const graphCase = sql("SELECT classification FROM takedown_cases WHERE id=?", related.caseId)[0];
        related.graphCase = !!graphCase && canReadNamespace(graphCase.classification, this.#operator(session));
      }
      return { rows, related, home: sql("SELECT home FROM namespace_signer WHERE slot=1")[0].home };
    };
    const state = atomic(read);
    async function verify(row, filing) {
      const signed = snapshotControl(JSON.parse(row.signed));
      const review = JSON.parse(row.review), receipt = JSON.parse(row.receipt), stamp = receipt.event;
      const ruling = row.report !== null;
      validateAccountReport(signed.event, ruling);
      check(review.accountReport === true && review.classification === "private" && review.report === row.report &&
        (ruling ? signed.event.data.report === filing && row.report === filing : row.id === filing) &&
        signed.event.actor === row.actor &&
        signed.event.nonce === row.nonce && eventId(signed, review, receipt) === row.id &&
        stamp.classification === "private" && stamp.action === requestId(signed) &&
        stamp.member === null && stamp.underDispute === undefined && stamp.chain === reviewId(review) &&
        stamp.timestamp >= signed.event.at && await verifyActionReceipt(receipt, state.home) &&
        await verifyControl(await key(stamp.key), signed));
      return { id: row.id, signed, review, receipt };
    }
    const report = await verify(state.rows[0], id);
    const ruling = state.rows[1] ? await verify(state.rows[1], id) : null;
    const result = { report, ruling };
    if (state.related) {
      const { caseId, items, next } = state.related;
      const reports = [];
      for (const [filing, decision] of items) {
        const linked = await verify(filing, filing.id);
        check(linked.review.caseId === caseId);
        const outcome = decision ? await verify(decision, filing.id) : null;
        const { actor, data } = linked.signed.event;
        reports.push({ id: filing.id, reporter: actor, target: data.target,
          decision: outcome?.signed.event.data.decision ?? null });
      }
      result.related = { caseId, reports, next, graphCase: state.related.graphCase };
    }
    const current = () => check(same(read(), state));
    atomic(current);
    return { result, current };
  }

  // Private host binding for AccountAdministration. The independent
  // account/network decision and this case event share one transaction.
  async prepareAccountDisposition(authority, session, signed) {
    const { actor, data, at, operation } = signed.event;
    const link = data.disposition;
    check(this.#authority === authority && actor === session.id &&
      ["set-login-access", "set-profile-visibility", "set-response-access"].includes(operation) &&
      link && Object.keys(link).join() === "caseId,rationale,report,ruling" &&
      [link.caseId, link.report, link.ruling].every(graph) &&
      ["impersonation", "fraud-deception", "abusive-content", "misattribution", "other-with-note"].includes(link.rationale));
    const { result, current } = await this.#verifiedReport(session, link.report, null);
    const { report, ruling, related } = result;
    const account = report.signed.event.data.target;
    check(related?.graphCase && related.caseId === link.caseId && ruling?.id === link.ruling &&
      ruling.signed.event.data.decision === "refer" && at >= ruling.receipt.event.timestamp &&
      actor !== account && actor !== report.signed.event.actor);
    const connection = () => {
      check(activeAccount(authority.sql, account));
      if (data.kind === "user") {
        check(data.id === account);
        return null;
      }
      check(data.kind === "ip" && operation === "set-login-access" && graph(data.id));
      const proof = this.#trust.reportConnection?.({ actor, account, caseId: link.caseId,
        report: link.report, connection: data.id });
      check(graph(proof));
      return proof;
    };
    const proof = connection();
    return receipt => {
      current();
      check(connection() === proof);
      logAccountDisposition(authority.sql, this.#trust, receipt, signed);
      return true;
    };
  }

  async #record(request, input, mode, contact = null) {
    const decision = mode === "decide", workflow = mode === "review";
    const signed = snapshotControl(input), { event } = signed;
    const moderate = mode === "moderate";
    const account = mode === "reportUser" || mode === "reviewUser", ruling = mode === "reviewUser";
    if (account) validateAccountReport(event, ruling);
    else if (moderate) validateModeration(event);
    else if (workflow) validateReview(event);
    else if (decision) validateDecision(event);
    else validateTakedownRequest(event);
    const captured = mode === "file" ? validateCopyright(event, contact) : null;
    const session = await this.#authenticated(request);
    const { sql, atomic } = this.#authority;
    const { actor, nonce } = event;
    check(actor === session.id);
    const pin = this.#trust.key(actor);
    check(hex(pin) && await verifyControl(await key(pin), signed));
    const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
    check(hex(home));
    const assess = () => account ? assessAccountReport(sql, this.#trust, event, session, ruling) :
      moderate ? assessModeration(sql, this.#trust, event, this.#operator(session),
      original => this.#assessment(original)) :
      workflow ? assessReview(sql, this.#trust, event) :
      decision ? assessDecision(sql, this.#trust, event, this.#operator(session)) :
      this.#assessment(event);
    const previous = () => {
      this.#identity(session, event, pin, home);
      if (ruling) accountReportRows(sql, this.#trust, session, event.data.report);
      if (moderate) moderationSource(sql, event, this.#operator(session));
      if (workflow) reviewSource(sql, this.#trust, event);
      if (decision) decisionCase(sql, event.data.filing, this.#operator(session));
      // workerd caps a compound SELECT at five terms. Both reads are
      // inside the same transaction and share the same nonce space.
      const row = sql("SELECT id,signed FROM account_reports WHERE actor=? AND nonce=?", actor, nonce)[0] ??
        sql(`SELECT id,signed FROM takedown_filings WHERE actor=?1 AND nonce=?2
        UNION ALL SELECT id,signed FROM takedown_holds WHERE actor=?1 AND nonce=?2
        UNION ALL SELECT id,signed FROM takedown_moderation WHERE actor=?1 AND nonce=?2
        UNION ALL SELECT id,signed FROM takedown_review_events WHERE actor=?1 AND nonce=?2
        UNION ALL SELECT id,signed FROM takedown_decisions WHERE actor=?1 AND nonce=?2`, actor, nonce)[0];
      if (!row) return null;
      check(JSON.stringify(signed) === row.signed);
      return { id: row.id };
    };
    const before = atomic(() => {
      const result = previous();
      if (result) return { result };
      return { review: assess() };
    });
    if (before.result) return before.result;
    const { review } = before, at = Date.now();
    check(event.at <= at);
    const action = requestId(signed), chain = reviewId(review);
    const receipt = await this.#authority.attestAction(action, chain, null, review.classification, pin, at);
    const stamp = receipt.event;
    check(stamp.action === action && stamp.chain === chain && stamp.member === null &&
      stamp.underDispute === undefined && stamp.key === pin && stamp.classification === review.classification &&
      stamp.timestamp === at && await verifyActionReceipt(receipt, home));
    const id = eventId(signed, review, receipt);
    return atomic(() => {
      const result = previous();
      if (result) return result;
      check(Date.now() >= at && same(assess(), review));
      if (account) {
        appendAccountReport(sql, id, signed, review, receipt);
        return { id };
      }
      if (moderate) {
        appendModeration(sql, id, signed, review, receipt, (...args) => this.#open(...args));
        return { id };
      }
      if (workflow) {
        appendReview(sql, this.#trust, id, signed, review, receipt);
        return { id };
      }
      if (decision) {
        appendDecision(sql, id, signed, review, receipt);
        logDecision(sql, this.#trust, id, signed, review, at);
        return { id };
      }
      if (review.hold) holdFiling(sql, id, signed, review, receipt);
      else this.#open(id, signed, review, receipt);
      if (captured) saveContact(sql, id, captured);
      notifyIntake(sql, id, event, review, at);
      return { id };
    });
  }

  #open(id, signed, review, receipt) {
    const { event } = signed, { actor, nonce } = event, { sql } = this.#authority;
    const at = receipt.event.timestamp;
    const caseId = graphRecord({ schema: "id.takedown.case/v1", matter: review.matter }).id;
    const row = sql(`INSERT INTO takedown_cases(id,matter,classification,opened,filings) VALUES(?,?,?,?,1)
      ON CONFLICT(matter) DO UPDATE SET filings=filings+1,
        classification=CASE WHEN excluded.classification='private' THEN 'private' ELSE classification END
      RETURNING id`, caseId, review.matter, review.classification, at)[0];
    check(row.id === caseId);
    sql(`INSERT INTO takedown_filings(id,case_id,actor,nonce,signed,review,receipt)
      VALUES(?,?,?,?,?,?,?)`, id, caseId, actor, nonce,
    JSON.stringify(signed), JSON.stringify(review), JSON.stringify(receipt));
    indexFiling(sql, id, event, review);
  }

  async contact(request, filing) {
    const session = await this.#authenticated(request);
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      this.#operator(session);
      return readContact(sql, filing, this.#session(session), this.#trust);
    });
  }

  async pending(request, { after = 0, limit = 16 } = {}) {
    const session = await this.#authenticated(request);
    check(Number.isSafeInteger(after) && after >= 0 && Number.isInteger(limit) && limit > 0 && limit <= 32);
    const { sql, atomic } = this.#authority;
    return atomic(() => pendingFilings(sql, this.#operator(session), after, limit));
  }

  // This host projection never accepts a caller-provided classification.
  publicLog(page) {
    const { sql, atomic } = this.#authority;
    return atomic(() => publicTransparency(sql, this.#trust, page));
  }

  // The trusted host mounts this read separately from all operator APIs.
  // Never use a session, browser-controlled ceiling or cached projection.
  publicLogResponse(request) {
    const headers = { "cache-control": "no-store", "referrer-policy": "no-referrer",
      "x-content-type-options": "nosniff" };
    const refuse = status => Response.json({ refused: true }, { status, headers });
    const url = new URL(request.url);
    if (url.protocol !== "https:" || url.pathname !== "/takedowns/log") return refuse(404);
    if (request.method !== "GET") {
      headers.allow = "GET";
      return refuse(405);
    }
    if (url.search.length > 512) return refuse(400);
    const page = {};
    for (const [name, value] of url.searchParams) {
      if (Object.hasOwn(page, name)) return refuse(400);
      if (name === "limit" && /^[1-9][0-9]?$/.test(value) && Number(value) <= 64)
        page.limit = Number(value);
      else if ((name === "after" || name === "caseId") && graph(value)) page[name] = value;
      else return refuse(400);
    }
    try { return Response.json(this.publicLog(page), { headers }); }
    catch { return refuse(503); }
  }

  async peerNotice(request, provenance) {
    const session = await this.#authenticated(request);
    return issuePeerNotice(this.#authority, this.#trust, provenance, () => this.#operator(session));
  }

  async deliverPeerNotice(request, input) {
    const { home, provenance } = input;
    check(Object.keys(input).sort().join() === "home,provenance" && hex(home) && graph(provenance));
    const session = await this.#authenticated(request);
    return deliverPeerNotice(this.#authority, this.#trust, home, provenance, request.signal, () => {
      this.#operator(session);
      check(session.id === session.root);
      return session.id;
    });
  }

  receivePeerDelivery(request) {
    return receivePeerDelivery(this.#authority, this.#trust, request);
  }

  // The private host supplies a bounded packet from an independent home.
  // This method cannot create a case, publish or change local enforcement.
  receivePeerNotice(input) {
    return retainPeerNotice(this.#authority, this.#trust, input);
  }

  async peerNotices(request, page) {
    const session = await this.#authenticated(request);
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      this.#operator(session);
      return peerNotices(sql, this.#trust, page);
    });
  }

  // Private admin control metadata must never be inferred from, or
  // attached to, a public receipt. The latest action may itself be hidden.
  async logReview(request, { caseId, after = null, prior = null }) {
    const session = await this.#authenticated(request);
    check(graph(caseId) && ((after === null && prior === null) || (graph(after) && graph(prior))));
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      const ceiling = this.#operator(session);
      const row = sql("SELECT classification,filings FROM takedown_cases WHERE id=?", caseId)[0];
      check(row && canReadNamespace(row.classification, ceiling));
      const head = sql("SELECT event FROM takedown_log WHERE case_id=? ORDER BY seq DESC LIMIT 1", caseId)[0]?.event ?? null;
      if (after !== null) check(prior === head &&
        sql("SELECT 1 FROM takedown_log WHERE case_id=? AND event=?", caseId, after).length === 1);
      const page = transparency(sql, this.#trust, { caseId, after, limit: 17 });
      const entries = page.cases[0]?.entries ?? [];
      return { caseId, filings: row.filings, prior: head, anonymous: usernameHidden(sql, caseId),
        entries: entries.slice(0, 16), next: entries.length > 16 ? entries[15].provenance : null };
    });
  }

  #operator(session) {
    const actor = this.#session(session);
    const ceiling = this.#trust.ceiling(actor);
    check(this.#trust.operator(actor) === true && canReadNamespace("internal", ceiling));
    return ceiling;
  }

  async queue(request, { after = 0, limit = 32 } = {}) {
    const session = await this.#authenticated(request);
    check(Number.isSafeInteger(after) && after >= 0 && Number.isInteger(limit) && limit > 0 && limit <= 64);
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      const ceiling = this.#operator(session);
      return sql(`SELECT c.seq,c.id,c.opened,c.filings,c.classification,
        (SELECT actor FROM takedown_filings WHERE case_id=c.id ORDER BY seq LIMIT 1) AS accuser
        FROM takedown_cases c WHERE c.seq>? AND (c.classification='internal' OR ?=1)
        ORDER BY c.seq LIMIT ?`, after, Number(canReadNamespace("private", ceiling)), limit);
    });
  }

  async notices(request, { pending = false, review = false, after = 0, limit = 16,
    bucket = null, decision = null } = {}) {
    const session = await this.#authenticated(request);
    check(typeof pending === "boolean" && typeof review === "boolean" && !(pending && review) &&
      (bucket === null || (pending && ["due", "held"].includes(bucket))) &&
      (decision === null || (graph(decision) && after === 0)) &&
      Number.isSafeInteger(after) && after >= 0 &&
      Number.isInteger(limit) && limit > 0 && limit <= 64);
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      if (pending || review) this.#operator(session);
      const rows = notices(sql, this.#trust, this.#session(session), pending, after, limit, review, bucket, decision);
      if (decision && !pending) check(rows.length === 1);
      return rows;
    });
  }

  reports(request, caseId, page) {
    return this.#history(request, caseId, "file", page);
  }

  decisions(request, filing, page) {
    return this.#history(request, filing, "decide", page);
  }

  reviews(request, decision, page) {
    return this.#history(request, decision, "review", page);
  }

  async #history(request, subject, mode, { after = 0, limit = 8, includeAccounts = false } = {}) {
    const decision = mode === "decide", workflow = mode === "review";
    const session = await this.#authenticated(request);
    check(typeof includeAccounts === "boolean" && (!includeAccounts || mode === "file"));
    check(graph(subject) && Number.isSafeInteger(after) && after >= 0 &&
      Number.isInteger(limit) && limit > 0 && limit <= 16);
    const { sql, atomic } = this.#authority;
    const read = () => atomic(() => {
      const ceiling = this.#operator(session);
      const caseId = workflow ? JSON.parse(sql("SELECT review FROM takedown_decisions WHERE id=?", subject)[0]?.review ?? "{}").caseId :
        decision ? decisionCase(sql, subject, ceiling).case_id : subject;
      check(graph(caseId));
      const row = sql("SELECT matter,classification FROM takedown_cases WHERE id=?", caseId)[0];
      check(row && canReadNamespace(row.classification, ceiling));
      const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
      const query = workflow ? "SELECT * FROM takedown_review_events WHERE decision=?" :
        decision ? "SELECT * FROM takedown_decisions WHERE filing=?" :
        "SELECT * FROM takedown_filings WHERE case_id=?";
      const filings = sql(query + " AND seq>? ORDER BY seq LIMIT ?", subject, after, limit);
      // Only the live operator page may opt into a private navigation
      // reference. Keep it outside signed filings and public projections.
      if (includeAccounts && filings.length) {
        const link = visibleAccountReportIds(sql, this.#trust, session, caseId).next().value;
        if (link) for (const filing of filings)
          if (this.#trust.canReadReview(session.id, filing.id) === true) filing.accountReview = link;
      }
      return { home, caseId, ...row, filings };
    });
    const state = read();
    const reports = [];
    for (const row of state.filings) {
      const signed = snapshotControl(JSON.parse(row.signed));
      const review = JSON.parse(row.review), receipt = JSON.parse(row.receipt), stamp = receipt.event;
      if (workflow) {
        validateReview(signed.event);
        check(signed.event.data.decision === subject && review.workflow === true &&
          review.decision === subject && review.caseId === state.caseId);
      } else if (decision) {
        validateDecision(signed.event);
        const { filing, item, state: effect, rationale } = signed.event.data;
        check(filing === subject && row.item === item && row.state === effect && row.rationale === rationale &&
          review.decision === true && review.caseId === state.caseId);
      } else {
        validateTakedownRequest(signed.event);
        check(review.matter === state.matter);
      }
      check(row.actor === signed.event.actor && row.nonce === signed.event.nonce &&
        eventId(signed, review, receipt) === row.id &&
        canReadNamespace(review.classification, state.classification) &&
        stamp.classification === review.classification && stamp.action === requestId(signed) &&
        stamp.member === null && stamp.underDispute === undefined &&
        stamp.chain === reviewId(review) && stamp.timestamp >= signed.event.at &&
        await verifyActionReceipt(receipt, state.home) && await verifyControl(await key(stamp.key), signed));
      const role = workflow ? { actor: row.actor, dispute: row.dispute, effect: row.effect, reconsidered: row.reconsidered } :
        decision ? { operator: row.actor } : { accuser: row.actor,
          ...(row.accountReview && { accountReview: row.accountReview }) };
      reports.push({ ...role, seq: row.seq, id: row.id, review, signed, receipt });
    }
    // Includes an operator, ceiling and active session recheck. A report
    // merging a private target while the page was checked seals the case.
    check(same(read(), state));
    if (workflow) return { caseId: state.caseId, reviews: reports };
    return decision ? { caseId: state.caseId, decisions: reports } : { caseId: state.caseId, ladder, reports };
  }
}
