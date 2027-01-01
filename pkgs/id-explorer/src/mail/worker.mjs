// No public HTTP route. An exact relay envelope may wake the same mailbox
// collector that runs on cron. Nothing from the forwarded body is retained.
import { reserveWake, routedMailbox } from "./routes.mjs";
import { connect } from "cloudflare:sockets";
import { DurableObject } from "cloudflare:workers";
import { poll, policy } from "./feed.mjs";
import { stableId } from "../namespace-registry.mjs";
import { validPersonID } from "../linked-ids.mjs";
import { evidenceStream } from "./retention.mjs";
import { addresses, valid } from "./journal.mjs";

export class Mailbox extends DurableObject {
  #running = false;
  // Only a separately trusted private review host holds this DO binding.
  // It resolves the session, notification and role again on every read.
  async evidence(ref, actor, part) {
    valid(typeof ref === "string" && stableId.test(ref) && validPersonID(actor));
    valid(part === "summary" || part === null || (Number.isInteger(part) && part >= 0 && part < 32));
    const allowed = () => {
      const roster = JSON.parse(this.env.MAIL_REVIEW_ACTORS ?? "[]");
      return Array.isArray(roster) && roster.includes(actor);
    };
    valid(allowed());
    const sql = (query, ...args) => this.ctx.storage.sql.exec(query, ...args).toArray();
    if (!sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='priority'").length) return null;
    const row = sql("SELECT * FROM priority WHERE ref=?", ref)[0];
    if (!row) return null;
    const audit = () => {
      sql("CREATE TABLE IF NOT EXISTS evidence_access (n INTEGER PRIMARY KEY, actor TEXT, ref TEXT, part TEXT, at INTEGER)");
      sql("INSERT INTO evidence_access(actor,ref,part,at) VALUES (?,?,?,?)", actor, ref,
        part === null ? "original" : String(part), Date.now());
      return true;
    };
    if (part === "summary") {
      audit();
      return Response.json({ bytes: row.bytes, parts: row.parts, extraction: row.extraction,
        ambiguous: Boolean(row.ambiguous) }, { headers: { "cache-control": "private, no-store" } });
    }
    return evidenceStream(this.env.ORIGINALS, row, part, allowed, audit);
  }

  async wake(address) {
    valid(addresses.includes(address) && this.ctx.id.equals(this.env.MAILBOXES.idFromName(address)));
    if (this.#running || !reserveWake(this.ctx.storage.sql, Date.now())) return;
    await this.collect(address);
  }

  async collect(address) {
    valid(addresses.includes(address) && this.ctx.id.equals(this.env.MAILBOXES.idFromName(address)));
    if (this.#running) return { busy: true };
    this.#running = true;
    try {
      return await poll(this.ctx.storage, this.env, address, connect);
    } finally {
      this.#running = false;
    }
  }
}

export default {
  fetch() { return new Response(null, { status: 404 }); },
  async email(message, env) {
    const address = routedMailbox(message.to);
    if (!address) return message.setReject("Recipient unavailable");
    // A pause leaves the originals on MXroute for the next reconciliation.
    if (env.MAIL_ENABLED === "off") return;
    try {
      policy(env, Date.now);
      await env.MAILBOXES.get(env.MAILBOXES.idFromName(address)).wake(address);
    } catch {
      // The MXroute original remains queued for scheduled reconciliation.
      throw Error("Private mail wake failed");
    }
  },
  async scheduled(_event, env) {
    if (env.MAIL_ENABLED === undefined || env.MAIL_ENABLED === "off") return;
    try {
      policy(env, Date.now);
      const runs = await Promise.allSettled(addresses.map(address =>
        env.MAILBOXES.get(env.MAILBOXES.idFromName(address)).collect(address)));
      let healthy = true;
      for (const result of runs) {
        if (result.status !== "fulfilled") { healthy = false; continue; }
        const { busy, more, retained, restored, sent, unretained, failed, pending, manual, resets, quota } = result.value;
        if (busy) { healthy = false; continue; }
        console.log(JSON.stringify({ job: "private-mail", more, retained, restored, sent, unretained, failed, pending, manual, resets, quota }));
        if (failed || pending || resets || unretained || quota !== "ok") healthy = false;
      }
      if (healthy) return;
    } catch { /* Deployment logs never receive untrusted values. */ }
    throw Error("Private mail needs operator review");
  },
};
