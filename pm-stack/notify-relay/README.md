# pm-notify relay — the pm-stack dead-man's switch at the edge

Phase 2 of the pm-stack notifications program
([#8569](https://github.com/developing-today/code/issues/8569)),
built to the design record
`doc/2026-11-17_design_pm8569_notifications_phase2.md`.
This package started as step 1 of the design's ordered split (relay
skeleton + dead-man's switch) and now also routes step 2 (event mirror),
step 3 (edge answer intake), `POST /notify` producer intake (`#14950`),
and `GET /version` (`#15793`).

**Producer intake added 2026-12-01** ([#14950](https://github.com/developing-today/code/issues/14950),
under Drew's laptop-independence order of the same day): the
`POST /notify` door below. It extends the edge's send authority
beyond `stack.silent`/`recovered` to producer-raised events —
the design's separately-reviewed cutover, granted by that order
and recorded on the issue.

## What it does

The aggregator on the laptop POSTs a heartbeat every ~60s and
mirrors its push-subscription set here. A single Durable Object
(`PmNotify`, bound as `PM_NOTIFY` in `wrangler.toml`, singleton `"pm-notify"`)
holds that mirror and one alarm:

- Every heartbeat re-arms the alarm at last-beat + 150s.
- An alarm fire with no intervening beat opens a **silent
  episode** and sends exactly one `stack.silent` Web Push ("PM
  stack is down", with the silence start) to the mirrored
  subscriptions — no cron, no laptop, no Muse in the path.
- The first heartbeat after silence closes the episode and sends
  exactly one **recovered** push naming the downtime.

The dead-man's switch rides the `incident` preference class
(default-on, breakthrough — quiet hours never hold it); since
2026-12-01, `POST /notify` (`#14950`) also delivers producer-raised
preference classes to the mirrored subscription set. The board never
moves to the edge (the NO-GO half of the ruling); the unauthenticated
read surfaces are `GET /status` and `GET /version` (`#15793`).

## Routes (closed list)

| Route                                                                        | Auth               | Lands in                                                                                    |
| ---------------------------------------------------------------------------- | ------------------ | ------------------------------------------------------------------------------------------- |
| `POST /mirror/subscriptions`                                                 | shared secret      | step 1 (this package)                                                                       |
| `POST /heartbeat`                                                            | shared secret      | step 1 (this package)                                                                       |
| `POST /notify`                                                               | shared secret      | #14950 producer intake (2026-12-01): deliver a producer-raised event to the mirrored set    |
| `GET /status`                                                                | none (minimal)     | step 1 (this package)                                                                       |
| `GET /version`                                                               | none (minimal)     | `#15793`; `{ok, service, version}` from `VERSION` var (answered by fetch, never the DO)     |
| `POST /mirror/event`                                                         | shared secret      | step 2; append-only, deduped by `mirrorId`, pruned after 30 days, never sent at the edge    |
| `GET /answer/:ledgerId`, `POST /api/needs-drew\|needs-user/:ledgerId/answer` | per-question token | step 3                                                                                      |
| `OPTIONS /api/needs-drew\|needs-user/:ledgerId/answer`                       | none (CORS)        | step 3; answers `204` with `Access-Control-Allow-Methods: POST` for answer-button preflight |
| `GET /answers`, `POST /answers/ack`                                          | shared secret      | step 3; the aggregator's drain of answers taken at the edge, acked by answer id             |

Everything else 404s. The heartbeat response carries
`pendingAnswers`, the count of answers taken at the edge and not yet
drained; the aggregator drains when it is above 0.

## Producer intake (`POST /notify`, #14950)

The hosted notify door: any fleet producer raises a needs-user
event and the Durable Object delivers it to the mirrored
subscription set at the point of detection — no laptop in the
path, which is the point: when the laptop is down, the throat's
own sends die with it, and before this door the edge could only
ever say "the stack is down", never the thing a producer actually
needed Drew to hear.

- Body: `{eventId, class, title, body, objectRef?, url?}`. The
  `eventId` is the dedupe key (derive it from the event, e.g.
  `decisions:<setId>`; a retry with the same id is acked as
  `duplicate` and never double-sends). Classes are the throat's
  preference classes; `needs-drew` normalizes to `needs-user`.
- Semantics mirror the throat: a class is delivered unless the
  subscription explicitly toggled it off; quiet hours hold every
  class except breakthrough `incident`.
- An event with no currently-deliverable target is **held**, not
  dropped: it waits in a bounded pending buffer (50 events,
  7-day expiry) and flushes on the contacts the DO already has —
  a fresh subscription snapshot, a heartbeat, the alarm, or the
  next `/notify`. The 2026-11-29 failure (the silent alert
  reached 0 subscriptions and was gone) becomes deferred
  delivery.
- The response and `GET /status` (`lastNotifyDelivery`,
  `pendingNotify`) are the read-back: `{outcome: "sent" |
"held" | "duplicate", delivery: {sent, gone, failed, targets,
holdReason?}}` with `holdReason` one of `no-targets`, `quiet`,
  `send-failed`.
- Producer CLI: `scripts/send-notify.ts` (strict arguments;
  resolves the shared secret by name, never prints it).

Oracles: `test/notify.test.ts`.

One honest limit, verified 2026-12-01: delivery needs a
subscription to deliver _to_. Both registry stores
(`push_endpoints` in Turso and D1 fleet-platform) read 0 rows —
no device has a live push subscription registered, so until a
subscription is created from a real browser (the console's
alerts/preferences page, a device-side act), every send —
laptop or edge — reaches nobody, and this door's events wait in
the pending buffer. The moment a subscription registers, the
aggregator mirrors it within a beat and held events flush.

## Answer intake (step 3)

A needs-Drew question is answerable at the edge once the aggregator
mirrors it with `payload.needsDrew` carrying the question, its
options and `tokenHash` (sha256 hex of the per-question answer
token). The edge never holds the token itself. A later `cleared`
mirror event for the same `needs-drew:<ledgerId>` withdraws it, and
a question raised more than 7 days ago is expired, the same window
as the laptop's open list.

- `GET /answer/:ledgerId?t=<token>` serves the answer page. A wrong
  token and an unknown question get the same 403 page; a withdrawn
  or expired question gets 410; an answered one shows the receipt.
- `POST /api/needs-drew/:ledgerId/answer` takes `{token, optionId |
optionIds | freeText}` under the laptop route's rules. The first
  answer per question wins; a repeat (double tap, retry) returns the
  first answer id with `duplicate: true` and stores nothing.
- The aggregator drains with `GET /answers`, applies each answer to
  its ledger exactly as the laptop route would, then
  `POST /answers/ack {answerIds}`. An ack is idempotent.

Oracles: `test/answers.test.ts`.

`test/event.test.ts` is the event-mirror comparison harness: it keeps a
source-ledger fixture for incident, needs-Drew, and quota-wall events,
posts those events (including a concurrent duplicate), and compares the
source IDs with the Durable Object's stored mirror log. It also verifies
that the event path leaves edge delivery state untouched.

## Recorded deviation from the design letter

Design §3 names an epoch change as the recovery signal, on the
stated ground that a same-epoch heartbeat after silence "cannot
occur". A suspended laptop is the counterexample: it stops
beating without dying and resumes with the same epoch. This
implementation closes the episode on the **first beat after
silence, epoch change or not** — the design's invariant (exactly
one down push, exactly one recovered push per episode) holds
under both signals, and a same-epoch resume can never strand an
episode open (which would suppress the next episode's down
push). The heartbeat state records both epochs so the two cases
stay distinguishable in the delivery record.

## Secrets — by name only

No secret value lives in this repo. Custody (design §4):

| Secret               | Role                                  | Where it lives                                                                                                                                                      |
| -------------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Relay shared secret  | Authenticates the laptop → edge POSTs | Bitwarden `pm-aggregator.notify-relay-shared-secret`; set on the Worker as `RELAY_SHARED_SECRET`                                                                    |
| VAPID private key    | Signs the edge's Web Push sends       | The existing aggregator keypair (custody moves, the keypair does not change): Bitwarden `pm-aggregator.vapid-private-key`; set on the Worker as `VAPID_PRIVATE_KEY` |
| Cloudflare API token | Deploys (wrangler)                    | Bitwarden, the existing day-to-day CF token; deploy-time only                                                                                                       |

## Scheduling, CI & production release

- **Scheduling (`wrangler.toml`):** No Cloudflare `[triggers]` cron is declared. The sole edge scheduler is the singleton `PmNotify` Durable Object (`PM_NOTIFY`, SQLite migration `v1`) alarm re-armed at `last-beat + 150s` by the laptop aggregator's 60s heartbeat ([`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) Surface 6 for the laptop heartbeat; Surface 7 for the edge DO alarm; update the registry in the same pass whenever the heartbeat cadence or alarm window changes).
- **Production release ([`.github/workflows/pm-notify-deploy.yml`](../../.github/workflows/pm-notify-deploy.yml)):** Triggers on pushes to `main` touching `pm-stack/notify-relay/**` or `.github/workflows/pm-notify-deploy.yml` (and `workflow_dispatch`), delegating to [`.github/workflows/cf-worker-versions-release.yml`](../../.github/workflows/cf-worker-versions-release.yml) (`worker: pm-notify`). The gate verifies `/version` and `/status` before recording the promoted commit in `pm-stack/platform/workers.json`.
- **Secrets (one-time / rotation via wrangler):**

```sh
bunx wrangler secret put RELAY_SHARED_SECRET   # value: the Bitwarden-named secret above
bunx wrangler secret put VAPID_PRIVATE_KEY      # value: the Bitwarden-named key above
```

Then point the aggregator at it: set `PM_AGG_NOTIFY_RELAY_URL`
to the deployed Worker URL in the aggregator's environment and
restart the aggregator. Until both halves exist, each side is
inert: the relay with no heartbeats never opens an episode (an
alarm with no beat ever seen opens nothing), and the aggregator
with no URL configured never sends.

Acceptance after deploy (Drew's terms, #8569): stop the laptop
stack (or kill the tunnel) → the down push reaches the phone in
under 2 minutes; restart → exactly one recovered push naming
the downtime.

## Development

```sh
bun test          # oracle tests for the state machine + push crypto
bun run typecheck
bun run dev       # wrangler dev (local DO + alarm)
```
