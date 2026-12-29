// #32561 private inbox. A trusted catalog event is indexed once.
// Follows restrict account reads. They do not grant access, enroll an
// existing publisher follow, send mail or notify an external service.
import { initializeAccountReports } from "./account-reports.mjs";
import { checkTransactionChoice, syncTransactions, transactionCard } from "./transaction-notices.mjs";
import { initializeTransactionPreferences, savedFilter, saveTransactionPreference,
  transactionPreference } from "./transaction-preferences.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { stableId } from "./namespace-registry.mjs";
import { initializeEvents, record } from "./account-notification-events.mjs";
import { indexSentTakedowns, takedownOwnerCard } from "./takedown-counters.mjs";
import { deliverPending, ownerNotice } from "./namespace-owner-notices.mjs";
import { activeAccount, initializeControl } from "./namespace-state.mjs";

const graph = id => typeof id === "string" && stableId.test(id);
const community = new Set(["activity", "comment"]);
const topics = ["user", "thread", "chatroom"];
const subject = (kind, id) => kind === "user" ? validPersonID(id) : topics.includes(kind) && graph(id);
function check(ok) {
  if (!ok) throw Error("notification-refused");
}

function exact(row, fields) {
  check(row && typeof row === "object" && !Array.isArray(row) &&
    Object.keys(row).length === fields.length && fields.every(key => Object.hasOwn(row, key)));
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
  #activity;

  constructor(accounts, trust, activity = trust) {
    this.#activity = activity;
    this.#accounts = accounts;
    this.#authority = accounts.namespaces;
    this.#trust = trust;
    const { sql } = this.#authority;
    initializeControl(sql);
    initializeEvents(sql);
    initializeAccountReports(sql);
    initializeTransactionPreferences(sql);
    sql(`CREATE TABLE IF NOT EXISTS notification_follows(
      owner TEXT NOT NULL, kind TEXT NOT NULL, subject TEXT NOT NULL,
      start_seq INTEGER NOT NULL, started INTEGER NOT NULL, PRIMARY KEY(owner,kind,subject))`);
    sql(`CREATE TABLE IF NOT EXISTS notification_reads(
      owner TEXT NOT NULL, event TEXT NOT NULL REFERENCES notification_events(id),
      seen INTEGER NOT NULL, PRIMARY KEY(owner,event))`);
  }

  // The host can drain a prior catalog in 32-event transactions. A new
  // namespace command already publishes atomically with its notice.
  deliverPending() {
    return this.#authority.atomic(() => deliverPending(this.#authority.sql));
  }

  // Trusted host only. The caller supplies an opaque source ID. The host
  // resolves approved community events or existing review receipts. This
  // adapter cannot import, parse or accept mail or create a takedown case.
  recordSource(ref) {
    check(graph(ref));
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      const row = this.#activity.notificationSource(ref);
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

  #followState(actor, command) {
    exact(command, ["owner", "op", "topics"]);
    check(Array.isArray(command.topics) && command.topics.length <= 64);
    // Return only positional states. Never enumerate stored follows or
    // distinguish a withdrawn subscription from any other hidden topic.
    return Array.from(command.topics, topic => {
      exact(topic, ["kind", "subject"]);
      const { kind, subject: id } = topic;
      check(subject(kind, id));
      if (this.#activity.canFollow?.(actor, kind, id) !== true) return null;
      return this.#authority.sql("SELECT 1 FROM notification_follows WHERE owner=? AND kind=? AND subject=?",
        actor, kind, id).length === 1;
    });
  }

  #follow(actor, command) {
    exact(command, ["owner", "op", "kind", "subject", "enabled"]);
    const { kind, subject: id, enabled } = command, { sql } = this.#authority;
    check(subject(kind, id) && typeof enabled === "boolean");
    if (enabled) {
      check(this.#activity.canFollow?.(actor, kind, id) === true);
      sql(`INSERT OR IGNORE INTO notification_follows(owner,kind,subject,start_seq,started)
        SELECT ?,?,?,coalesce(max(seq),0),? FROM notification_events`, actor, kind, id, Date.now());
    } else sql("DELETE FROM notification_follows WHERE owner=? AND kind=? AND subject=?", actor, kind, id);
    return { kind, subject: id, enabled };
  }

  #visible(actor, row, transactions) {
    const { sql } = this.#authority, trust = this.#trust;
    const ceiling = trust.ceiling(actor);
    if (!canReadNamespace(row.classification, ceiling)) return null;
    const result = { id: row.id, ref: row.ref, kind: row.kind, at: row.at, read: row.seen !== null };
    if (row.kind === "transaction") {
      const item = transactionCard(sql, trust, actor, row, transactions);
      return item ? { ...result, ...item } : null;
    }
    if (row.recipient !== null) {
      const notice = takedownOwnerCard(sql, trust, actor, row, ceiling) ??
        ownerNotice(sql, trust, actor, row, ceiling);
      return notice ? { ...result, ...notice } : null;
    }
    if (community.has(row.kind)) {
      // One comment can match a followed person, thread and room. Suppress
      // it if every match has expired or access has since been withdrawn.
      if (this.#activity.canReadActivity?.(actor, row.ref) !== true) return null;
      const matches = sql(`SELECT kind,subject FROM notification_follows
        WHERE owner=? AND start_seq<? AND started<=? AND
        ((kind='user' AND subject=?) OR (kind='thread' AND subject=?) OR (kind='chatroom' AND subject=?))`,
      actor, row.seq, row.at, row.actor, row.thread, row.chatroom);
      if (!matches.some(match => this.#activity.canFollow?.(actor, match.kind, match.subject) === true)) return null;
      return { ...result, destination: "activity" };
    }
    if (trust.operator(actor) !== true || !canReadNamespace("internal", ceiling)) return null;
    if (row.kind === "user" || row.kind === "dmca-email") {
      if (trust.canReadReview?.(actor, row.ref) !== true) return null;
      if (row.kind === "user" && sql("SELECT 1 FROM account_reports WHERE id=? AND report IS NULL", row.ref).length)
        return { ...result, destination: "account-review" };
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

  #item(actor, id, transactions) {
    check(graph(id));
    const row = this.#authority.sql(`SELECT e.*,r.seen FROM notification_events e
      LEFT JOIN notification_reads r ON r.event=e.id AND r.owner=?
      WHERE e.id=?`, actor, id)[0];
    const item = row && this.#visible(actor, row, transactions);
    check(item);
    return item;
  }

  #inbox(actor, command, transactions) {
    const { sql } = this.#authority;
    const priority = command.op === "priority";
    if (priority) check(this.#trust.operator(actor) === true && canReadNamespace("private", this.#trust.ceiling(actor)));
    const { before = null, limit = 32 } = command;
    check((before === null || graph(before)) && Number.isInteger(limit) && limit > 0 && limit <= 64);
    if (before !== null) {
      const boundary = this.#item(actor, before, transactions);
      check(!priority || boundary.destination === "priority");
    }
    // Filter before pagination. Other notifications must never bury the
    // priority queue or consume any of its page slots.
    const filter = priority ? "e.kind='dmca-email'" : `(e.recipient=?1 OR (?4=1 AND e.recipient GLOB 'group:*') OR
      (e.recipient IS NULL AND e.actor IS NULL AND ?3=1) OR EXISTS(
      SELECT 1 FROM notification_follows f WHERE f.owner=?1 AND f.start_seq<e.seq AND f.started<=e.at
      AND ((f.kind='user' AND f.subject=e.actor) OR (f.kind='thread' AND f.subject=e.thread) OR
        (f.kind='chatroom' AND f.subject=e.chatroom))))`;
    const selection = priority || transactions?.enabled ? "" : "AND e.kind<>'transaction'";
    const role = priority ? [] : [Number(this.#trust.operator(actor) === true),
      Number(typeof this.#trust.membership === "function")];
    const result = [];
    let cursor = before;
    while (result.length < limit) {
      const rows = sql(`SELECT e.*,r.seen FROM notification_events e
        LEFT JOIN notification_reads r ON r.event=e.id AND r.owner=?1
        WHERE (?2 IS NULL OR e.seq<(SELECT seq FROM notification_events WHERE id=?2))
        AND ${filter} ${selection}
        ORDER BY e.seq DESC LIMIT 32`, actor, cursor, ...role);
      if (!rows.length) break;
      for (const row of rows) {
        cursor = row.id;
        const item = this.#visible(actor, row, transactions);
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
    const actor = session?.id;
    const live = () => {
      check(!request.signal.aborted && session && session.expires > Date.now() && command?.owner === actor);
      const identity = this.#accounts.links.identity(session.sessionHash);
      check(identity?.id === actor && identity.root === session.root && activeAccount(sql, actor));
    };
    if (command?.op === "transaction-preference" || command?.op === "set-transaction-preference") {
      live();
      check(actor === session.root);
      if (command.op === "transaction-preference") {
        exact(command, ["op", "owner", "wallet"]);
        return transactionPreference(sql, this.#trust, actor, command.wallet);
      }
      exact(command, ["op", "owner", "signed"]);
      return saveTransactionPreference(this.#authority, this.#trust, actor, command.signed, live);
    }
    if (command?.op === "sync-transactions") {
      live();
      exact(command, ["op", "owner", "wallet"]);
      check(actor === session.root);
      return syncTransactions(this.#authority, this.#trust, actor, command.wallet, live);
    }
    check(command && typeof command === "object");
    let { transactions } = command;
    if (Object.hasOwn(command, "transactions")) {
      check(session && actor === session.root && ["inbox", "resolve", "mark"].includes(command.op));
      exact(transactions, ["wallet", "enabled", "mode"]);
      checkTransactionChoice(transactions);
      delete command.transactions;
    }
    return atomic(() => {
      live();
      if (transactions?.enabled) transactions = savedFilter(sql, actor, transactions);
      if (command.op === "follow-state") return this.#followState(actor, command);
      if (command.op === "follow") return this.#follow(actor, command);
      if (command.op === "resolve") {
        exact(command, ["op", "owner", "id"]);
        return this.#item(actor, command.id, transactions);
      }
      if (command.op === "inbox" || command.op === "priority") {
        check(Object.keys(command).every(key => ["op", "owner", "before", "limit"].includes(key)));
        if (command.op === "inbox" && command.before == null) {
          deliverPending(sql);
          indexSentTakedowns(sql, this.#trust, actor);
        }
        return this.#inbox(actor, command, transactions);
      }
      exact(command, ["op", "owner", "id", "read"]);
      check(command.op === "mark" && graph(command.id) && typeof command.read === "boolean");
      const row = this.#item(actor, command.id, transactions);
      if (command.read) sql("INSERT OR IGNORE INTO notification_reads VALUES(?,?,?)", actor, row.id, Date.now());
      else sql("DELETE FROM notification_reads WHERE owner=? AND event=?", actor, row.id);
      return { id: row.id, read: command.read };
    });
  }
}
