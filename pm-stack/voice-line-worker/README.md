# Voice line worker — step 1 (#9800)

The basement voice line, first step: talk to the fleet and hear the
answer, end to end, Cloudflare-direct.

- **Push-to-talk WebSocket in a Durable Object** (`src/session.ts`,
  one `VoiceSession` per session id). The page at `/` streams PCM16LE
  16 kHz mono while the button is held and sends `{"type":"stop"}` on
  release.
- **Silence is trimmed before transcription** (`src/vad.ts`):
  energy-based VAD cuts head/tail silence and collapses long internal
  pauses, and _only the trimmed audio_ is submitted — Workers AI
  transcription bills per audio minute submitted, pauses included, so
  silence is never billed and never transcribed. The transcript event
  reports seconds submitted vs seconds recorded.
- **Speech-to-text:** Workers AI Whisper
  (`@cf/openai/whisper-large-v3-turbo`) via the `AI` binding.
- **Speech out:** Workers AI MeloTTS (`@cf/myshell-ai/melotts`) speaks
  the answer back over the same socket (Drew's 2026-11-14 amendment:
  the line must talk back). Outgoing synthesis covers only the answer
  text.
- **One read-only intent** (`src/intent.ts`): queue state. The voice
  line takes no write actions; anything else gets a spoken explanation
  of the one capability. Queue state comes from the newest
  `status_snapshots` row, pushed by the fleet via `POST /ingest-status`
  (Bearer `STATUS_INGEST_TOKEN`) — a status _input_, not a voice write
  action.
- **Session ledger in D1 via `d1-gateway` / Turso** (`src/ledger.ts`,
  libSQL `/v2/pipeline` wire format, no SDK; configured in
  `wrangler.toml` with `LEDGER_BACKEND = "d1-gateway"` over the `D1GW`
  `VoiceLineGateway` service binding, with direct Turso HTTP when
  `LEDGER_BACKEND` is unset/`turso`): every completed utterance writes
  a `sessions` row — session
  id, timestamps, transcript, intent, answer, audio seconds in
  (post-trim, as submitted) and out, and the two model ids.
  `audio_seconds_out` is estimated from the answer's word count at a
  standard speaking rate until MP3 frame parsing is worth it.

The OpenCode pooled/failover version of speech (both directions) is
the companion issue #9801 and is deliberately not built here; the
socket and intent shapes do not preclude it (the DO calls the two
models in exactly two places).

## HTTP routes (`src/index.ts`)

| Route                  | Behaviour                                                                                                                                                                                    |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET /`                | Serves the push-to-talk HTML page.                                                                                                                                                           |
| `GET /ws?session=<id>` | Upgrades to a WebSocket forwarded to the `VoiceSession` Durable Object (`VOICE_SESSIONS`, keyed by `session` or a generated UUID).                                                           |
| `GET /health`          | Returns `{ ok: true, latestQueueSnapshotAt }` from the configured ledger (`null` if no snapshot or unreadable).                                                                              |
| `GET /version`         | Unauthenticated `{ ok, service, version }` deployed commit stamp (`#15793`; non-GET returns `405`).                                                                                          |
| `POST /ingest-status`  | Bearer `STATUS_INGEST_TOKEN` required (`401` when missing or mismatched); validates body (`400` on malformed JSON or invalid counts, `#11014`) and stores the latest `status_snapshots` row. |

## Run / deploy

```sh
bun install
bun test            # VAD + intent suites
bunx tsc --noEmit
bunx wrangler dev   # local: AI binding runs remote against the account
```

The checked-in `wrangler.toml` remains the local-development configuration.
Production changes use the pinned Cloudflare `cf` CLI and separate upload and
promotion workflows. Uploading creates an immutable Workers Version and does
not change traffic. Promotion is an explicit, separately approved operation.
The workflows stage their pinned cf/Build Output toolchain from `ci/` in a
disposable directory. This does not replace the package, lockfile, or
`wrangler.toml` used by the existing operator commands.

Use the manual GitHub Actions workflow for version uploads once both protected
environments are configured.
It creates a version tagged with the full source SHA, upload run ID, and
attempt, with the full source SHA in its message. Its receipt binds the UUID
reported by cf to the Worker, an account fingerprint, and the upload attempt;
it is published as an Actions artifact. Upload does not create a deployment
or change the serving split. Check provider Version URL settings separately:
an upload-only operation is not isolated from production resources.

`.github/workflows/voice-line-worker-deploy.yml` runs on pushes to `main`
touching `pm-stack/voice-line-worker/**` or the workflow file itself (as well
as `workflow_dispatch`), running offline tests and build first before uploading
an immutable candidate (`voice-line-worker-upload`) and gating promotion behind
`voice-line-worker-production`. `.github/workflows/voice-line-worker-promote.yml`
remains a separate manual (`workflow_dispatch`) promotion workflow limited to
`main`, and requires the uploaded Version UUID, its full source
SHA, upload run ID and attempt, and the expected currently serving Version
UUID. Before promotion the workflow checks that the source commit is reachable
from `main`, the candidate
has the exact SHA and upload-run tag plus the full-SHA message, the referenced
upload run succeeded from the expected workflow on `main` at that SHA,
Cloudflare marks it deployable, and the
currently serving deployment is a single 100% version matching the supplied
expected ID. It checks the serving version again immediately before promotion
and verifies that the exact deployment returned by cf is the latest active
deployment and serves the candidate at 100%. The immediate recheck is not an
atomic compare-and-swap against other writers; keep the release window free of
out-of-band deployment changes.

Before enabling either workflow, configure these repository environments
(environment protection and secrets cannot be declared in workflow YAML).
A preflight with only the GitHub workflow read token against the GitHub deployment environment API
halts before the deploy job attaches a missing or insufficiently protected
environment:

1. `voice-line-worker-upload`: allow deployments from `main` only; require an
   independent reviewer, prevent self-review, and disallow administrator
   bypass; add the environment secret
   `CLOUDFLARE_VOICE_LINE_UPLOAD_TOKEN`.
2. `voice-line-worker-production`: allow deployments from `main` only; require
   an independent reviewer, prevent self-review, and disallow administrator
   bypass; add the environment secret
   `CLOUDFLARE_VOICE_LINE_PROMOTION_TOKEN`.
3. Set the non-secret environment variable `CLOUDFLARE_ACCOUNT_ID` in both
   environments.

Create separate Cloudflare API tokens with the Individual Workers Editor role
scoped only to the existing `voice-line` Worker. Store them only as the named
environment secrets above. These workflows do not read generic repository or
organization token secrets. The upload job receives only its environment
secret; the promotion job receives only its own secret after the production
environment approval passes.

No voice call or health request is part of either workflow; promotion verifies
the Cloudflare deployment read-back only.

### Existing operator path

If the protected release workflows are not ready, the existing, manually
authorized operator path is still `bun run deploy` from this directory.
That runs the locked Wrangler against `wrangler.toml` and changes serving
traffic. It is not a substitute for approving a production deployment.

Deploy needs (account-side, one time):

1. The `voice-line-ledger` D1 database bound through `d1-gateway`'s
   `VoiceLineGateway` RPC entrypoint (`D1GW` + `LEDGER_BACKEND = "d1-gateway"`
   in `wrangler.toml`), or a Turso database URL in `TURSO_URL` when
   running with `LEDGER_BACKEND` unset/`turso` — the schema is created
   idempotently at runtime.
2. `wrangler secret put STATUS_INGEST_TOKEN` (and
   `wrangler secret put TURSO_TOKEN` when using direct Turso HTTP
   rather than `D1GW`).
3. Push a first queue snapshot:
   `curl -X POST <worker>/ingest-status -H "Authorization: Bearer $STATUS_INGEST_TOKEN" -d '{"queued":0,"claimed":0,"parked":0,"blocked":0}'`

## Ledger transport (`d1-gateway` configured)

The default is still Turso HTTP (`LEDGER_BACKEND` absent or `turso`), with
unchanged `TURSO_URL` / `TURSO_TOKEN` handling. A `D1GW` binding alone does
not select D1. Explicit `LEDGER_BACKEND=d1-gateway` selects the same-account
`d1-gateway` Worker's dedicated `VoiceLineGateway` entrypoint and calls
`D1GW.pipeline("voice-line-ledger", body)` without a bearer token. That
entrypoint accepts only the exact canonical `voice-line-ledger` name; the
existing general-purpose `Gateway` remains broader and is not confined to this
database. This boundary restricts the selected database, not caller identity.
A missing RPC binding, unknown backend, RPC failure, SQL error, or incomplete
execution list fails closed; there is no fallback write to Turso.

Both `wrangler.toml` and `cloudflare.config.ts` now configure `LEDGER_BACKEND = "d1-gateway"`, `TURSO_URL = "https://d1-gateway.developing-today.workers.dev/db/voice-line-ledger"`, and the `D1GW` service binding to `d1-gateway` (`VoiceLineGateway`). Before
activation, verify the deployed gateway's named RPC entrypoint, refresh and
verify the D1 copy, and arrange the binding/backend together through the
versioned release flow. Verify a real ledger write in D1 before considering
Turso retirement. Keep PR #16878's URL-only flip unmerged until its documented
token prerequisite is met, or explicitly supersede that approach separately.
Rollback after a D1 write must reconcile D1-only rows before returning to Turso;
changing transport alone does not copy data.

## Schedule / cron & CI posture

- **Worker crons**: `wrangler.toml` and `cloudflare.config.ts` declare no `[triggers]` / `crons`, and `src/index.ts` exports no `scheduled` handler — `voice-line` is strictly request/WebSocket-driven.
- **CI & release workflows**: `.github/workflows/voice-line-worker-deploy.yml` triggers on pushes to `main` touching `pm-stack/voice-line-worker/**` or the workflow file (plus `workflow_dispatch`), and `.github/workflows/voice-line-worker-promote.yml` provides manual (`workflow_dispatch`) promotion. There is no separate nightly CI schedule for `pm-stack/voice-line-worker` (its auto-release script tests run in `.github/workflows/scripts-test.yml`). Fleet-wide recurring schedules are tracked in `doc/fleet-schedule-registry.md`.

## Protocol

Client → server: binary PCM16LE frames; text control frames
`{"type":"start"}` (reset buffer) and `{"type":"stop"}` (process).
Server → client: JSON events `ready`, `transcript` (text + seconds
submitted/raw), `answer` (intent + text), then one binary MP3 frame
(the spoken answer), then `done` (session id + ledger seconds), or
`error`.
