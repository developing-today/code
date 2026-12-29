// Private Worker. No HTTP, public submission, forwarding or sender-facing
// reply endpoint. Cron receives the two fixed mailboxes, never an address.
import { connect } from "cloudflare:sockets";
import { DurableObject } from "cloudflare:workers";
import { poll, policy } from "./feed.mjs";
import { addresses, valid } from "./journal.mjs";

export class Mailbox extends DurableObject {
  #running = false;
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
  async scheduled(_event, env) {
    if (env.MAIL_ENABLED === undefined || env.MAIL_ENABLED === "off") return;
    try {
      policy(env, Date.now);
      const runs = await Promise.allSettled(addresses.map(address =>
        env.MAILBOXES.get(env.MAILBOXES.idFromName(address)).collect(address)));
      let healthy = true;
      for (const result of runs) {
        if (result.status !== "fulfilled") { healthy = false; continue; }
        const { busy, retained, sent, unretained, failed, pending, manual, resets, quota } = result.value;
        if (busy) continue;
        console.log(JSON.stringify({ job: "private-mail", retained, sent, unretained, failed, pending, manual, resets, quota }));
        if (failed || pending || resets || unretained || quota !== "ok") healthy = false;
      }
      if (healthy) return;
    } catch { /* Deployment logs never receive untrusted values. */ }
    throw Error("Private mail needs operator review");
  },
};
