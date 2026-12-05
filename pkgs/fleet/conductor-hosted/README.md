# fleet-conductor-hosted

The fleet conductor's control plane on Cloudflare (#16851, programme
#14866). Slice 1 provisioned the dedicated `fleet-conductor` D1 and
recorded the single-driver handover rule; the scaffold slice proved
the hosted shape; **this driver slice makes the hosted plane the
default driver**, so the conductor's control plane — lease
arbitration, cycle records, cursors — runs with no laptop involved.

## What this slice does

- `GET /health` — unauthenticated: Worker version + live reachability
  of the `fleet-conductor` D1 store through the direct binding.
- `GET /version` — unauthenticated: `{ ok, service, version }`.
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
- Cron Trigger (`*/15 * * * *`) — the **hosted driver cycle**: claim
  the lease as `hosted`, record one `conductor_cycles` row for the
  tick, stamp the `last_hosted_cycle` cursor, heartbeat into
  `conductor_hosted_meta`. When another driver holds a live lease
  the tick stands down — no claim, no cycle row — and writes only
  the observed-holder heartbeat, as the scaffold did.

## What a hosted cycle is — and is not

The control-plane cycle runs here: arbitration, records, cursors.
The session-facing sweep and dispatch judgment (session verdicts,
nudges, launches) remains agent work riding on its session homes —
OpenCode-server sessions are the exempt unit (Drew, 2026-11-29) and
Actions exec is already hosted. An agent driver on any seat claims
through this door and records its cycles here, counts included; the
cron's own rows carry null counts and a note saying exactly that.
The laptop conductor programme is one fallback claimant among
others: when its scheduler is restored (#15123 family) it claims
the same lease through this door and resumes from the same D1
state. One state store, two possible drivers — never two at once.

## Seat client

`client/conductor.ts` (bun): `driver`, `cycles [--limit n]`,
`claim <driver> [--cadence-minutes n]`, `release <driver>`,
`record-cycle <cycle.json>`. Hosted-first; the token comes from
`FLEET_CONDUCTOR_TOKEN` or `~/.config/fleet/conductor-door-token`
(0600; the plaintext lives in Bitwarden Secrets by the name
`fleet.conductor-hosted-token`, only its SHA-256 is configured on
the Worker). Reads fall back to the laptop conductor log over the
standing laptop route when the door is unreachable, and say so;
writes have no laptop fallback and fail loudly.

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
