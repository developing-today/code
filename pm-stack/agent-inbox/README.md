# agent-inbox

A Cloudflare Email Worker that receives mail for agent addresses, archives
every message verbatim, and makes the useful parts — especially one-time
sign-in codes and links — searchable through a small read API.

For each incoming message the worker:

1. Stores the raw `.eml` bytes, untouched, in R2
   (`agent-inbox-mail` bucket, key `raw/<YYYY>/<MM>/<uuid>.eml`).
2. Parses the message itself (hand-rolled MIME walker, no dependencies):
   headers with RFC 2047 encoded-word decoding, `text/plain` preferred,
   HTML stripped to text when that is all there is, base64 and
   quoted-printable parts decoded.
3. Extracts likely one-time codes (keyword-anchored near words like
   "code", "verification", "otp", "passcode", plus any standalone
   6-digit number) and all `http(s)` links.
4. Writes one index row per message to a Turso (libSQL) database over
   its HTTP API, including the parsed fields, a snippet, the extracted
   body text (capped at 64 KB), the codes/links as JSON, and the R2 key
   of the raw archive.

## Domain is configuration, not code

Agent addresses live at a configurable subdomain (default
`agents.security.cab`). The domain appears in exactly two places:

- the `MAIL_DOMAIN` var in `worker/wrangler.toml`, and
- the Cloudflare Email Routing rules that route those addresses to this
  worker.

The worker code itself never hardcodes the domain. Moving the service
means updating the var and the routing rules.

### Addresses to route

Route each of these at the `MAIL_DOMAIN` to the `agent-inbox` worker:

- `inbox@<MAIL_DOMAIN>` — general agent inbox
- `codes@<MAIL_DOMAIN>` — sign-in codes / OTP mail
- `alerts@<MAIL_DOMAIN>` — alerts and notifications
- `builds@<MAIL_DOMAIN>` — CI / build output
- `signups@<MAIL_DOMAIN>` — account sign-ups and confirmations
- `vendor@<MAIL_DOMAIN>` — vendor and service mail
- `test@<MAIL_DOMAIN>` — test mail

(A catch-all routing rule on the domain also works; the worker records
whatever envelope recipient each message arrives for.)

## Read API

All `/api/*` routes require `Authorization: Bearer <ADMIN_TOKEN>`
(compared timing-safely). Responses are JSON unless noted.

| Route                                   | Description                                                                                                                                                                                                                                                                                 |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET /`                                 | Health/info: `{service, domain}`. No auth.                                                                                                                                                                                                                                                  |
| `GET /api/messages`                     | List messages, newest first. Query params: `recipient`, `sender` (exact match), `subject` (substring, case-insensitive), `since` (ISO date, `received_at >= since`), `limit` (default 25, max 100). Returns summaries: id, received_at, recipient, sender, subject, codes, snippet, source. |
| `GET /api/messages/:id`                 | Full row for one message, including links and `body_text`. 404 if absent.                                                                                                                                                                                                                   |
| `GET /api/messages/:id/raw`             | The original `.eml` from R2, served as an attachment (`message/rfc822`). 404 if absent.                                                                                                                                                                                                     |
| `GET /api/latest-code?recipient=<addr>` | Newest message for that recipient that contains codes: `{code, codes, message_id, received_at, subject, sender}`. 404 `{error: "no code found"}` when there is none.                                                                                                                        |
| `POST /api/test/inject`                 | Test hook: JSON body `{from, to, subject, text}` (all strings). Builds a minimal RFC 822 message and runs it through the exact same ingest path as SMTP mail, with source `test`. Returns `{id, codes, links}`.                                                                             |

## Schema

The coordinator applies this SQL to the Turso database before (or as
part of) deploying:

```sql
CREATE TABLE IF NOT EXISTS mail_messages (id TEXT PRIMARY KEY, received_at TEXT NOT NULL, recipient TEXT NOT NULL, sender TEXT, sender_name TEXT, subject TEXT, message_id_hdr TEXT, r2_key TEXT NOT NULL, codes_json TEXT NOT NULL DEFAULT '[]', links_json TEXT NOT NULL DEFAULT '[]', snippet TEXT, body_text TEXT, size_bytes INTEGER, source TEXT NOT NULL DEFAULT 'smtp');
CREATE INDEX IF NOT EXISTS idx_mail_messages_recipient ON mail_messages(recipient, received_at);
CREATE INDEX IF NOT EXISTS idx_mail_messages_received ON mail_messages(received_at);
```

## Configuration

Set in `worker/wrangler.toml`:

- `MAIL_DOMAIN` — the agent mail subdomain (see above).
- `TURSO_URL` — the libSQL database URL.

Secrets (set by the coordinator with `wrangler secret put`, never
committed):

- `ADMIN_TOKEN` — bearer token for the read API.
- `TURSO_TOKEN` — auth token for the Turso HTTP API.

Binding:

- `MAIL_BUCKET` — R2 bucket `agent-inbox-mail` for the raw `.eml` archive.

## Deployment (live, 2026-10-23)

- Worker: `agent-inbox` — https://agent-inbox.developing-today.workers.dev (version e78edc0a-5729-4ae5-9a94-36adf96c9be4 at deploy). Secrets set: ADMIN_TOKEN, TURSO_TOKEN.
- R2 bucket: `agent-inbox-mail`. Turso: `muse-meta` table `mail_messages` (+2 indexes).
- DNS added (only): MX agents.security.cab → route1/2/3.mx.cloudflare.net (56/14/5), TXT agents.security.cab SPF `v=spf1 include:_spf.mx.cloudflare.net ~all`.
- Routing rules (literal → worker agent-inbox): inbox c1eb0681bdff4f10ab035dc396a2e8b8, codes 0d3c09383bdf4c0cbe1e48f539aefe93, alerts 1a6ccbe9470f47ccae82b25429ab8391, builds d9706a4767024d528671bbe3dbef86d1, signups 9c318bd684214e278670eb2fef965e22, vendor 6aa62d6c97924e28882a4b41f3f8804d, test f8990c78ca5c4498a9ca41ca6c8a252a.
- Secrets filed in Bitwarden (project "developing today"): `cloudflare.agent-inbox-admin-token`, `turso.muse-meta-agent-inbox-token`.
- Verified end to end 2026-10-23: synthetic injects (code 481516 extracted; ordinary mail indexed) and REAL SMTP deliveries from id@security.cab via Cloudflare Email Sending (code 729405 to codes@ extracted; build notice to test@ indexed), raw .eml present in R2 for all four, read API + latest-code query correct.
- Root mail untouched (evidence/ before/after JSON): apex catch-all identical (still disabled/drop — Drew's real root mail is MXroute), zero DNS records removed or changed, apex Email Routing still disabled, apex MX unchanged.
- Known platform fact: subdomains have NO catch-all in Cloudflare Email Routing (apex only). New agent addresses = one more literal rule. Zone setting `support_subaddress` is currently false; enabling it (Zone Settings Write) would let inbox+tag@agents.security.cab match the inbox@ rule.
- Before/after evidence: ~/workspace/agent-inbox/evidence/

## Scheduling, provenance & CI posture

- **Worker scheduling (`pm-stack/agent-inbox/worker/wrangler.toml`):**
  Declares zero Cloudflare `[triggers]` crons; the Worker is strictly
  event-driven (Cloudflare Email Routing + HTTP read API) and requires
  no Surface 7 cron row in `doc/fleet-schedule-registry.md`.
- **Deployment posture (`pm-stack/platform/workers.json`):** Recorded as
  `in service` and currently deployed by hand (`workflow: null`,
  `lastDeployedCommit: null`). Adding an Actions release workflow and
  verified deployed commit baseline is tracked under `#25907` / `#28196`.
- **Source provenance:** Preserved verbatim in `pm-stack/agent-inbox/`
  from `dezren39/hatch-personal` on 2026-12-15 (`#25907`; see
  `pm-stack/agent-inbox/SOURCE.md`).
