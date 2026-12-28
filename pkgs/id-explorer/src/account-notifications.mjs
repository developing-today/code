// #32561 private inbox. A trusted catalog event is indexed once.
// Follows restrict account reads. They do not grant access, enroll an
// existing publisher follow, send mail or notify an external service.
import { validPersonID } from "./linked-ids.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";
import { activeAccount, initializeControl } from "./namespace-state.mjs";

const graph = id => typeof id === "string" && stableId.test(id);
const community = new Set(["activity", "comment"]);
const topics = ["user", "thread", "chatroom"];
const subject = (kind, id) => kind === "user" ? validPersonID(id) : topics.includes(kind) && graph(id);
const time = at => Number.isSafeInteger(at) && at >= 0 && at <= Date.now();
function check(ok) {
  if (!ok) throw Error("notification-refused");
}

function exact(row, fields) {
  check(row && typeof row === "object" && !Array.isArray(row) &&
    Object.keys(row).length === fields.length && fields.every(key => Object.hasOwn(row, key)));
}

function record(sql, ref, kind, classification, at, actor = null, thread = null, chatroom = null) {
  check(graph(ref) && time(at) && canReadNamespace(classification, "private"));
  const id = graphRecord({ schema: "id.account.notice/v1", ref, kind }).id;
  const row = sql(`INSERT INTO notification_events(id,ref,kind,classification,at,actor,thread,chatroom)
    VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING RETURNING id`,
  id, ref, kind, classification, at, actor, thread, chatroom)[0];
  if (!row) {
    const prior = sql("SELECT * FROM notification_events WHERE id=?", id)[0];
    check(prior.ref === ref && prior.kind === kind && prior.classification === classification &&
      prior.at === at && prior.actor === actor && prior.thread === thread && prior.chatroom === chatroom);
  }
  return id;
}

// Invoke in the same transaction as the signed intake or moderation hold.
// Mixed reports produce one row per class. A held filing still needs review.
export function notifyIntake(sql, ref, event, review, at) {
  const track = event.data.copyright?.kind;
  const kinds = track ? [track === "official" ? "dmca-form" : "copyright"] :
    new Set(event.data.targets.map(target => target.scope === "object" ? "content" : "namespace"));
  for (const kind of kinds) record(sql, ref, kind, review.classification, at);
}

export class AccountNotifications {
  #accounts;
  #authority;
  #trust;

  constructor(accounts, trust) {
    this.#accounts = accounts;
    this.#authority = accounts.namespaces;
    this.#trust = trust;
    const { sql } = this.#authority;
    initializeControl(sql);
    sql(`CREATE TABLE IF NOT EXISTS notification_events(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, ref TEXT NOT NULL, kind TEXT NOT NULL,
      classification TEXT NOT NULL, at INTEGER NOT NULL, actor TEXT, thread TEXT, chatroom TEXT)`);
    sql("CREATE INDEX IF NOT EXISTS notification_event_source ON notification_events(ref)");
    sql("CREATE INDEX IF NOT EXISTS notification_event_kind ON notification_events(kind,seq)");
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_notifications_${op}
      BEFORE ${op} ON notification_events BEGIN SELECT RAISE(ABORT,'immutable notice'); END`);
    sql(`CREATE TABLE IF NOT EXISTS notification_follows(
      owner TEXT NOT NULL, kind TEXT NOT NULL, subject TEXT NOT NULL,
      start_seq INTEGER NOT NULL, started INTEGER NOT NULL, PRIMARY KEY(owner,kind,subject))`);
    sql(`CREATE TABLE IF NOT EXISTS notification_reads(
      owner TEXT NOT NULL, event TEXT NOT NULL REFERENCES notification_events(id),
      seen INTEGER NOT NULL, PRIMARY KEY(owner,event))`);
  }

  // Trusted host only. The caller supplies an opaque source ID. The host
  // resolves approved community events or existing review receipts. This
  // adapter cannot import, parse or accept mail or create a takedown case.
  recordSource(ref) {
    check(graph(ref));
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      const row = this.#trust.notificationSource(ref);
      check(row?.ref === ref && typeof row.kind === "string" && !sql("SELECT 1 FROM notification_events WHERE ref=? AND kind<>?", ref, row.kind).length);
      const { kind, classification, at } = row;
      if (community.has(kind)) {
        exact(row, ["ref", "kind", "classification", "at", "actor", "thread", "chatroom", "source"]);
        check(row.source === "community" && validPersonID(row.actor) &&
          (row.thread === null || graph(row.thread)) && (row.chatroom === null || graph(row.chatroom)));
        return record(sql, ref, kind, classification, at, row.actor, row.thread, row.chatroom);
      }
      exact(row, ["ref", "kind", "classification", "at", "source"]);
      check((kind === "user" && row.source === "account-review" && ["internal", "private"].includes(classification)) ||
        (kind === "dmca-email" && row.source === "retained-delivery" && classification === "private"));
      return record(sql, ref, kind, classification, at);
    });
  }

  #follow(actor, command) {
    exact(command, ["owner", "op", "kind", "subject", "enabled"]);
    const { kind, subject: id, enabled } = command, { sql } = this.#authority;
    check(subject(kind, id) && typeof enabled === "boolean");
    if (enabled) {
      check(this.#trust.canFollow?.(actor, kind, id) === true);
      sql(`INSERT OR IGNORE INTO notification_follows(owner,kind,subject,start_seq,started)
        SELECT ?,?,?,coalesce(max(seq),0),? FROM notification_events`, actor, kind, id, Date.now());
    } else sql("DELETE FROM notification_follows WHERE owner=? AND kind=? AND subject=?", actor, kind, id);
    return { kind, subject: id, enabled };
  }

  #visible(actor, row) {
    const { sql } = this.#authority, trust = this.#trust;
    const ceiling = trust.ceiling(actor);
    if (!canReadNamespace(row.classification, ceiling)) return null;
    const result = { id: row.id, ref: row.ref, kind: row.kind, at: row.at, read: row.seen !== null };
    if (community.has(row.kind)) {
      // One comment can match a followed person, thread and room. Suppress
      // it if every match has expired or access has since been withdrawn.
      if (trust.canReadActivity?.(actor, row.ref) !== true) return null;
      const matches = sql(`SELECT kind,subject FROM notification_follows
        WHERE owner=? AND start_seq<? AND started<=? AND
        ((kind='user' AND subject=?) OR (kind='thread' AND subject=?) OR (kind='chatroom' AND subject=?))`,
      actor, row.seq, row.at, row.actor, row.thread, row.chatroom);
      if (!matches.some(match => trust.canFollow?.(actor, match.kind, match.subject) === true)) return null;
      return { ...result, destination: "activity" };
    }
    if (trust.operator(actor) !== true || !canReadNamespace("internal", ceiling)) return null;
    if (row.kind === "user" || row.kind === "dmca-email") {
      if (trust.canReadReview?.(actor, row.ref) !== true) return null;
      return { ...result, destination: row.kind === "dmca-email" ? "priority" : "review" };
    }
    // Joining another report may have raised the entire case's ceiling.
    const linked = sql(`SELECT c.id,c.classification FROM takedown_filings f
      JOIN takedown_cases c ON f.case_id=c.id WHERE f.id=?`, row.ref)[0];
    if (linked) {
      if (!canReadNamespace(linked.classification, ceiling)) return null;
      return { ...result, destination: "review", caseId: linked.id };
    }
    const held = sql("SELECT classification FROM takedown_holds WHERE id=?", row.ref)[0];
    if (!held || !canReadNamespace(held.classification, ceiling)) return null;
    const disposition = sql("SELECT id FROM takedown_moderation WHERE hold=?", row.ref)[0];
    return { ...result, destination: disposition ? "reviewed" : "screening" };
  }

  #item(actor, id) {
    check(graph(id));
    const row = this.#authority.sql(`SELECT e.*,r.seen FROM notification_events e
      LEFT JOIN notification_reads r ON r.event=e.id AND r.owner=?
      WHERE e.id=?`, actor, id)[0];
    const item = row && this.#visible(actor, row);
    check(item);
    return item;
  }

  #inbox(actor, command) {
    const { sql } = this.#authority;
    const priority = command.op === "priority";
    if (priority) check(this.#trust.operator(actor) === true && canReadNamespace("private", this.#trust.ceiling(actor)));
    const { before = null, limit = 32 } = command;
    check((before === null || graph(before)) && Number.isInteger(limit) && limit > 0 && limit <= 64);
    if (before !== null) {
      const boundary = this.#item(actor, before);
      check(!priority || boundary.destination === "priority");
    }
    // Filter before pagination. Other notifications must never bury the
    // priority queue or consume any of its page slots.
    const filter = priority ? "e.kind='dmca-email'" : `((e.actor IS NULL AND ?3=1) OR EXISTS(
      SELECT 1 FROM notification_follows f WHERE f.owner=?1 AND f.start_seq<e.seq AND f.started<=e.at
      AND ((f.kind='user' AND f.subject=e.actor) OR (f.kind='thread' AND f.subject=e.thread) OR
        (f.kind='chatroom' AND f.subject=e.chatroom))))`;
    const role = priority ? [] : [Number(this.#trust.operator(actor) === true)];
    const result = [];
    let cursor = before;
    while (result.length < limit) {
      const rows = sql(`SELECT e.*,r.seen FROM notification_events e
        LEFT JOIN notification_reads r ON r.event=e.id AND r.owner=?1
        WHERE (?2 IS NULL OR e.seq<(SELECT seq FROM notification_events WHERE id=?2))
        AND ${filter}
        ORDER BY e.seq DESC LIMIT 32`, actor, cursor, ...role);
      if (!rows.length) break;
      for (const row of rows) {
        cursor = row.id;
        const item = this.#visible(actor, row);
        if (item) result.push(item);
        if (result.length === limit) break;
      }
    }
    return result;
  }

  // The same authenticated account reads this inbox in PM and ID. The
  // request cannot choose a recipient, clearance, role or event source.
  async handle(request, input) {
    check(request.method === "POST" && request.headers.get("origin") === new URL(request.url).origin);
    const command = structuredClone(input);
    const session = await this.#accounts.sessionInfo(request);
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      check(session && session.expires > Date.now() && command?.owner === session.id);
      const live = this.#accounts.links.identity(session.sessionHash), actor = session.id;
      check(live?.id === actor && live.root === session.root && activeAccount(sql, actor));
      if (command.op === "follow") return this.#follow(actor, command);
      if (command.op === "resolve") {
        exact(command, ["op", "owner", "id"]);
        return this.#item(actor, command.id);
      }
      if (command.op === "inbox" || command.op === "priority") {
        check(Object.keys(command).every(key => ["op", "owner", "before", "limit"].includes(key)));
        return this.#inbox(actor, command);
      }
      exact(command, ["op", "owner", "id", "read"]);
      check(command.op === "mark" && graph(command.id) && typeof command.read === "boolean");
      const row = this.#item(actor, command.id);
      if (command.read) sql("INSERT OR IGNORE INTO notification_reads VALUES(?,?,?)", actor, row.id, Date.now());
      else sql("DELETE FROM notification_reads WHERE owner=? AND event=?", actor, row.id);
      return { id: row.id, read: command.read };
    });
  }
}
