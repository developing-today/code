# webhook-gateway

Public front door for webhooks aimed at Drew's home setup (cloud idea #17 —
edge webhook gateway with durable replay). Built 2026-10-23.

## What runs where

| Piece                           | Name / URL                                                                                                                                                                                                                                                                                                                                                             |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Gateway Worker                  | `webhook-gateway` — https://webhook-gateway.developing-today.workers.dev                                                                                                                                                                                                                                                                                               |
| Webhook endpoint                | `POST /webhooks/github`                                                                                                                                                                                                                                                                                                                                                |
| Sink Worker (stand-in receiver) | `webhook-gateway-sink` — https://webhook-gateway-sink.developing-today.workers.dev                                                                                                                                                                                                                                                                                     |
| Ledger service (internal-only)  | `ledger-svc` — NO public URL (workers.dev off, no routes); RPC only via the gateway's `LEDGER` service binding (`ledger-svc/` in this directory)                                                                                                                                                                                                                       |
| D1 database                     | `webhook-gateway` (binding `DB`, id `67a80707-b130-47e3-9283-f75f5cb5fd82`), table `deliveries`                                                                                                                                                                                                                                                                        |
| R2 bucket                       | `webhook-gateway-payloads` (binding `PAYLOADS`, raw payloads at `github/<delivery-id>.json`)                                                                                                                                                                                                                                                                           |
| Queue                           | `webhook-gateway-delivery` (producer binding `DELIVERY_QUEUE`; consumer: batch 1, 5s max batch timeout, concurrency 1, 100 retries)                                                                                                                                                                                                                                    |
| Cron sweeper                    | `*/5 * * * *` (`wrangler.toml` `[triggers]`, `src/index.js` `scheduled`): re-enqueues up to 100 pending rows older than 10 min in received order and prunes up to 1000 delivered R2 payload bodies older than 30 days per tick while retaining the D1 ledger; tracked in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) Surface 7 (`#17379`) |
| GitHub webhook                  | repo `developing-today/code`, hook id **702310646**, events: `issues` (+ automatic `ping`)                                                                                                                                                                                                                                                                             |

## Flow

1. GitHub POSTs to `/webhooks/github`. The Worker verifies
   `X-Hub-Signature-256` (HMAC-SHA-256, timing-safe compare) against
   `GITHUB_SECRET`. **Bad signature → 401, and nothing is written**
   (no R2 object, no ledger row — that is the documented behavior).
2. Raw body stored verbatim in R2; a ledger row is written to D1 **via
   `ledger-svc`** (the gateway calls `env.LEDGER.appendDelivery(...)` over a
   service binding — Internal RPC mesh first step, 2026-11-06; the append
   used to be inline) with
   sender, repo, event type, GitHub delivery id, `received_at`, payload
   key, relevant headers, `status='pending'`, attempt count.
3. A queue message triggers delivery: the consumer POSTs the original
   body + original relevant headers (plus `x-webhook-gateway-id` /
   `x-webhook-gateway-received-at`) to `TARGET_URL`. Only a real 2xx
   marks the row `delivered`. Anything else increments attempts, records
   `last_error`, and retries with exponential backoff (2m → 30m cap via `min(60 * 2^min(attempts, 5), 1800)` seconds after incrementing `attempts`).
   Rows are never dropped and there is no "failed" terminal state —
   pending _is_ the durable state during an outage.
4. The cron sweeper re-enqueues any pending row whose last attempt is
   > 10 min old, oldest first. `POST /admin/replay` (Bearer `ADMIN_TOKEN`)
   > force-replays up to 500 pending rows per call in received order (`received_at ASC, id ASC`).

## Payload retention

Raw R2 payload bodies are retained for 30 days after a delivery is marked
`delivered`, then removed by the five-minute scheduled sweep in batches of at
most 1000, using one batched `PAYLOADS.delete(...)` call and one batched
`UPDATE deliveries SET payload_deleted_at = ...` per tick. The D1 delivery
ledger is retained. Pending deliveries keep their
payload bodies indefinitely so replay remains possible, regardless of age.

## TARGET_URL and the service-binding interim

`TARGET_URL` is a plain Worker var. Normally it is an `https://` URL —
the future cluster tunnel endpoint. Right now it is `service://SINK`,
which delivers through a service binding to the sink Worker, because:

- fetch() from one Worker to another Worker's `*.workers.dev` URL
  returns **404 by platform design**, and
- putting the sink on a custom domain (`sink.security.cab`) needs the
  zone **Workers Routes** API scope, which the day-to-day API token
  does not currently have (route creation returns "No access to the
  specified resource" via both REST and wrangler).

When the real inward endpoint exists, set `TARGET_URL` to its https URL
in `wrangler.toml` and redeploy — no code change needed. The sink can
then be deleted (`cf workers delete webhook-gateway-sink` + delete its KV namespace
`de71535ffc1a48dc98ffc70343c7b9c1`).

## Operator endpoints

- `GET /health` — public liveness.
- `GET /admin/status` — Bearer `ADMIN_TOKEN`; counts by status + 20 most
  recent ledger rows + current target.
- `POST /admin/replay` — Bearer `ADMIN_TOKEN`; re-enqueues up to 500 pending rows per call in received order (`received_at ASC, id ASC`).

## Secrets

Generated 2026-10-23, filed in Bitwarden project "developing today"
(canonical copies — re-fetch from there; local temp copies were shredded):

- `cloudflare.webhook-gateway.github-secret` — the GitHub webhook HMAC
  secret; also set as Worker secret `GITHUB_SECRET` and on hook 702310646.
- `cloudflare.webhook-gateway.admin-token` — Worker secret `ADMIN_TOKEN`.

To rotate/set a Worker secret from a Bitwarden-fetched value, use
`set-secret.py` in this directory: the value is read from a file and
passed to `cf workers secrets update` by `@file` reference —
byte-exact, no trailing newline added, never in argv. (The generic
bridge helper, `pkgs/cf/cf-secret.py` — mirrored at
`~/tools/cloudflare/cf-secret.py` — takes the Worker explicitly via
`--worker`; `set-secret.py` is this Worker's pinned form of it. The
wrangler-era helper it replaced hardcoded the nix-cache project dir;
that wart is gone.)

## Acceptance test evidence (2026-10-23, all times UTC)

1. **Target down** (`TARGET_URL=https://webhook-gateway-dead.invalid/inward`):
   GitHub delivered `ping` (22:51:09) + `issues` opened (22:52:35),
   closed (22:52:42), assigned-by-bot (22:52:42) for test issue
   `developing-today/code#696` — all four sat `pending` in the ledger,
   payloads verified byte-for-byte in R2 (7,772 / 9,679 / 11,568 /
   12,684 bytes), GitHub's own delivery log showed 202 for each.
2. **Replay**: target switched to the sink; `POST /admin/replay`
   returned `{"replayed":4}`; all four were delivered **in received
   order** (sink arrival log: gateway ids 1,2,3,4, matching delivery
   ids and timestamps), ledger flipped to `delivered` with
   `delivered_at` set.
3. **Forged signature**: POST with an all-zeros `X-Hub-Signature-256`
   → 401; ledger row count unchanged (verified in D1 directly) and no
   R2 object existed for the forged delivery id.
4. **Steady state**: after the test, reopening issue #696 produced a
   new event delivered automatically on attempt 1 with no replay.

## Follow-ups

- Repoint `TARGET_URL` to the real inward endpoint when the cluster
  tunnel exists; delete the sink Worker + KV afterwards.
- Add more senders/repos by generalizing the `/webhooks/<sender>` route
  and per-sender secrets.
