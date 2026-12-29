# fleet-conductor-hosted

The fleet conductor's control plane on Cloudflare (#16851, programme
#14866). Slice 1 provisioned the dedicated `fleet-conductor` D1 and
recorded the single-driver handover rule; the scaffold slice proved
the hosted shape. Hosted Cron ticks record control-plane health with
no laptop dependency, while the lease protects each active tick rather
than being held between ticks, when a session-facing agent may claim it.

## What this slice does

- `GET /health` (alias `GET /`) — unauthenticated: Worker version
  (`VERSION` var, falling back to `CF_VERSION_METADATA.id` from the
  `[version_metadata]` binding or `"unknown"`) + live reachability of
  the `fleet-conductor` D1 store through the direct binding.
- `GET /version` — unauthenticated: `{ ok, service, version }` (same
  `VERSION` / `CF_VERSION_METADATA.id` resolution).
- `GET /driver` — authenticated (route `driver:read`, fleet-hosted
  tenancy-style caller auth, fail-closed): the `conductor_driver`
  single-driver lease row as stored, plus the current holder computed
  by the handover rule recorded on #16851 (a lapsed or absent lease
  names nobody).
- `GET /cycles` — authenticated (route `cycles:read`): recent
  `conductor_cycles` rows, newest first (`?limit=`, default 20).
- `POST /driver/claim` — authenticated (route `driver:write`): one
  conditional claim under the rule. Takes or renews the lease only
  when it is absent/lapsed or already the claimant's, with
  `lease_until = now + 2x cadence` (`cadence_minutes` in the body,
  default 15). A live lease held by another driver is never
  pre-empted: the answer is 409 naming the holder.
- `POST /driver/release` — authenticated (route `driver:write`):
  the holder's own release, clearing the row.
- `POST /cycles` — authenticated (route `cycles:write`): record one
  completed cycle (`cycle_id`, `driver`, `started_at`, counts,
  notes). Accepted only for the driver the lease currently names,
  so the cycle record and the lease always agree; a duplicate
  `cycle_id` is refused, never overwritten.
- Cron Trigger (`*/15 * * * *`) — the **hosted control-plane tick**:
  claim the lease as `hosted`, record one `conductor_cycles` row for
  the tick, stamp the `last_hosted_cycle` cursor, heartbeat into
  `conductor_hosted_meta`, then release the lease after all writes
  succeed. The lock protects the tick's critical section, not the gap
  between ticks. When another driver holds a live lease the tick
  stands down — no claim, no cycle row — and writes only the
  observed-holder heartbeat, as the scaffold did.

## What a hosted cycle is — and is not

The control-plane cycle runs here: arbitration, records, cursors.
The session-facing sweep and dispatch judgment (session verdicts,
nudges, launches) remains agent work riding on its session homes —
OpenCode-server sessions are the exempt unit (Drew, 2026-11-29) and
Actions exec is already hosted. An agent driver on any seat claims
through this door and records its cycles here, counts included; the
cron's own rows carry null counts and a note saying exactly that. The
cron releases its lease after each completed control-plane tick, so
an agent driver can claim the same D1 state between ticks. The laptop
conductor programme remains one such claimant when its scheduler is
restored (#15123 family). One state store, two possible drivers —
never two at once.

## Seat client

`client/conductor.ts` (bun): `driver`, `cycles [--limit n]`,
`claim <driver> [--cadence-minutes n]`, `release <driver>`,
`record-cycle <cycle.json>`, and `identity`. The local `identity` command
requires the current `OPENCODE_SESSION_ID` and prints a session-scoped
worker/lane pair plus the same explicit `session_id` for conductor queue
claims; it never falls back to a possibly inherited `FLEET_SESSION_ID`.
Hosted-first; the token comes from
`FLEET_CONDUCTOR_TOKEN` or `~/.config/fleet/conductor-door-token`
(0600; the plaintext lives in Bitwarden Secrets by the name
`fleet.conductor-hosted-token`, only its SHA-256 is configured on
the Worker). Reads fall back to the laptop conductor log over the
standing laptop route when the door is unreachable, and say so;
writes have no laptop fallback and fail loudly.

## Worker configuration

`wrangler.toml` declares the hosted Worker (`name = "fleet-conductor-hosted"`,
`main = "src/index.ts"`, `compatibility_date = "2025-09-15"`,
`workers_dev = true`, `[observability] enabled = true`) with:

- `DB` (`[[d1_databases]]`) — D1 binding for `database_name = "fleet-conductor"`
  (`database_id = "2b1edc83-5c7f-4bbe-ae87-589a8f06bdb8"`,
  `migrations_dir = "migrations"`, including `migrations/0001_hosted_meta.sql`
  for `conductor_hosted_meta`).
- `CF_VERSION_METADATA` (`[version_metadata]`) — fallback version metadata
  binding read by `/health` and `/version`.
- `[triggers] crons = ["*/15 * * * *"]` — every-15-minute hosted control-plane
  tick.

## Deploy / rollback

CF-1 versions standard only: `.github/workflows/cf-worker-versions-release.yml`,
worker row `fleet-conductor-hosted` (versions upload → versions
deploy → `/health` gate; rollback is a version promotion in the same
workflow). `wrangler deploy` is refused by the package script.
Caller provisioning installs the `CALLER_TOKEN_SHA256` table (a
secret text binding via `wrangler versions secret put` in the
versions model): `{ "<sha256hex>": { "label": "...", "routes":
["driver:read", "driver:write", "cycles:read", "cycles:write"],
"active": true } }`. Until it happens the authenticated doors
answer 503 by design. Rollback of the driver behaviour itself:
release the `hosted` lease (`POST /driver/release`) and disable
the cron trigger in `wrangler.toml`; the next claimant takes over
on release or expiry, and the D1 history persists either way.

## Tests

`bun test` (test/) with an in-memory fake D1 that mirrors the
claim's WHERE semantics; `bunx tsc --noEmit` typechecks. Oracles:
fail-closed auth, no pre-emption of a live lease, holder-only
release, cycles recorded only for the lease holder, the cron
standing down under another driver's live lease.

## Next slices (on #16851)

The fallback drill with the literal laptop programme (it adopts
claim-through-the-door when its scheduler is restored, #15123
family), and any cadence change the real cycle record argues for.

## Schedule & CI registry alignment

Cross-reference with [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) (**Surface 4** and **Surface 7**, #16851, #17839, #15793):

- **Worker cron trigger ([`wrangler.toml`](wrangler.toml) `[triggers]`):** `*/15 * * * *` (every 15 minutes UTC) runs the hosted control-plane tick in [`src/index.ts`](src/index.ts) (`scheduled`), claiming and releasing the `conductor_driver` lease around each tick's writes (and standing down when another driver holds a live lease).
- **Scheduled health polling:** polled every 5 minutes (`*/5 * * * *` UTC) by `pm-console-edge` via the `FLEET_CONDUCTOR_HOSTED` service binding ([`pm-stack/console/edge/wrangler.jsonc`](../../../pm-stack/console/edge/wrangler.jsonc)).
- **Nightly CI (`29 7 * * *` UTC + `workflow_dispatch`):** [`.github/workflows/fleet-hosted-worker-tests.yml`](../../../.github/workflows/fleet-hosted-worker-tests.yml) runs `bun test` for `pkgs/fleet/conductor-hosted` (#17839).
- **Automatic deploy (not scheduled):** [`.github/workflows/fleet-conductor-hosted-deploy.yml`](../../../.github/workflows/fleet-conductor-hosted-deploy.yml) triggers on pushes to `main` touching `pkgs/fleet/conductor-hosted/**` and delegates to [`.github/workflows/cf-worker-versions-release.yml`](../../../.github/workflows/cf-worker-versions-release.yml).
