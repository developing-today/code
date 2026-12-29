// #32561. Private Circles and the account inbox share the catalog's SQL
// transaction. A host opts in on both the post path and account reads.
// Only opaque IDs are indexed. Circle posts remain the authoritative source.
import { activeAccount } from "./namespace-state.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { graphRecord } from "./namespace-registry.mjs";

function check(ok) {
  if (!ok) throw Error("notification-refused");
}

const topicId = (circle, post) => graphRecord({ schema: "id.circle.topic/v1", circle, post }).id;
const eventId = (circle, post) => graphRecord({ schema: "id.circle.activity/v1", circle, post }).id;
const uuid = value => typeof value === "string" &&
  /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/.test(value);

export class CircleActivity {
  #accounts;
  #sql;
  #policy;

  constructor(accounts, policy) {
    this.#accounts = accounts;
    this.#policy = policy;
    const sql = this.#sql = accounts.namespaces.sql;
    sql(`CREATE TABLE IF NOT EXISTS account_circle_topics(
      ref TEXT PRIMARY KEY, circle TEXT NOT NULL, post TEXT)`);
    sql(`CREATE TABLE IF NOT EXISTS account_circle_activity(
      ref TEXT PRIMARY KEY, post TEXT UNIQUE NOT NULL)`);
  }

  #available(actor) {
    return canReadNamespace("private", this.#policy.ceiling(actor)) &&
      activeAccount(this.#sql, actor) &&
      this.#sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='circle_members'").length === 1;
  }

  #member(actor, circle) {
    return this.#sql("SELECT 1 FROM circle_members WHERE circle=? AND actor=?", circle, actor).length === 1;
  }

  #lookup(ref) {
    const row = this.#sql(`SELECT p.id,p.circle,p.actor,p.created,p.replyTo,p.target IS NOT NULL AS attached
      FROM account_circle_activity a JOIN circle_posts p ON p.id=a.post WHERE a.ref=?`, ref)[0];
    return row && eventId(row.circle, row.id) === ref ? row : null;
  }

  #topic(circle, post) {
    const id = topicId(circle, post);
    this.#sql("INSERT OR IGNORE INTO account_circle_topics(ref,circle,post) VALUES(?,?,?)", id, circle, post);
    return id;
  }

  #follow(actor, kind, ref) {
    if (!this.#available(actor) || this.#policy.canFollow(actor, kind, ref) !== true) return false;
    if (kind === "user") return activeAccount(this.#sql, ref) &&
      this.#sql(`SELECT 1 FROM circle_members self JOIN circle_members other ON other.circle=self.circle
        WHERE self.actor=? AND other.actor=? LIMIT 1`, actor, ref).length === 1;
    const row = this.#sql("SELECT circle,post FROM account_circle_topics WHERE ref=?", ref)[0];
    return !!row && kind === (row.post ? "thread" : "chatroom") &&
      topicId(row.circle, row.post) === ref && this.#member(actor, row.circle) &&
      (!row.post || this.#policy.canReadActivity(actor, eventId(row.circle, row.post)) === true);
  }

  #visible(actor, ref) {
    if (!this.#available(actor) || this.#policy.canReadActivity(actor, ref) !== true) return null;
    const row = this.#lookup(ref);
    return row && this.#member(actor, row.circle) ? row : null;
  }

  // Supply these bindings to AccountNotifications in a Circles-only
  // activity host. Intake events stay on their existing catalog path.
  bindings() {
    return {
      notificationSource: ref => {
        if (!this.#sql("SELECT 1 FROM account_circle_activity WHERE ref=?", ref).length) {
          const review = this.#policy.reviewSource?.(ref);
          check(review && ["user", "dmca-email"].includes(review.kind));
          return review;
        }
        const row = this.#lookup(ref);
        check(row);
        return { ref, source: "community", actor: row.actor, at: row.created, classification: "private",
          kind: row.replyTo || row.attached ? "comment" : "activity",
          thread: row.replyTo ? topicId(row.circle, row.replyTo) : null,
          chatroom: topicId(row.circle, null) };
      },
      canReadActivity: (actor, ref) => this.#visible(actor, ref) !== null,
      canFollow: (actor, kind, ref) => this.#follow(actor, kind, ref),
    };
  }

  // Pass this callback to circleResponse, never to a client. A refused
  // index write rolls back the new message and its media together.
  indexPost(inbox) {
    return id => {
      const row = this.#sql("SELECT circle FROM circle_posts WHERE id=?", id)[0];
      check(row && uuid(row.circle) && uuid(id));
      const ref = eventId(row.circle, id);
      this.#sql("INSERT INTO account_circle_activity(ref,post) VALUES(?,?)", ref, id);
      check(!!inbox.recordSource(ref));
      return true;
    };
  }

  async #access(request, actor, read) {
    check(request.method === "POST" && request.headers.get("origin") === new URL(request.url).origin);
    const session = await this.#accounts.sessionInfo(request);
    return this.#accounts.namespaces.atomic(() => {
      check(!request.signal.aborted && session && session.expires > Date.now() && actor === session.id && this.#available(actor));
      const live = this.#accounts.links.identity(session.sessionHash);
      check(live?.id === actor && live.root === session.root);
      return read();
    });
  }

  // Discover only the reader's rooms and authorized post references.
  // The host still resolves topics for the specific post the reader picks.
  choices(request, { owner, circle = null, before = null }) {
    return this.#access(request, owner, () => {
      const roomAllowed = id => this.#policy.canFollow(owner, "chatroom", topicId(id, null)) === true;
      if (circle === null) {
        check(before === null);
        const rooms = this.#sql(`SELECT c.id,c.name FROM circle_members m JOIN circles c ON c.id=m.circle
          WHERE m.actor=? ORDER BY c.name,c.id`, owner).filter(row => roomAllowed(row.id));
        return { rooms };
      }
      check(uuid(circle) && this.#member(owner, circle) && roomAllowed(circle));
      const readable = id => this.#policy.canReadActivity(owner, eventId(circle, id)) === true;
      let cursor = Number.MAX_SAFE_INTEGER;
      if (before !== null) {
        check(uuid(before) && readable(before));
        const [row] = this.#sql("SELECT seq FROM circle_posts WHERE circle=? AND id=?", circle, before);
        check(row);
        cursor = row.seq;
      }
      const posts = [];
      while (posts.length <= 16) {
        const rows = this.#sql(`SELECT seq,id,created FROM circle_posts WHERE circle=? AND seq<?
          ORDER BY seq DESC LIMIT 17`, circle, cursor);
        for (const row of rows) {
          cursor = row.seq;
          if (readable(row.id)) posts.push({ id: row.id, created: row.created });
          if (posts.length > 16) break;
        }
        if (rows.length < 17) break;
      }
      return { posts: posts.slice(0, 16), next: posts.length > 16 ? posts[15].id : null };
    });
  }

  // Offer topics for the current authorized Circles selection. An
  // existing thread can receive future replies without importing history.
  topics(request, { owner, circle, post = null }) {
    return this.#access(request, owner, () => {
      check(uuid(circle) && this.#member(owner, circle));
      const topics = [];
      const add = (kind, subject, label) => {
        if (this.#follow(owner, kind, subject)) topics.push({ kind, subject, label });
      };
      add("chatroom", this.#topic(circle, null), this.#sql("SELECT name FROM circles WHERE id=?", circle)[0].name);
      if (post !== null) {
        check(uuid(post) && this.#policy.canReadActivity(owner, eventId(circle, post)) === true);
        const row = this.#sql("SELECT actor,seq FROM circle_posts WHERE circle=? AND id=?", circle, post)[0];
        check(row);
        add("thread", this.#topic(circle, post), "Replies to post " + row.seq);
        add("user", row.actor, "Author of post " + row.seq);
      }
      return topics;
    });
  }

  // Return a bounded route to the existing Circles object reader. That
  // reader checks its own current session and membership before any text.
  async open(request, inbox, { owner, id }) {
    const item = await inbox.handle(request, { owner, op: "resolve", id });
    check(item.destination === "activity");
    return this.#access(request, owner, () => {
      const row = this.#visible(owner, item.ref);
      check(row);
      return { viewer: owner, op: "object", circle: row.circle, id: row.id };
    });
  }
}
