// Private SQL ledger. Row IDs select an immutable review, never an app
// alias. Approval does not publish anything or issue execution grants.
import { validPersonID } from "../src/linked-ids.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";

export function requireReview(ok) {
  if (!ok) throw Error("review-unavailable");
}

export function releasePosition(catalog, app) {
  return catalog.one("SELECT seq FROM release_history WHERE id=? ORDER BY seq DESC LIMIT 1", app)?.seq ?? 0;
}

export async function authenticate(host, request) {
  const { origin, accounts } = host;
  requireReview(new URL(request.url).protocol === "https:" && new URL(request.url).origin === origin &&
    request.method === "POST" && !request.body && request.headers.get("origin") === origin && !request.signal.aborted);
  const live = await accounts.sessionInfo(request);
  requireReview(live && live.root === live.id && validPersonID(live.id) &&
    /^[a-f0-9]{64}$/.test(live.sessionHash) && live.expires > Date.now() && !request.signal.aborted);
  return live;
}

function tables(catalog) {
  catalog.rows(`CREATE TABLE IF NOT EXISTS roc_reviews(
    seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE, app TEXT NOT NULL, publisher TEXT NOT NULL,
    actor TEXT NOT NULL, record TEXT NOT NULL, state TEXT NOT NULL, reason TEXT NOT NULL,
    decided_by TEXT, published_seq INTEGER)`);
  catalog.rows("CREATE INDEX IF NOT EXISTS roc_review_app ON roc_reviews(app,seq DESC)");
  catalog.rows(`CREATE TABLE IF NOT EXISTS roc_review_events(
    seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL, state TEXT NOT NULL,
    reason TEXT NOT NULL, actor TEXT NOT NULL, at INTEGER NOT NULL)`);
  catalog.rows("CREATE INDEX IF NOT EXISTS roc_review_audit ON roc_review_events(id,seq)");
}

function event(catalog, id, state, reason, actor) {
  catalog.rows("INSERT INTO roc_review_events(id,state,reason,actor,at) VALUES(?,?,?,?,?)",
    id, state, reason, actor, Date.now());
}

export function register(host, record) {
  const { catalog } = host;
  const { app, publisher, actor } = record;
  const { id, bytes } = graphRecord(record);
  requireReview(bytes.length <= 128 << 10);
  tables(catalog);
  const existing = catalog.one("SELECT record FROM roc_reviews WHERE id=?", id);
  if (existing) {
    requireReview(existing.record === JSON.stringify(record));
    return id;
  }
  requireReview(catalog.one("SELECT count(*) AS n FROM roc_reviews WHERE app=?", app).n < 256);
  const reason = "Ready to submit. No package changes yet.";
  catalog.rows(`INSERT INTO roc_reviews(id,app,publisher,actor,record,state,reason)
    VALUES(?,?,?,?,?,'draft',?)`, id, app, publisher, actor, JSON.stringify(record), reason);
  event(catalog, id, "draft", reason, actor);
  return id;
}

export function rowFor(host, id) {
  const { catalog, profile: { app, publisher } } = host;
  const row = catalog.one("SELECT * FROM roc_reviews WHERE id=? AND app=? AND publisher=?", id, app, publisher);
  requireReview(row && graphRecord(JSON.parse(row.record)).id === id);
  return row;
}

export function transition(host, id, prior, state, reason, actor, published = null) {
  const { catalog } = host;
  requireReview(catalog.one(`UPDATE roc_reviews SET state=?, reason=?,
    decided_by=CASE WHEN ?='approved' THEN ? ELSE decided_by END,
    published_seq=coalesce(?,published_seq) WHERE id=? AND state=? RETURNING id`,
    state, reason, state, actor, published, id, prior));
  event(catalog, id, state, reason, actor);
}

export function authorized(host, reviewer, record, role) {
  return reviewer !== record.actor && validPersonID(reviewer) &&
    host.reviewer?.(reviewer, record.app, role) === true;
}

// Reads survive a host restart. The queue contains no file bytes,
// cookies, signer handles, or client-selected review state.
export async function readRocReviews(request, host, before = Number.MAX_SAFE_INTEGER) {
  const { id } = await authenticate(host, request);
  const { catalog, profile: { app, publisher } } = host;
  requireReview(Number.isSafeInteger(before) && before > 0);
  tables(catalog);
  const reviewer = host.reviewer?.(id, app, "read") === true;
  if (!reviewer) catalog.publicationAllowance({ id }, { op: "allowance", namespace: publisher });
  const rows = catalog.rows(`SELECT * FROM roc_reviews WHERE app=? AND publisher=? AND seq<?
    AND (?=1 OR actor=?) ORDER BY seq DESC LIMIT 16`, app, publisher, before, reviewer ? 1 : 0, id);
  return rows.map(row => {
    const record = JSON.parse(row.record);
    requireReview(graphRecord(record).id === row.id);
    const history = catalog.rows("SELECT state,reason,actor,at FROM roc_review_events WHERE id=? ORDER BY seq", row.id);
    return { id: row.id, seq: row.seq, state: row.state, reason: row.reason, record, history };
  });
}

// Synchronous policy checks belong inside the final SQL transaction.
// Hosted service references need their own precise, live admission. The
// ledger alone never runs a service or authorizes any of its effects.
export function servicesAllowed(host, id, record) {
  return !record.services.length ||
    host.servicesAdmitted?.(id, record.manifest, [...record.services]) === true;
}

export async function decideRocReview(request, host, id, state, reason) {
  const { id: actor } = await authenticate(host, request);
  const { storage, catalog } = host;
  requireReview(["approved", "rejected", "revoked"].includes(state) &&
    typeof reason === "string" && reason.trim().length > 0 && reason.length <= 240 &&
    !/[\u0000-\u001f\u007f-\u009f]/u.test(reason));
  return storage.transactionSync(() => {
    const row = rowFor(host, id);
    const record = JSON.parse(row.record);
    const { app, publisher, buildSha256 } = record;
    requireReview(authorized(host, actor, record, state === "revoked" ? "revoke" : "decide"));
    if (state === "revoked") {
      requireReview(["draft", "submitted", "review-required", "approved", "published"].includes(row.state));
      if (row.state === "published") {
        // Never hide a replacement, even one reusing the identical bytes.
        requireReview(row.published_seq === releasePosition(catalog, app) &&
          catalog.published(app, publisher, buildSha256) && host.administrator?.(actor) === true);
        catalog.write({ id: actor, admin: true }, { op: "hide", id: app, hidden: true });
      }
    } else {
      requireReview(row.state === "review-required");
      if (state === "approved") requireReview(servicesAllowed(host, id, record) &&
        record.position === releasePosition(catalog, app) && record.revision === catalog.publicationRevision(app));
    }
    transition(host, id, row.state, state, reason.trim(), actor);
    return { id, state };
  });
}

// Bind one authenticated private publisher host to the operator's own
// synchronous admission store. No reviewer can mint service authority.
// The publisher is the authenticated actor, even for a group listing.
export function backendReleasePolicy(host, admissions) {
  tables(host.catalog);
  const matches = (record, manifest, pins) =>
    record.manifest === manifest && Array.isArray(pins) &&
    JSON.stringify(record.services) === JSON.stringify(pins) &&
    validPersonID(record.actor) && record.services.every(pin =>
      admissions.permitsRelease(pin, record.actor.slice(2), record.buildSha256) === true);
  return Object.freeze({
    servicesAdmitted(id, manifest, pins) {
      try {
        const row = rowFor(host, id);
        return ["review-required", "approved"].includes(row.state) && pins.length > 0 &&
          matches(JSON.parse(row.record), manifest, pins);
      } catch { return false; }
    },
    servicesCurrent(manifest, { app, publisher, buildSha256 }, pins) {
      try {
        if (app !== host.profile.app || publisher !== host.profile.publisher) return false;
        const current = host.catalog.one(`SELECT id FROM roc_reviews WHERE app=? AND publisher=?
          AND state='published' AND published_seq=?`, app, publisher, releasePosition(host.catalog, app));
        // An earlier unreviewed listing may still be live while a proposal
        // waits. Such a listing cannot claim any service.
        if (!current) return pins.length === 0;
        const row = rowFor(host, current.id);
        const record = JSON.parse(row.record);
        if (!record.services.length) return pins.length === 0;
        return buildSha256 === record.buildSha256 && authorized(host, row.decided_by, record, "decide") &&
          matches(record, manifest, pins);
      } catch { return false; }
    },
  });
}
