// Private #32529 intake. Only the account catalog supplies the session,
// trust projections and signing authority. Reports are not dispute commands:
// this module has no freeze, suspension, publication or notification sender.
import { snapshotControl, verifyControl } from "./namespace-control-signatures.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { graphRecord, stableId, verifyActionReceipt } from "./namespace-registry.mjs";
import { activeAccount, catalogRoot, initializeControl } from "./namespace-state.mjs";

const graph = s => typeof s === "string" && stableId.test(s);
const hex = s => typeof s === "string" && /^[a-f0-9]{64}$/.test(s);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const key = pin => crypto.subtle.importKey("raw", Uint8Array.from(pin.match(/../g), h => parseInt(h, 16)),
  "Ed25519", false, ["verify"]);
const requestId = signed => graphRecord({ schema: "id.takedown.request/v1", signed }).id;
const reviewId = review => graphRecord({ schema: "id.takedown.assessment/v1", review }).id;
const eventId = (signed, review, receipt) =>
  graphRecord({ schema: "id.takedown.filing/v1", signed, review, receipt }).id;
const ladder = Object.freeze(["provenance", "first-publish", "statement", "ownership"]);

function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

// snapshotControl already excludes non-data fields, bounds the signed
// envelope, orders object keys, and freezes the complete command.
function fields(data, expected) {
  check(data && !Array.isArray(data) && typeof data === "object" && Object.keys(data).join() === expected);
}

function validate(event) {
  check(event.operation === "request-takedown");
  fields(event.data, "evidence,reason,targets,type");
  const { type, reason, targets, evidence } = event.data;
  check(["T1", "T2", "T3", "T4"].includes(type) && typeof reason === "string" &&
    reason.trim().length && reason.length <= 2048 && !/[\p{Bidi_Control}\u0000]/u.test(reason));
  check(Array.isArray(targets) && targets.length >= 1 && targets.length <= 16);
  const seen = new Set();
  for (const target of targets) {
    fields(target, "id,namespace,scope");
    const { scope, id, namespace } = target;
    check(["object", "binding", "name", "namespace-resolution"].includes(scope) && graph(id) &&
      (graph(namespace) || (scope === "object" && type !== "T3" && namespace === null)) &&
      (scope !== "namespace-resolution" || id === namespace) && !seen.has(scope + ":" + id));
    seen.add(scope + ":" + id);
  }
  // A signed reason is the statement itself. Supporting material consists
  // of scoped immutable references, never direct URLs or inline attachments.
  check(Array.isArray(evidence) && evidence.length <= 32);
  const refs = new Set();
  for (const item of evidence) {
    fields(item, "id,kind");
    check(["provenance", "first-publish", "support"].includes(item.kind) && graph(item.id) && !refs.has(item.id));
    refs.add(item.id);
  }
}

export class TakedownIntake {
  #accounts;
  #authority;
  #trust;

  constructor(accounts, trust) {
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
    return { matter: stamp.matter, subjects, evidence, classification, tier, basis, credible: stamp.credible };
  }

  async #authenticated(request) {
    check(request.method === "POST" && request.headers.get("origin") === new URL(request.url).origin);
    const session = await this.#accounts.sessionInfo(request);
    this.#session(session);
    return session;
  }

  async file(request, input) {
    const signed = snapshotControl(input), { event } = signed;
    validate(event);
    const session = await this.#authenticated(request);
    const { sql, atomic } = this.#authority;
    const { actor, nonce } = event;
    check(actor === session.id);
    const pin = this.#trust.key(actor);
    check(hex(pin) && await verifyControl(await key(pin), signed));
    const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
    check(hex(home));
    const previous = () => {
      this.#identity(session, event, pin, home);
      const row = sql("SELECT id,signed FROM takedown_filings WHERE actor=? AND nonce=?", actor, nonce)[0];
      if (!row) return null;
      check(JSON.stringify(signed) === row.signed);
      return { id: row.id };
    };
    const before = atomic(() => {
      const result = previous();
      if (result) return { result };
      return { review: this.#assessment(event) };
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
      check(Date.now() >= at && same(this.#assessment(event), review));
      const caseId = graphRecord({ schema: "id.takedown.case/v1", matter: review.matter }).id;
      const row = sql(`INSERT INTO takedown_cases(id,matter,classification,opened,filings) VALUES(?,?,?,?,1)
        ON CONFLICT(matter) DO UPDATE SET filings=filings+1,
          classification=CASE WHEN excluded.classification='private' THEN 'private' ELSE classification END
        RETURNING id`, caseId, review.matter, review.classification, at)[0];
      check(row.id === caseId);
      sql(`INSERT INTO takedown_filings(id,case_id,actor,nonce,signed,review,receipt)
        VALUES(?,?,?,?,?,?,?)`, id, caseId, actor, nonce,
      JSON.stringify(signed), JSON.stringify(review), JSON.stringify(receipt));
      // Never disclose a match with another filer or an assessment.
      return { id };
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

  async reports(request, caseId, { after = 0, limit = 8 } = {}) {
    const session = await this.#authenticated(request);
    check(graph(caseId) && Number.isSafeInteger(after) && after >= 0 &&
      Number.isInteger(limit) && limit > 0 && limit <= 16);
    const { sql, atomic } = this.#authority;
    const read = () => atomic(() => {
      const ceiling = this.#operator(session);
      const row = sql("SELECT matter,classification FROM takedown_cases WHERE id=?", caseId)[0];
      check(row && canReadNamespace(row.classification, ceiling));
      const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
      const filings = sql("SELECT * FROM takedown_filings WHERE case_id=? AND seq>? ORDER BY seq LIMIT ?",
        caseId, after, limit);
      return { home, ...row, filings };
    });
    const state = read();
    const reports = [];
    for (const row of state.filings) {
      const signed = snapshotControl(JSON.parse(row.signed));
      const review = JSON.parse(row.review), receipt = JSON.parse(row.receipt), stamp = receipt.event;
      validate(signed.event);
      check(row.actor === signed.event.actor && row.nonce === signed.event.nonce &&
        eventId(signed, review, receipt) === row.id && review.matter === state.matter &&
        canReadNamespace(review.classification, state.classification) &&
        stamp.classification === review.classification && stamp.action === requestId(signed) &&
        stamp.member === null && stamp.underDispute === undefined &&
        stamp.chain === reviewId(review) && stamp.timestamp >= signed.event.at &&
        await verifyActionReceipt(receipt, state.home) && await verifyControl(await key(stamp.key), signed));
      reports.push({ accuser: row.actor, seq: row.seq, id: row.id, review, signed, receipt });
    }
    // Includes an operator, ceiling and active session recheck. A report
    // merging a private target while the page was checked seals the case.
    check(same(read(), state));
    return { caseId, ladder, reports };
  }
}
