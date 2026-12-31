# Aggregator HTTP routes and API

On 2026-12-24 the dashboard and console offered **62 pages and views**. [The aggregator website, page by page](website-pages.md) covers the 35 dashboard pages. [The console, view by view](console-views.md) covers the 24 entries in `VIEWS` plus the three registered modules in `public/pages/index.js`. This chapter groups the related JSON, fragment, streaming, write and asset routes by service.

## JSON twins of the manifest pages

One twin per page serves the same data as JSON. The twins are named on their pages in [The aggregator website, page by page](website-pages.md); the irregular spellings are the contract:

- `/api/overview.json` for `/`; `/api/today.json` for `/today`; `/api/digest.json` and the list `/api/digests.json` for `/digest`; `/api/attention.json` for `/attention`; `/api/needs-user` for `/needs-user`; `/api/reports.json` for `/reports`; `/api/spaces.json` for `/spaces`; `/api/timeline.json` for `/timeline`; `/api/board.json` for `/board`; `/api/roadmap.json` for `/roadmap`; `/api/conflicts.json` for `/conflicts`; `/api/quota.json` for `/quota`; `/api/dns.json` for `/dns`; `/api/aa.json` for `/aa`; `/api/search.json` for `/search`; `/api/comments/queue.json` and the full list `/api/comments.json` for `/comments`; `/api/program.json` and `/api/program-project.json` for `/program` and `/program/&lt;id&gt;`; `/api/queue.json` and the orchestration twin `/api/orchestration.json` for `/queue`; `/api/alerts.json` for `/alerts`; `/api/notifications.json` for `/notifications`.
- `/api/registry.json` is the twin of `/sessions` — not `/api/sessions.json`.
- `/api/health` is the twin of `/health` — no `.json` suffix. One health assembly feeds page and twin; the twin additionally returns per-page render state (`route`, `lastRenderedAt`, `ok` per manifest page).
- `/api/events.json` is the twin of `/events`, paginated, with a `rel=next` link emitted by `server.ts`.
- `/api/prompt/threads` is the twin named in the manifest for `/chat`.
- `/api/projects.json` still serves although `/projects` itself is a redirect, not a page.
- `/decisions` and `/pages` declare no twin in `pages.ts`. For decisions the server implements its own API family regardless — D7; see the decisions group below.

## JSON reads beyond the manifest twins

These `server.ts` reads serve assembled machine views that are not one-to-one twins of a manifest page, so no page in website-pages.md names them:

- `GET /api/activity.json` — **What it is:** the activity-ingestion state (#3321): per-source checkpoints, gap records, and source statuses from the activity store, plus the documented source coverage (`ACTIVITY_SOURCE_COVERAGE`). The machine twin of the sections the `/events` page renders below its table.
- `GET /api/views.json` — **What it is:** the saved views (#1276), per owner with `?owner=<kind>:<id>`, or all owners' views when the parameter is absent.
- `GET /api/coverage.json` — **What it is:** the attention assembly's source coverage plus its expired-item count (`{coverage, expired}`); it shares the cached attention context with `/api/attention.json`.
- `GET /api/flow-analytics.json` — **What it is:** the flow-analytics twin (#4829, step 2 of #1281): the numbers the step-3 charts render, computed from the #3981 item-history store; every group carries its computation window and gap signal.
- `GET /api/outcomes.json` supplies the data behind `/outcomes`, including totals, job, model and session groups, and curated quality links. Use `drill` on the API to inspect job or session facts by `key`, model facts by `provider` and `model`, issue facts by `ref`, or unattributed facts by `reason`. An invalid selector returns HTTP 400. A corrupt ledger or quality links file returns HTTP 500 with `outcome_fact_store_corrupt` or `outcome_quality_link_source_corrupt`.
- `GET /api/forecasts.json` — **What it is:** the shared forecast contract (#3984): the identical contract objects the Roadmap and Projects pages render as one-line summaries, with `contractVersion`; `?subject=<ref>` filters to one subject.
- `GET /api/quota-analytics.json` — **What it is:** the analytics and projection model behind `/quota`'s section — the identical object the page renders from, built from the quota and usage views.
- `GET /api/releases.json` — **What it is:** milestone close-out snapshots over the collector's per-item milestone ingestion (#9067): program milestones get retroactive counts; release milestones get the close-out record (counts split closed vs carried-over, the release date, and the description line).
- `GET /api/push-census.json` — **What it is:** the one push census read (#14084 S2): endpoints by transport/client, last successful send, and the needs-user backlog with blocked-by totals; the same read backs the `/api/health` pushCensus field. **Failure shapes:** an unavailable push registry answers 503 with `{available: false}`.

## Decisions and needs-Drew endpoints

- `POST /api/decisions/&lt;setId&gt;/submit` — **What it is:** the answer endpoint for one decision set; the body carries `{submissions}`. **Behaviour:** resolutions record first-resolution-wins in the aggregator's decisions store; drafts for a resolved question are deleted. **Failure shapes:** none recorded in the survey.
- `POST /api/decisions/&lt;setId&gt;/defer` and `POST /api/decisions/&lt;setId&gt;/request-info` — **What it is:** the other two resolution kinds from the page client: defer (with a lean of `none`, `skeptical`, or `approve`) and request-info.
- `POST /api/decisions/&lt;setId&gt;/events` — **What it is:** draft and edit events from the page client. **Alias:** `/api/decision-sets/&lt;setId&gt;/events`.
- `GET /decisions` — **What it is:** the decision-set index page itself (HTML; the manifest declares no JSON twin for it — D7). **Inputs:** `?view=` selects `today`, `week`, `recent`, or `all`. **Defaults:** `recent` — the rolling last-7-days window (`DECISIONS_OPEN_MAX_AGE_MS` in `src/decisions.ts`; handler `handleDecisionsIndex` in `src/server-decision-routes.ts`) — so the landing view is the current workload, with all-time behind the `all` view. A set with an unparseable raise time appears only in `all`.
- `POST /api/decisions/dismiss` — **What it is:** the decision-set aging policy's bulk-dismiss operator endpoint (#14064, PR #14413). **Inputs:** `{setIds}` — an array of up to 512 set ids. **Behaviour:** every still-open question in each named set is recorded as a deferral with lean `none` (`dismissDecisionSets` in `src/decisions.ts`, via `aging-bulk-dismiss`, comment "Bulk-dismissed by the decision-set aging policy."), so the set leaves the workload with its provenance intact; already-resolved questions are untouched, and unknown set ids are reported in the result, never an error. It backs the abandoned fold's dismiss-all in the `all` view of `/decisions`. **Failure shapes:** the endpoint sits behind the alerts-intake bearer (operator surface, same as the alert writes) — it closes questions without a per-set token, so no token path reaches it; an unauthorised call answers 401.
- `POST /api/decisions/sweep` — **What it is:** the aging policy's answered-elsewhere sweep (#14064, PR #14413). **Inputs:** `{answeredElsewhere}` — up to 1024 entries `{qid, optionId?, optionLabel?, freeText?, comment?}`. **Behaviour:** closes every still-open question the ledger or another surface already answered (`sweepDecisionSets` in `src/decisions.ts`, via `ledger-sweep`); first resolution wins, so a question already ruled keeps its ruling. Entries that cannot apply are reported as skipped with a reason (`unknown-question`, a bad option, an empty answer), never an error; the result also reports every set's aging status (`settled` / `active` / `abandoned`), and the store is written only when at least one question closes. **Failure shapes:** same alerts-intake bearer as dismiss; 401 when unauthorised.
- `POST /api/decision-sets` — **What it is:** the v2 set-submission endpoint used by `scripts/submit-decision-set.ts`, with a `--refresh` mode for standing ledger-mirror sets such as the standing open-questions set. **Alias:** `POST /api/decision-sets/submit` — the same handler (`server-decision-routes.ts`); both spellings sit behind the alerts-intake bearer. The older producer path is `scripts/raise-decision-set.ts`, which posts a set through `POST /api/alerts` with the `decisionSet` extension, one push per set.
- `POST /api/needs-drew/&lt;ledgerId&gt;/answer` — **What it is:** the answer endpoint for a single raised needs-Drew question. **Inputs:** the body is `{token, optionId}`; the per-question token in the answer-page URL is the authority. **Behaviour:** the service worker posts to this endpoint directly on a notification tap, with no page open; the generated page client is the fallback. The resolution enters the same decisions-ledger machinery as a set answer. **Store (D9):** `recordAnswer` in `pm-stack/aggregator/src/needs-drew.ts` writes it to the needs-Drew question store, the file at `cfg.needsDrewFile`. That path is `PM_AGG_NEEDS_USER_FILE`, else the legacy `PM_AGG_NEEDS_DREW_FILE`, else `needs-user.json` (or the legacy `needs-drew.json` where only that exists) under `~/.local/state/pm-aggregator/`, resolved by `needs-user-state-path.ts`. Decision sets keep their own store, `decisions.json`. The first answer wins. The route also matches `/api/needs-user/&lt;ledgerId&gt;/answer`.
- `GET /api/needs-drew.json` — **What it is:** the needs-Drew census: open issues and PRs labelled `user/review` or `user/escalated` across the fleet repos, deduped, with `hands:v1` markers (`kind: physical`, `interactive-login`, `payment`, `signature`). **Behaviour:** the console splits this census into hands, reviews, and other/escalated. The aggregator census itself never writes labels — D4. **Alias:** `GET /api/needs-user.json` — the current-name spelling of the same route and response shape (#1226); the `.json`-suffixed needs-drew spelling is the legacy alias kept for deployed clients.

## Actions, comments, and reports writes

- `POST /api/actions` and `POST /api/actions/batch` — **What it is:** dashboard actions on tier items (`src/actions.ts`). **Inputs:** kinds are `triage` (acknowledge, snooze, escalate, de-escalate, answer, delegate, dismiss), `status-request`, `session` (poke, answer, stop), and `preference` (set-delegation-default). **Behaviour:** consumers poll `GET /api/actions.json?state=new`; outcomes return through the result endpoint below. Session actions are consumed by the fast session-action consumer for `opencode-laptop`.
- `POST /api/actions/result` — **What it is:** the outcome return path. **Inputs:** the body is `{id, outcome, byRun, note}`, with `outcome` one of `applied` or `rejected`.
- `GET /api/actions/outage-queue.json`, `POST /api/actions/outage-queue/confirm`, `POST /api/actions/outage-queue/reject` — **What it is:** the outage-queue variant of the action flow (`src/outage-queue.ts`).
- `POST /api/comments` — **What it is:** a dashboard-native comment (store `src/comments.ts`), the write behind `/discuss/&lt;subject&gt;`.
- `POST /api/comments/triage` — **What it is:** triage of a dashboard comment.
- `POST /api/comments/github-result` — **What it is:** the external poster reports the GitHub result back. **Behaviour:** the dashboard itself never writes GitHub; a fleet job applies and posts, and this endpoint records the outcome.
- `POST /api/reports/resolve` — **What it is:** resolve a prose conflict by choosing a stored version. `POST /api/reports/late-update` — the late-update write for a report.
- `POST /api/conflicts/rulings` and `DELETE /api/conflicts/rulings` — **What it is:** the conflict-ruling writes behind `/conflicts` (`server-write-routes.ts`). POST records a ruling (201) and DELETE revokes it by `classId`; both sit behind the IdP write-role check and the Drew access-author check, and both invalidate the cached ruling views on success. **Failure shapes:** a malformed ruling is a 400; revoking a ruling that does not exist is a 404.
- `POST /api/roadmap/annotations` and `POST /api/roadmap/annotations/alias` — **What it is:** roadmap annotations (`src/roadmap-annotations.ts`); annotations write back onto roadmap rows.

## Prompt and chat endpoints

- `POST /api/prompt` and `GET /api/prompt` — **What it is:** submit a prompt and list prompts (`src/prompts.ts`).
- `GET /api/prompt/threads`, `GET /api/prompt/thread/&lt;id&gt;`, `GET /api/prompt/&lt;id&gt;` — **What it is:** thread list, one thread, one prompt.
- `GET /api/prompt/&lt;id&gt;/attachments/…` — **What it is:** a prompt's attachments (`src/prompt-attachments.ts`). `PATCH /api/prompt/&lt;id&gt;` — update a prompt. `GET /api/prompt/unread-count` — the unread count behind the `/chat` navigation badge.
- `GET /ws/prompt/&lt;id&gt;` — **What it is:** the WebSocket upgrade for a prompt thread (`promptWsUpgrade` in `server.ts`; `src/prompt-ws.ts`).

## Alerts, push, and quota writes

- `POST /api/alerts` — **What it is:** the alert throat intake. **Inputs:** a bearer intake token, resolved by secret name (`pm-aggregator.alerts-intake-token`, via `src/secrets.ts`); extensions include `decisionSet` (decision-set producers) and `stackHealth` (health hooks). **Behaviour:** posts land in the alerts store and engine in `src/alerts.ts`.
- `POST /api/push/subscriptions` — **What it is:** the push subscription upsert path; the preferences page reads stored subscriptions through it. `POST /api/push/test` — a test send (object reference `test:push`). `POST /api/push/test-class` — a per-class test send (references `test:&lt;class&gt;`, landing URLs per class from `notifications.ts`). `GET /api/sw-probe` — the service-worker probe.
- `GET /api/alerts/preferences.json` — **What it is:** the twin of `/alerts/preferences`.
- `POST /quota/refresh` and `POST /api/quota/refresh` — **What it is:** the quota refresh writes behind `/quota`. `GET /api/quota/service.json?id=&lt;serviceId&gt;` — the twin of `/quota/service/&lt;id&gt;`, reading the `id` query parameter (`server.ts:1563`); returns `{service, history, paces}` on match or HTTP 404 with `{error: "unknown service", id}` when missing or unknown.

## Fragments, streaming, identity, and miscellany

- `/frag/overview`, `/frag/board`, `/frag/today`, `/frag/queue` — **What it is:** Datastar fragments for in-page refresh; `/frag/attention/*` fragments exist under the attention branch.
- `/freshness/stream` — **What it is:** the server-sent-events freshness stream; its snapshot twin is `/api/freshness-events.json`.
- `/api/item/&lt;id&gt;.json` — **What it is:** the machine twin pattern for `/item/&lt;subject&gt;`. **Failure shapes:** an unresolved id is a 404 case (#4969).
- `/api/author-identities` and `/api/admin/identity-registry` — **What it is:** identity registry reads and administration (`server.ts`).
- `POST /api/stack-token/exchange` — **What it is:** the break-glass and stack token exchange (`src/stack-token.ts`, `src/break-glass.ts`; script `scripts/issue-break-glass-token.ts`). **Inputs:** the target must be `kaneo`, `pad`, or `grist`.
- `POST /webhooks/github` — **What it is:** the aggregator's GitHub metadata webhook.

## Static and PWA routes (aggregator)

- `/sw.js` — the aggregator PWA service worker, generated from `src/sw-source.ts`. `/manifest.webmanifest` — the PWA manifest.
- `/assets/app.css`, `/assets/datastar.js`, `/assets/aa-explorer-computations.js`, `/assets/push-client.js`, `/assets/prompt-badge.js`, `/assets/freshness-client.js` — the dashboard's static assets.

## Console server routes (non-view)

From `pm-stack/console/src/server.ts`, base path `/console`:

- `GET /console/health` — unauthenticated; returns `{ok:true}`. `GET /.well-known/assetlinks.json` — Android App Links, unauthenticated. `GET /manifest.webmanifest` — the console PWA manifest.
- `POST /console/device/link` and `GET /console/device/summary` — linked-phone authentication, checked by phone link, not by sign-in. `GET /console/edge/key` — the edge verification public key. `GET /console/&lt;apk&gt;` — the Android APK itself, signed-in owner only.
- Static files: `app.js`, `app.css`, `outbox.js`, `sw.js`, `icon.svg`.
- Reads: `GET /console/api/me`, `GET /console/api/overview`, `GET /console/api/agents`, `GET /console/api/messages`, `GET /console/api/services`, `GET /console/api/push`, `GET /console/api/machines`, `GET /console/api/signin`, `GET /console/api/devices`, `GET /console/api/doc/&lt;name&gt;` (the named docs the edge and console serve, `DOC_NAMES` in `console/src/docs.ts`, including the questions doc), and `GET /console/api/question` (a single-question read, `deps.work`).
- Writes: `POST /console/api/act` — the generic audited action endpoint; the action table is in [The question sets, enumerated](question-sets.md). Route-shaped writes: `POST /console/api/queue/&lt;task&gt;/&lt;action&gt;`, `POST /console/api/prs/&lt;n&gt;/merge`, `POST /console/api/priorities/&lt;issue&gt;/rank`, `POST /console/api/issues/&lt;n&gt;/comment`, `POST /console/api/services/&lt;unit&gt;/&lt;action&gt;`, and the logs read `GET /console/api/services/&lt;unit&gt;/logs?lines=`.
- Gate behaviour: non-`/console` GET and HEAD paths are proxied to the dashboard URL for a signed-in owner. Every action is audit-logged before it is taken; an action that cannot be recorded is not taken (the edge-held path in `server.ts`).

## Console edge Worker routes

`pm-stack/console/edge/src/worker.ts`, `entry.ts`, `edge.ts`, and `direct.ts` serve the same SPA and API at `pm.security.cab` when the laptop is away, holding actions until the host returns. In `edge.ts`, external edge-specific routes beyond the standard console SPA/API surface are `POST /console/edge/sync`, `POST /console/edge/enroll`, `/decisions` and `/decisions/*` forwarding when `decisionEvents` is bound, and redirects from `/` (`302`) and `/console` (`308`) to `/console/`. Internal Worker-to-Durable-Object routes under `/internal/*` are `GET /internal/routes`, `/internal/key`, `/internal/hold`, `/internal/relayed`, `/internal/route`, `/internal/deploy-route-flip`, `/internal/route-read-failure`, `/internal/route-hosted-success`, `/internal/worker-checks`, and `/internal/queue-transport-probe`.

## Other first-party HTTP surfaces

- **Projector** (port 7801): `GET /health` (alias `GET /api/health`), webhook intake `POST /github/webhook` (HMAC, delivery-GUID dedupe), link registry `GET`, `POST`, and `DELETE /links`, reads `GET /items`, `GET /comments`, `GET /subjects/&lt;subject&gt;`, the hot-events reads `GET /hot` and `GET /hot/checkpoints` with the checkpoint write `POST /hot/checkpoints`, and `POST /reconcile`. The queue view (`src/queue-view.ts`, `src/queue-view-html.ts`) is not an HTTP route: it is rendered by the `queue-view` CLI subcommand (`src/cli.ts`) from a tasks file.
- **Dispatch** (port 4879, public as `dispatch.security.cab`): `GET /health` (alias `GET /api/health`), `POST /v1/sessions` (launch now), `POST /v1/tasks` (the enqueue endpoint), `POST /v1/agent-wake`, and the status reads `GET /v1/sessions/<id>` and `GET /v1/tasks/<id>`. Dispatch is API-only by its README; no web UI exists in `dispatch/src/`.
- **OpenCode claimant page**: `pm-stack/opencode-claimant/index.html` is a static status page titled `OpenCode Lane Claimant/Executor - Slice 1 Complete` summarizing the Slice 1 OpenCode lane claimant/executor setup.
- **Decision-events Worker**: `POST /events` (alias `/webhook`), `GET /sets`, `GET /sets/&lt;setId&gt;/events`, `GET /sets/&lt;setId&gt;/state`, `GET /sets/&lt;setId&gt;/stream`, `GET /sets/&lt;setId&gt;/definitions`, `PUT /sets/&lt;setId&gt;/definitions`, `POST /sets/&lt;setId&gt;/answers`, `GET /health` — shared-secret authentication, fail-closed with no secret. See [The workers](workers.md).

Sources: PM-SURVEY website census (`pm-stack/aggregator/src/server.ts`, `pm-stack/aggregator/src/pages.ts`, `pm-stack/console/src/server.ts`), survey files `website-pages.md`, `apps.md`, `push.md`, and `disagreements.md` (D4, D7, D9), census date 2026-11-23.
