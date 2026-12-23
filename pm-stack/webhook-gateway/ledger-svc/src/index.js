// ledger-svc — internal-only ledger service for the edge tier (Internal RPC
// mesh, first step — cloud idea 2026-11-05 20:25 CST).
//
// This Worker has NO public route: workers.dev is disabled in wrangler.toml,
// no custom domain, no routes, no triggers. It is reachable only through
// Workers service bindings (RPC via WorkerEntrypoint) declared in caller
// Workers' Wrangler config in git.
//
// First extraction: the deliveries-ledger append that used to live inline in
// webhook-gateway's POST /webhooks/github handler. The ledger itself is the
// existing D1 database `webhook-gateway` (table `deliveries`), bound here as
// DB; webhook-gateway keeps its own DB binding for reads/updates (delivery
// attempts, sweeper, admin status) — only the append moved.
//
// RPC surface:
//   appendDelivery(entry) -> { id } | { id: null }
//     entry: { sender, repo, eventType, deliveryId, receivedAt, payloadKey,
//              headers }  (headers is a JSON string, stored verbatim)
//     Inserts a status='pending', attempts=0 row. delivery_id is UNIQUE with
//     ON CONFLICT DO NOTHING, so a duplicate append returns { id: null }
//     instead of throwing — the caller maps that to its duplicate path,
//     exactly as the inline code did.

import { WorkerEntrypoint } from "cloudflare:workers";

export class LedgerService extends WorkerEntrypoint {
  async appendDelivery(entry) {
    const row = await this.env.DB.prepare(
      `INSERT INTO deliveries
         (sender, repo, event_type, delivery_id, received_at, payload_key,
          headers, status, attempts)
       VALUES (?, ?, ?, ?, ?, ?, ?, 'pending', 0)
       ON CONFLICT(delivery_id) DO NOTHING
       RETURNING id`
    )
      .bind(
        entry.sender,
        entry.repo ?? null,
        entry.eventType,
        entry.deliveryId,
        entry.receivedAt,
        entry.payloadKey,
        entry.headers
      )
      .first();
    return { id: row ? row.id : null };
  }
}

// No default fetch handler is exported on purpose: there is no HTTP entry
// point into this Worker. All access is RPC through service bindings.
