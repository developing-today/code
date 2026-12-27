# ledger-svc

Internal-only ledger service — the first extraction of the **Internal RPC
mesh** (cloud idea 2026-11-05 20:25 CST; built 2026-11-06).

- **No public surface:** `workers_dev = false`, no routes, no custom
  domains, no triggers, and the module exports no default fetch handler.
  The only way in is a Workers **service binding (RPC)** declared in a
  caller Worker's Wrangler config in git.
- **Caller (so far):** `webhook-gateway`, binding `LEDGER`, entrypoint
  `LedgerService`.
- **RPC surface:** `appendDelivery(entry) -> { id } | { id: null }` —
  inserts a `status='pending'` row into the `deliveries` ledger (D1
  database `webhook-gateway`, bound here as `DB`). `delivery_id` conflicts
  return `{ id: null }` (duplicate), never throw.
- **History:** this append lived inline in webhook-gateway's
  `POST /webhooks/github` handler until 2026-11-06. webhook-gateway keeps
  its own D1 binding for the read/update paths (delivery attempts, cron
  sweeper, `/admin/status`); only the append moved.
- **Secrets:** none. The D1 binding is the only resource it touches.

- **Schedule & registry:** `ledger-svc` declares no cron triggers or
  alarms (`wrangler.toml`). Scheduled replay and R2 payload pruning stay
  on `webhook-gateway` (`*/5 * * * *` UTC, see
  [`pm-stack/webhook-gateway/README.md`](../README.md)), and
  `pm-console-edge worker checks` explicitly excludes RPC-only
  `ledger-svc` — both are cataloged under Surface 7 of
  [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).

Deploy: `wrangler deploy` in this directory (deploy ledger-svc BEFORE any
caller that binds it). Rollback: redeploy the previous gateway version —
the gateway's inline-append code path is the only caller-side dependency.
