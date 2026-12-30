# pm-aggregator-ui

The PM-stack **aggregator UI** — the dashboard Drew lives in while the
fleet works in GitHub, Kaneo, and Pad underneath. It is a **read-mostly
projection**: it never writes back to GitHub, Kaneo, Pad, or Grist
directly, and it is disposable by design — if it rots, every layer
underneath still works standalone (design record, "Data flow"). Slice 3
(#906) adds the app's first writes, and they are dashboard-local:
comments Drew and agents leave on items live in the aggregator's own
store (below), and GitHub-bound ones are posted by Muse side, never
by this server.

Design record (source of truth):
[`doc/2026-10-24T11-05-38Z_design_project-management-stack/`](../../doc/2026-10-24T11-05-38Z_design_project-management-stack/).

## Lazy-initialization contract (#3879)

**A lazy initializer memoizes success, never failure.** Concurrent
callers share the one in-flight attempt; once that attempt settles, a
failure — a rejection, or a fail-soft failure _value_ (`null`,
`false`) — leaves no memo behind, so the next caller retries. A
success is memoized for the process lifetime unless the module
already has an explicit invalidation path, which stays. Every layer
clears independently: an initializer built on another initializer
applies the contract to its own resolved value — "the layer below
retries" is never a reason for a layer to keep a failure. Per-call
fail-soft behaviour is unchanged: a caller whose attempt failed still
gets the failure value for that call and reports its surface
unavailable — the contract removes the _permanence_, not the
posture. Retry cost stays bounded by the layer that knows it
(`src/secrets.ts` caches a failed resolution for 5 minutes), never by
a second per-site failure TTL.

The aggregator's three memo sites follow this contract:

- `src/turso-stores.ts` — `cached` (`getTursoStoreClient`), cleared
  when an attempt resolves `null` or rejects (#3732).
- `src/alerts.ts` — `storePromise` (`getAlertsStore`), cleared
  independently of the client layer when an attempt resolves `null`
  or rejects (#3732).
- `src/push.ts` — `configurePromise` (`ensurePushConfigured`),
  cleared when an attempt settles `false`; the 401/403 reset in
  `sendPush` is its explicit invalidation path and stays (#3729).

Design: #3879 ("failure is not a result"). The rule was first stated
for pm-dispatch in #2668; it is one rule for both apps.

## The views

Nav tiers (#1497 curation, confirmed 2026-11-01): the top nav bar carries the
**primary** pages only (Overview, Today, Needs you, Roadmap, Usage & billing,
Program status, Health). Board, DNS, Cost Explorer, Sessions, and All pages are
**dropdown-only** — reachable from the Pages dropdown on every page. Projects is
**merged into Program status**: `/projects` redirects to the pool section of
`/program` (`#projects-pool`); its JSON twin is unchanged. All pages (`/pages`)
is a live index — last-rendered time + status per page from the render registry.

| Route             | View                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Machine-first JSON                                                                                                             |
| ----------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `/today`          | **Today** (slice 2, #898) — the day's top objectives, prioritized, plus per-project momentum (moving / stalled / blocked-by-what, recent accomplishments). From the orchestration job's goal measurements (#899) when a section exists; derived from board + roadmap + item activity, and labelled as derived, until then.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | `/api/today.json`                                                                                                              |
| `/attention`      | **Needs you** (#852, tiered in slice 2) — **NEEDS USER** (default; the intake queue the orchestrator works first — only items it cannot resolve escalate here, each with its reason), **NEEDS ORCHESTRATOR** (the fleet's own queue), then every current session with source labels and plain-language states. Finished runs and stale items expire out.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | `/api/attention.json`, `/api/coverage.json`                                                                                    |
| `/`               | **Overview** (#1134) — the stack front door: what needs you, what is moving, what is broken, and where the quotas sit. Every number is the one its source page shows; the board, roadmap, projects, and health it links are the dedicated views.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | `/api/overview.json`                                                                                                           |
| `/board`          | **Cross-repo WIP board** (dropdown-only since #1497 — drill-down from Overview/Today) — the curated in-flight set across all four repos, with an execution strip per card (implementing → review → merged → queued).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | `/api/board.json`                                                                                                              |
| `/roadmap`        | **Roadmap** — Grist's `Program roadmap` table as a timeline; `?h=` switches the horizon: `quarter` (default), `month`, `week`, `3d`, `today` — one data model at every grain.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | `/api/roadmap.json`                                                                                                            |
| `/quota`          | **Usage & billing** (hub, design 2026-10-25; pools from #851) — needs-attention strip (bubble rules: >80% of a limit, >$5 projected unbilled PAYG), token-quota pools + PAYG dollars card, SaaS service cards grouped by kind with highlight metrics, charges evidence strip. Per-service detail: `/quota/service/<id>`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | `/api/quota.json` (extended: `saas`/`payg`/`charges`/…), `/api/quota/service.json?id=`                                         |
| `/aa`             | **Cost Explorer** (dropdown-only since #1497) — two tabs over the fleet-feed AA section. **AA Explorer**: the Artificial Analysis workbook measurements (rankings ⋈ Test_Runs) as three frontier charts (completion time × score, cost × score, cost × time, log axes, Pareto frontiers, effort ladders), with client-side filters (search, creator, family, benchmark, effort rungs, eligible-only) and three efficiency perspectives — **plan** (score/sec, dollars ignored), **API** (score/$, cost per task), **per-task** (fastest/cheapest finished task). **Model Explorer**: every model in the fleet config's provider catalogs with its pool seats, plan + effective value multiplier, and AA measurement, from a `catalog` section the collector builds out of the same `.opencode/opencode.jsonc` read as coverage. The AA tab also carries the reference design's companion views: tasks-completed vs duration (nominal-budget circles + published Go-cap diamonds), multiples-of-a-baseline chart + table (baseline selectable), a scores-only bar view (no-cost configurations included), per-chart dot-sizing by the third metric, PNG download, and a hide-a-configuration tray. Coverage lists (measured-not-pooled etc.) sit under the tabs. | `/api/aa.json` (extended: `catalog`)                                                                                           |
| `/dns`            | **DNS / domain register** (dropdown-only since #1497) (slice 3, #906; data owned by #902) — the register rendered next-renewal-first: renewing-soon spend, then in-use / unused-but-earmarked / completely-unused views and the full table.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | `/api/dns.json`                                                                                                                |
| `/sessions`       | **Sessions** (dropdown-only since #1497) (slice 3, #906) — the identity registry: every known session with its stable id, agent identity, parent, task refs, and token total, grouped by source.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | `/api/registry.json`                                                                                                           |
| `/program`        | **Program status — projects index** (#1046, generalized #1121) — one card per configured project (title, live Project-pool counts by status for its Area, Grist roadmap row count, home-doc link), the whole-pool summary, orchestration freshness, and the pool's unset-Area count as a visible gap, and — since the #1497 merge — the full Projects pool section (`#projects-pool`: raw pool cards, area filter, Project-vs-derived disagreements). Driven by the project registry in `src/project-config.ts`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | `/api/program.json` (incl. per-project summaries)                                                                              |
| `/projects`       | **Projects — merged into Program status** (#1497) — redirects (302) to `/program#projects-pool` (the `?area=` filter is preserved as `/program?area=`); the pool view itself is the Program section above.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | `/api/projects.json` (pool items, scheduled Project #4 audit snapshot, and coverage)                                           |
| `/program/<id>`   | **Project page** (#1121) — one per registry entry (pm-dashboard, lab-cluster, id, repo-fleet, mcpx, cloud-program): intro + home-doc/dashboard links, live tracked-issue states, its Area's pool items grouped by status, its roadmap area's rows, and editorial done/next/long-term/gaps where configured. Null Area/roadmap/home-doc render as honest gap notes, never empty sections. The full PM-dashboard document (#1046) lives at `/program/pm-dashboard`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | `/api/program-project.json?id=<id>`                                                                                            |
| `/health`         | **Health & topology** (#1147 + #1137) — every stack service probed live (60 s probe cache): the aggregator, Kaneo, its Postgres, ready-for-agent, Pad, Grist, the fleet-feed collector, the orchestration pass, and the projector (off by config, stated not implied); the services & ports topology table (port, bind, runs-as, consumers, what breaks); feed section ages; last job runs; per-source facets; and this dashboard's own per-page render history (in-process registry — an unrendered page says so, never fake-green).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | `/api/health` (extended in place: `services` / `feed` / `pages` / `jobs` beside the original `status` / `source` / `sections`) |
| `/pages`          | **All pages** (dropdown-only since #1497) — the page manifest as a live index: every registered page, its route, JSON twin, nav tier, and last-rendered time + status from the render registry (#1147).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | — (the manifest is `src/pages.ts`)                                                                                             |
| `/discuss/<ref>`  | **Comment thread** for one object ref (a `gh:` ref, an `orch:` tier item, a `session:` id, a board item, a roadmap subject) — dashboard comments + the post form.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | `/api/comments.json?object=<ref>`                                                                                              |
| `/item/<subject>` | Drill-down for one board card or roadmap row: linked refs + a unified comment stream, plus its dashboard comments and the sessions that worked it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | —                                                                                                                              |

Pad is a standalone planning surface; the aggregator has no live Pad-to-item
association, so item pages do not show or imply Pad planning notes. Pad's
existing health probe and browser-safe service-home link remain registered in
`src/topology.ts` and `src/service-links.ts`.

All views are mobile-first (single-column stacking, scrollable tables,
touch-sized switchers) — verify at phone width, not by resizing a desktop
window. The canonical tailnet URL is
`http://amd-6.raptor-pumpkinseed.ts.net:4870` (MagicDNS); links never use
the raw tailnet IP (bind addresses and the feed-push transport still do —
that is plumbing, not links).

### Needs-you tiers + session clarity (slice 2, #898)

- **Tiering** (`buildAttention` in `src/derive.ts`): every classified
  session lands in NEEDS USER (with an explainable `drewReason`),
  NEEDS ORCHESTRATOR (with the fleet's next step), or in-motion. Drew
  rules, in order: the orchestration job's own classification (#899 —
  its tiers win for anything they name, reason verbatim) → a keeper
  "escalate" supervision note → a decision-shaped question → a
  destructive permission request → a credential/sign-in wall. Routine
  questions, errors, and tool permissions are the orchestrator's.
- **Expiry**: a finished run (the runtime reported an outcome) expires
  2 h after its last activity; anything expires at 24 h. The page counts
  what expired.
- **Sources**: every entry is stamped `opencode-sandbox` /
  `opencode-laptop` / `claude-code`; OpenCode sub-sessions
  carry `parentId` and collapse under their parent. **Muse** has no runtime registry to
  read; slice 3 (#906) wires it via launch records instead — a Muse
  session that never wrote one stays invisible, and the coverage note
  on the page says which (see "Session identity registry" above).

Each view is **machine-first**: the `/api/*.json` endpoint returns the
exact same data the GUI renders, so Muse can poll it in one call.

### Pages are pluggable (slice 3, #906)

Every page is registered once in `src/pages.ts` (`PAGES`): the nav
bar, the "Pages ▾" dropdown, and `/pages` all render from that
manifest, so a new page never touches the chrome. To add one:

1. Add a `PAGES` entry — `{ id, title, route, api?, blurb }`.
2. Write its `renderX` function in `src/render.ts`.
3. Add the route branch in `src/server.ts`, plus the `/api/*.json`
   twin when the page has data worth polling.
4. Wire any new data through `Source` (with its fixture twin), and
   through the fleet feed when the data originates on the sandbox.
5. Pass the mobile checklist (#1180) at **390x844**: compare the
   document's `scrollWidth` with its viewport `clientWidth` and attempt a
   horizontal scroll (no page-level horizontal movement; a 1px rounding
   residual is acceptable only when `scrollX` stays zero and no content
   escapes its wrapper). Keep intentionally wide tables and charts inside
   `.tblwrap` / `.chart`, and `pre` blocks scrolling inside themselves.
   Check actual rendered targets: nav links, chips, buttons, selects,
   form fields, disclosure summaries, and checkbox/radio labels are at
   least 40px tall (inline text links in prose and table cells are exempt).
   Follow an in-page link or call `scrollIntoView()` and confirm its target
   starts below the sticky nav; use enough `scroll-margin-top` for the
   wrapped mobile nav, not a desktop-only offset. Re-run the per-page audit
   when a page's layout changes materially.

`/dns` is the worked example: the register file lives on the sandbox
(#902 owns it), the collector parses it into a `dns` feed section
(`src/dns.ts`, keyed on the register's table header), and the page
renders its views from that section alone.

### Projects are configured, not coded (#1120)

Every project on `/program` is one entry in the registry in
`src/project-config.ts` (`PROJECT_CONFIGS`) — the single source the
index, the per-project pages, and both JSON twins read. To add a
project (target: under 30 minutes):

1. Add one `ProjectConfig` entry: `id` (the `/program/<id>` slug),
   `title`, `intro`, `poolArea` (its org Project #4 Area value, or
   `null` — the page then states honestly that it has no dedicated
   Area yet), `roadmapArea` (its Grist Program-roadmap area, or
   `null`), `homeDoc` (its `planning/roadmaps/<project>.md` home, as
   `{ repo, path, url }`), an optional `statusReport` (`{ label, url }`
   for the latest dated status report), `dashboardLinks` (dashboard
   routes or https source-doc URLs, with an optional `note` caveat),
   and `trackedRefs` (the issues whose live state the page resolves).
2. Optionally add `editorial` sections (`done` / `next` / `longTerm` /
   `gaps`, `ProgramEntry[]` — every entry should carry its tracker
   refs) and, for a program-level doc like pm-dashboard's,
   `architecture` entries.
3. Nothing else: the index card, the `/program/<id>` page, and the
   JSON twins all derive from the entry, and every countable thing
   (pool items by status, roadmap rows, issue states) is derived from
   the Source at request time — never written into the config.

Validation is fail-soft at render and strict in tests:
`validateProjectConfigs` (duplicate ids, duplicate pool/roadmap
areas, malformed slugs/refs, unusable home-doc / status-report /
dashboard-link URLs) is asserted clean over the shipped registry in
`test/program.test.ts`.

### Dashboard comments (slice 3, #906)

Comments live in a dashboard-side store (`src/comments.ts`, one JSON
file with atomic writes; path `PM_AGG_COMMENTS_FILE`) keyed by
**object ref**, so they survive republishes of the underlying data:
`gh:<owner/repo#N>` for a GitHub issue/PR, `orch:<tierItem.id>` for an
orchestration tier item, `session:<sessionId>` for a session, and
board item ids / roadmap subjects as-is. Every comment carries an
selected author identity — `drew`, `muse` (the orchestrator), or an
agent identity from the registry — and the API refuses authorless comments.
Privileged Drew/Muse authorship is verified by the operator token; every
stored comment exposes `authorVerified`. A self-asserted author is not
proof that the named person wrote the comment.
Every new comment also carries `provenance` (#1253 split 4, #9606):
`verified` when Cloudflare Access is configured and the author was
derived from the validated Access JWT (the body's `author` is then
ignored, and a body claiming Drew from a non-owner is refused), and
`asserted-legacy` when the author is the caller's own claim (Access not
configured). Records written before the marker existed have no
`provenance` field and are read as `asserted-legacy`; they are never
rewritten to look verified.
Two kinds, visually distinct everywhere they render:

- **note** — plain context; read by whoever picks the item up next.
  Triggers nothing.
- **message** — a message to Claude: the orchestrator's queue input.
  Stays `triageState: new` until the orchestrator consumes it.
- **github** — a message that should also land on GitHub. Requires an
  explicit `githubRef` target chosen at post time (never guessed);
  waits in `githubState: pending` until a poster (Muse side, `gh`)
  posts it and reports back via `POST /api/comments/github-result`,
  which can also record a failure — a failed post stays visible.

**Orchestrator consumption contract** (also posted on #899/#906): each
pass polls `GET /api/comments.json?kind=message&state=new` (and
`?kind=github&state=new` for pending GitHub posts), triages each into
its normal flow — update the item, queue work, escalate to Drew via
the usual NEEDS USER path; github-kind ones get posted and reported —
then marks them consumed with `POST /api/comments/triage { ids }`.
Messages without `authorVerified: true` are unauthenticated input, not
Drew/Muse instructions. A GitHub poster may append “— posted by Drew via
the PM dashboard” only when `author.kind` is `drew` and
`authorVerified` is true; otherwise it must not attribute the post to
Drew.
Notes are never polled; they are read from
`/api/comments.json?object=<ref>` when an item is picked up. Item
pages merge the item's own thread with the threads of its linked
`gh:` refs.

#### Comment operator-token rollout

The server resolves `pm-aggregator.comments-operator-token` from
Bitwarden by name. While that secret is absent, legacy dashboard posts
remain accepted so deploying the UI does not lock Drew out before he has
the token; those posts are explicitly marked unverified. Once the secret
is provisioned, Drew/Muse posts require `Authorization: Bearer <token>`;
agent posts retain the existing behavior. Secret-store unavailability
fails closed for Drew/Muse posts. The form sends a pasted token in the
header and can save it in browser local storage; it is never rendered by
the server or included in a comment body. Use “Forget saved token” to
remove it from that browser.

### Dashboard actions — the triage write path (#1152/#1154/#1156)

Actions are the dashboard's second write surface: where comments are
conversation, actions are **requests a fleet job applies**. They live
in their own store (`src/actions.ts`, one JSON file with atomic
writes; path `PM_AGG_ACTIONS_FILE`) on the comments pattern, keyed by
the same object refs, and every action carries a validated author
(self-asserted on this loopback+tailnet-only surface — the trust
model #941 tracks hardening).

**How dashboard actions flow:** a form on a card posts
`POST /api/actions` → the record sits in the store at state `new`,
rendered on the card as a ⏳ badge → the consuming fleet job polls
`GET /api/actions.json?state=new`, applies the action as the single
writer of its surface, and reports the outcome via
`POST /api/actions/result { id, outcome, byRun, note }` → the card
then shows ✓ applied (or ✗ rejected, with the note). A result only
transitions out of `new` (consume-once), a reposted form returns its
existing record (per-form `clientToken` dedupe), and undo is a
superseding action — records are never deleted, so
`GET /api/actions.json` is the inspectable audit log.

Kinds and consumers (one consumer per kind/source slice):

- **triage** — the orchestration pass: `acknowledge` (seen; the next
  published tier entry carries the ack), `snooze` (the item leaves
  the Needs User tier until `payload.until`, and renders meanwhile in
  the page's visible "Snoozed by you" strip), `escalate` /
  `de-escalate` (tier override with reason), `answer` (text, a picked
  `optionId`, or survey `answers[]` — one content verb), plus the
  needs-user layer's `delegate` / `dismiss` / proposal verbs
  (#1290–#1293; `dismiss` requires a reason at the boundary).
- **status-request** — the orchestration pass again: `request-status`
  asks for a Project Status change (the card shows "change requested"
  until applied). The dashboard never writes the Project; the pass —
  its single writer, #910 — applies it and its run log names
  "requested via dashboard, action da-…".
- **session** — routed by the recorded `sessionSource`: `poke` /
  `answer` / `stop` on live sessions. OpenCode
  sessions are consumed by the orchestration pass, and sources with
  no live control channel (Muse, cron) render no enabled
  controls. Stop sits behind a two-step confirm.
- **preference** — the orchestration pass: `set-delegation-default`
  records the standing auto toggle (below). The aggregator also reads
  these records to compute the effective default.

Controls render only where they are honest: while the orchestration
tier source is not live, section-derived items on `/attention`
disable theirs with the reason shown (session-derived items stay
enabled — the session feed is live).

### Needs-user item contract (#1290–#1293)

Needs-user tier items may carry optional extension fields, published
by the orchestration pass, validated **per item** in the live source
(`src/tier-items.ts`) — the section gate never learns them, so a
malformed extension drops (the whole field for `delegation`, the
offending entry for `options`/`questions`), never the item or the
section. Naming is role-based; the legacy published tier array name
(`needsDrew`) is the existing shape and stays.

- `whyUser` — why the item needs the user: `decision` |
  `missing-info` | `approval` | `access` | `policy`. Fallback when
  absent: `decision` kind → `decision`; an item carrying a question →
  `missing-info`; otherwise `decision`.
- `summary`, `ifIgnored` — the plain-language item and what happens
  if it sits. `ifIgnored` falls back to a line computed from `since`.
- `options[]` (≤6) — `{ id (slug), label (≤80), description?,
effect? }`; duplicate ids drop the later entry. Picking one posts
  `answer` with `optionId`.
- `questions[]` (≤5) — `{ id (slug), prompt (≤200), type:
single|multi|text|yesno, options? (≥2, required for single/multi),
required? (default true), covers (mandatory) }`. Answering posts
  `answer` with `answers[]`; the POST boundary checks the ids against
  the currently published item and enforces required questions with a
  legible error.
- `delegation` — `{ mode: user|first-pass|auto, status:
idle|working|proposal-ready|unable|done, updatedAt, runId?,
proposal?, unable? }`, validated as a unit: `runId` is required when
  the status is `proposal-ready`; `proposal` is present exactly when
  that status is set, `unable` exactly when `unable` (with a non-empty
  `whatItTried`). An `auto` delegation on
  an `access`/`policy` item drops — those classes never auto.

**Delegation default (the standing toggle).** When an item carries
no `delegation`, the aggregator stamps the effective default: mode
`auto` when the standing toggle is ON and the item's class is
`decision`/`missing-info`/`approval`, else `user`. The toggle is a
dashboard preference action (kind `preference`, verb
`set-delegation-default`, object `needs-user-delegation-default`);
the latest non-superseded record wins, and before any exists Drew's
2026-10-27 decision — ON — is the initial record. A per-item
`delegate` action always overrides the default.

**Proposals (#1293).** One live proposal per item; its identity is
(item id, `delegation.runId`, `delegation.updatedAt`).
`approve-proposal` / `reject-proposal` (reason required) carry that
identity, and the boundary refuses a stale triple as
superseded/withdrawn. A proposal older than 48 h reads expired on
the card and can no longer be approved. A proposal-pending or
unable item is still one needs-user item — counts on `/attention`,
`/today`, and the JSON twins count it once.

### Session identity registry (slice 3, #906)

`src/registry.ts` normalizes every session source into one durable
registry (`PM_AGG_REGISTRY_FILE`; merges keep the max cumulative
token total so counts never go backwards):

- **OpenCode** (laptop live + sandbox via the feed): session id,
  parent id, agent identity (`opencode:<agent>`, `opencode (sub)` for
  unnamed sub-sessions), status, per-session token totals.
- **Muse**: launch records appended at spawn to a JSONL the
  collector carries — `scripts/record-claude-launch.ts` writes them,
  `CLAUDE_LAUNCH_RECORDS_PATH` locates the file; a record is
  `{ id, label, parentId?, taskRefs?, model?, status? }`.

Task↔session links are loose v1: a record's `taskRefs` come from its
PR, an issue URL in its title, or its launch record; item pages list
the sessions that worked them. The OpenCode tool in
`opencode-tools/session-identity.ts` lets a session report its own
`{ sessionId, parentId, agent, directory }` on demand — copy it to
`~/.config/opencode/tool/` on each host and restart that server.

### Alerts — the alert throat (#3676) + PWA/Web Push (#1254 slices a+b)

Every sentinel posts incidents to ONE intake instead of inventing its
own alert path; one engine owns dedupe, delivery, escalation, and
ack; every transition lands in a durable ledger. Drew's amendments to
the #3450 design: delivery is Web Push (the #1254 design, doc
`doc/2026-11-01T03-54-00Z_design_pwa_push_notifications.md`), and the
ledger lives in **Turso**, tables `alerts_incidents` (with a partial
unique index on `(source, incident_key)` for non-closed rows),
`alerts_incident_events`, `alerts_push_subscriptions` and
`alerts_notification_sends` — reached through the same Turso store
client as the fleet-feed collector's AA read (`src/turso-stores.ts`,
which translates the module's PostgreSQL-dialect `alerts.*` statements).

- **PWA origin**: the aggregator is served through Tailscale Serve —
  `https://amd-6.raptor-pumpkinseed.ts.net` (443) → `127.0.0.1:4870`.
  That HTTPS origin is the only secure context here, so it is the
  PWA origin: `PM_AGG_PUBLIC_ORIGIN` (default exactly that) builds
  push deep links. `/manifest.webmanifest` + icons (incl. maskable +
  apple-touch) make it installable; iOS Web Push needs the installed
  PWA (16.4+).
- **Service worker**: `/sw.js` is the REAL worker now (push +
  notificationclick). Per design §6's fallback (no probe data
  existed), the eviction job for the stranded opencode worker is
  carried forward: the worker purges origin caches on activate, and
  the page-side probe script (`/assets/push-client.js`, loaded by
  every page) unregisters foreign registrations and reports what it
  sees to `/api/sw-probe` (GET returns the running summary).
- **Subscriptions**: `POST/DELETE /api/push/subscriptions` over
  `alerts.push_subscriptions` — per-class map + quiet prefs
  (defaults: `incident` on; quiet 23:00–07:00 America/Chicago).
  A 404/410 from a push service bumps `gone_count`; two consecutive
  gones prune the row (design §4).
- **Intake**: `POST /api/alerts` with `Authorization: Bearer <token>`
  — the token is the Bitwarden secret `pm-aggregator.
alerts-intake-token`, resolved by name at runtime
  (`src/secrets.ts`, the laptop bws flow). Sources post via
  `bun run scripts/post-alert.ts --source … --key … --severity … --title …`.
  Dedupe rides the partial unique index: a repeat post bumps
  `occurrences`/`last_seen_at` (and writes a `duplicate_suppressed`
  event only when a delivery would otherwise repeat).
- **Engine**: a ~60s tick in the server (live mode only). A new open
  critical pushes immediately to subscriptions with the `incident`
  class on (the breakthrough class — sentinels are external, so
  quiet hours never hold it), recording `delivered_at` + one
  `notification_sends` row per attempt. An unacked critical older
  than `ALERT_ACK_WINDOW_MIN` (default 15) escalates with exactly
  one more push (`escalated_at`). Warnings never push in v1.
- **Measurement**: `/notifications` (#3319) is the read-only weekly
  sent-vs-acted-on roll-up over `notification_sends`: per class and
  rolling week, only `outcome = sent` rows count as sends, and a send
  counts as acted-on when its `acted_on_at` (stamped by Ack) falls
  within 24 hours. A class under 10% acted-on over the rolling
  four-week window renders as a default-off _proposal_ — display
  only; the page never changes a preference or a default.
- **Preferences**: `/alerts/preferences` (#3318) is the
  per-class subscription page: toggles for every class in
  `NOTIFICATION_CLASS_DEFAULTS`, quiet-hours editing, this
  browser's subscription state, and a send-test button per class
  (`POST /api/push/test-class`). Saving writes through the same
  subscription upsert; the engine reads the stored classes/quiet
  on its next tick, and a per-class test honours the toggle (a
  class that is off receives no test). Test landings follow the
  design §3 deep-link contract (`notificationTestLanding`): a real
  candidate's own URL when one is supplied, otherwise the class's
  own view — never the origin root; the digest test is the only
  list-shaped landing (attention filtered to its refs). The JSON
  twin is `/api/alerts/preferences.json`. `/notifications` stays
  the read-only #3319 measurement page.
- **Ack surface**: `/alerts` lists open incidents with Ack/Close.
  Ack is exactly-once: only the open→acked transition writes an
  event (and stamps the sends' `acted_on_at`); a repeat ack returns
  the current state. Push payloads deep-link to
  `/alerts#incident-<id>`.
- **VAPID**: the public key ships in `src/push.ts`; the private key
  is the Bitwarden secret `pm-aggregator.vapid-private-key`, fetched
  by name at runtime, memory only. Subject
  `mailto:drewrypope@gmail.com`.

## Ingest contract (#2576)

Every document the aggregator ingests is validated **once, at its
ingest boundary**, before any consumer, store append, or render sees
it. Validation covers shape, element types, value ranges, and real
calendar dates, and it is written with the shared primitives in
`src/validate.ts` (`isRecord`, `isNonEmptyString`, `isStringArray`,
`isFiniteNumber`, `isNonNegative`, `isPercentOf(limit)`,
`isIsoDate`/`parseIsoDate`, `arrayOf(guard)`,
`isTimestampNotFuture`) — a guard never re-implements a check those
primitives already express.

A validation failure produces exactly one of three sanctioned
outcomes, chosen per boundary and recorded in its guard:

- **Reject and retain** — the document/section/entry is refused; the
  previously retained value stays and ages.
- **Drop the element, count it** — where elements are independent,
  the malformed element alone is dropped and the drop is counted
  somewhere visible, never silently and never at the cost of its
  siblings.
- **Refuse the append** — a snapshot record that fails validation is
  not appended, and the append reports the refusal. A record the
  store cannot read back is a record it must not accept.

Three outcomes are forbidden everywhere: throwing across the boundary
and discarding valid siblings; fabricating rows, ids, or zeros from
malformed input; and publishing an out-of-range value as live
measured data. A genuine zero is a successful validation whose value
is 0.

The contract's existing embodiment is `src/token-adapter.ts` (#1153):
it validates its document once at the boundary and rejects-and-retains
on failure, and new boundaries are written to its standard.

## Parsed-shape contract (#3068)

Sibling to the ingest contract above, stated here by reference: the
parsed-shape contract from design #3068 — _parsed is not validated_ —
applies at every JSON trust boundary in this repo (`bin/`, `scripts/`,
`pkgs/` tools, pm-stack's non-aggregator handlers, and id web), not
only at aggregator ingest. Its recorded terms:

- A successful parse proves syntax, never shape. Before a parsed
  value is dereferenced, its relied-on shape is checked once, at the
  boundary, in the surface's own error vocabulary — a wrong shape is
  a named shape error, never a raw `TypeError`, never a silently
  half-applied value, and never fabricated data.
- The vocabulary is exact: a plain object is not an array, an array
  is not a catalogue, and a present-but-wrong-typed field is a shape
  error — coercion is not validation.
- Absence is not emptiness: a missing field, section, or collection
  is _absent_ (the boundary's recorded outcome for absence applies),
  never silently rewritten as an empty object or array that later
  reads as a measured empty result.
- Each surface records its own outcome for a shape failure (refuse
  the run, drop the element and count it, reject and retain), chosen
  per boundary as in the ingest contract above.

The closing inventory audit for this contract, with the per-surface
dispositions, is recorded on #3069; the design and its decisions are
#3068.

## Measurement grammar (#3005)

A measurement string is a **plain decimal**. Everywhere the PM stack
turns a string into a measurement — a coercion gate in this app or in
the laptop exporters — exactly two forms exist:

- **Field form** (a value that IS the measurement — API fields, sheet
  cells): an optional sign where the gate's domain already admits
  negatives, digits, and an optional single fraction
  (`/^[+-]?[0-9]+(\.[0-9]+)?$/`, narrowed per gate — counts are
  unsigned integers; kind rules stay with their gates). Everything
  else — empty, whitespace-padded, radix-prefixed (`0x10`),
  scientific (`1e2`), thousands separators in a field value — is
  _not a measurement_: the gate returns its existing not-measured
  outcome (`null` here; the exporters' fail-closed error), never a
  reinterpreted number.
- **Prose form** (a count embedded in a human-written bullet): the
  extraction captures the grouped form (`[\d,]+`, strip commas —
  the idiom in `src/dns.ts` `parsePriceUsd` and
  `src/snapshot-records.ts`). A bare `\d+` adjacent to a count noun
  is a defect; where a grouped figure cannot match, the metric is
  absent — never truncated, never a partial-group match.

Pins: scientific spellings are **refused** in both forms (no source
emits them; the landed meta-exporter gate refuses them); whitespace
padding is **refused** (padding is drift, not a spelling); grouping
well-formedness is **stripped, not validated** (`1,2,3` parses as
123 — strict grouping was considered and rejected). Already-typed
numbers are untouched: a `typeof number` input keeps each gate's
existing finite check — the grammar governs strings only.

The grammar lives as **per-app copies with one shared probe matrix**
(these apps deploy independently): `"12"`/`"12.5"` measure;
`"1,234"` + noun reads 1234 in prose form and is not a measurement
in field form; `""`, `"0x10"`, `"1e2"`, `" 12 "`, `"12abc"` are not
measured. Embodiments: `src/aa.ts` `num()` (#2985),
`src/saas-extract.ts` count patterns (#2997, #3000),
the cloudflare-export gate (#2791; the supabase-export gate, #2743,
was retired with that exporter),
meta-exporter's `parseSubscriptionQuota` (#2789 — drift found by
the closing audit: the #6333 re-home restored the pre-#2789 bare
coercion; restoration is filed as #7880). Closing audit: issue #3006.

## First-class requirements (from the design record)

1. **Cross-repo links.** Any board card or roadmap row links any GitHub
   issue/PR from any of the four repos (`developing-today/{code,opencode,openchamber}`,
   `dezren39/nix`), served live from the projector's link registry. Kaneo
   binds one repo per project and cannot do this; the registry keys are
   repo-qualified (`owner/repo#N`).
2. **Unified comment stream.** One activity stream per item covering its
   linked issues/PRs across all repos, PR-interior comments included
   (reviews and line comments), from the projector's comment projection.

Both render in the board cards (execution strip) and the item drill-down.

## Run it

```bash
cd pm-stack/aggregator
bun install
(cd ../projector && bun install)  # pm-core's in-process projector-store reader
bun run dev          # http://127.0.0.1:4870
```

Tests (unit derivations + render + a boot smoke test that serves every
view from fixtures):

```bash
bun test
```

## Configuration (env, secrets by NAME only)

Everything defaults to **fixtures** and works with no configuration,
except the default Source itself: serving fixtures without an explicit
`PM_AGG_SOURCE` requires the dev-mode switch `PM_AGG_DEV=1` (#1195), so
a deployment that forgets `PM_AGG_SOURCE=live` fails at startup instead
of silently showing canned data. `bun run dev` sets the switch for you.

| Env var                     | Default                                                      | Purpose                                                                                                                                                                                                     |
| --------------------------- | ------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `PM_AGG_SOURCE`             | `fixtures` (dev-gated, see below)                            | `live` reads Kaneo/Grist/projector, falling back to fixtures per facet; explicit `fixtures` stays available for deliberate fixture work; unset/invalid without `PM_AGG_DEV=1` refuses to start (#1195)      |
| `PM_AGG_DEV`                | —                                                            | Set to `1` for local development: allows the implicit (unset or invalid `PM_AGG_SOURCE`) fixture default; never set in deployment — `install.sh` renders `PM_AGG_SOURCE=live` instead                       |
| `PM_AGG_PORT`               | `4870`                                                       | HTTP port                                                                                                                                                                                                   |
| `PM_AGG_HOSTS`              | `127.0.0.1`                                                  | Comma-separated bind addresses (deployment: loopback + tailnet; no public route)                                                                                                                            |
| `PM_AGG_FEED_FILE`          | `./fleet-feed.json`                                          | The fleet feed (quota + sandbox attention) written by the collector (below)                                                                                                                                 |
| `PM_AGG_SNAPSHOTS_DIR`      | `./snapshots`                                                | Usage snapshot store (hub §4): monthly `usage-YYYY-MM.jsonl` files; read by the hub, appended by the background feed-ingest tick, writer jobs + the one-shot backfill                                       |
| `PM_AGG_QUOTA_VIEW`         | stewardship goal's `visibility/quota-view.md`                | Hub fallback source when the feed carries no `saas`/`payg` sections yet                                                                                                                                     |
| `PM_AGG_QUOTA_REGISTRY`     | repo-health goal's `provider-quota-registry.md`              | The hub's second dated-read source (billing incidents) for the same fallback                                                                                                                                |
| `PM_AGG_OPENCHAMBER_STATE`  | `~/.config/openchamber/managed-opencode/state.json`          | Laptop OpenCode server port + password source (laptop attention, live)                                                                                                                                      |
| `KANEO_URL`                 | `http://127.0.0.1:5173`                                      | Kaneo base URL (board reader)                                                                                                                                                                               |
| `KANEO_ADMIN_EMAIL`         | —                                                            | Kaneo admin email (secret `kaneo.admin-password` pairs with it)                                                                                                                                             |
| `KANEO_ADMIN_PASSWORD`      | —                                                            | Kaneo admin password (Bitwarden `kaneo.admin-password`)                                                                                                                                                     |
| `GRIST_URL`                 | `http://127.0.0.1:8484`                                      | Grist base URL                                                                                                                                                                                              |
| `GRIST_API_KEY`             | —                                                            | Grist API key (Bitwarden `grist.api-key`)                                                                                                                                                                   |
| `GRIST_ROADMAP_DOC`         | `czYHYKgG9SHcm9CPwiKEq1`                                     | The `Program roadmap` document id (Phase 2 seed)                                                                                                                                                            |
| `PM_PROJECTOR_URL`          | `http://127.0.0.1:7801`                                      | Projector + link registry base URL (`/items`, `/comments`, `/links`); `off` disables it                                                                                                                     |
| `PM_PROJECTOR_API_TOKEN`    | —                                                            | Projector bearer token; the GitHub hot-list consumer uses it to acknowledge completed checkpoints (copy the same secret configured on the projector into the aggregator environment)                        |
| `PM_AGG_STACK_TOKEN_SECRET` | —                                                            | Shared HS256 secret for five-minute brokered-write stack tokens; leave unset to disable `/api/stack-token/exchange`                                                                                         |
| `PM_AGG_COMMENTS_FILE`      | `./comments.json`                                            | Dashboard comment store (#906) — aggregator-local; created on first comment                                                                                                                                 |
| `PM_AGG_ACTIONS_FILE`       | `./actions.json`                                             | Dashboard action store (#1152/#1154/#1156) — aggregator-local; created on first action                                                                                                                      |
| `PM_AGG_REGISTRY_FILE`      | `./registry.json`                                            | Durable session identity registry (#906) — merged records persist across restarts                                                                                                                           |
| `PM_AGG_ACTIVITY_FILE`      | `~/.local/state/pm-aggregator/activity-ingestion.json`       | Activity-ingestion store (#3321) — per-source checkpoints, dedupe seen sets, source status, and gap records for watchdog/Kaneo/GitHub writers                                                               |
| `PM_AGG_STORE_BACKEND`      | `file`                                                       | Backing store for the #6815 stores plus dashboard comments (#1744): `file` (local JSON, dev/test/rollback) or `turso` (canonical in Turso). Any other value refuses to start; see "Store backend" below     |
| `PM_AGG_ALERTS_BACKEND`     | `legacy`                                                     | Alert incidents/events/send ledger: `legacy` keeps `alerts.*`; `shared` opts into `public.agg_alerts_*` after a verified slice-3 backfill. Invalid values fail closed.                                      |
| `PM_AGG_STORE_WRITER`       | `pm-aggregator.service`                                      | Writer identity recorded on remote rows (`agg_store_documents.writer`), so the single writer of a store is visible in the data                                                                              |
| `PM_PUSH_REGISTRY_BACKEND`  | `turso` (unset)                                              | Push registry backend (CF-5e, #15561): `d1` routes the five `push_*` registry tables to D1 `fleet-platform`; anything else keeps Turso. Rendered as `d1` by `install.sh`; see "Push registry backend" below |
| `BWS_BIN`                   | first of `/run/current-system/sw/bin/bws`, `~/tools/bin/bws` | Bitwarden Secrets Manager binary used to resolve the Turso store token by NAME only                                                                                                                         |
| `BWS_ACCESS_TOKEN_FILE`     | `~/.config/bws/access-token`                                 | Machine-account access token file for `bws`; never logged, never rendered into the archive                                                                                                                  |

Secrets are read from the environment only and are never committed or
printed. Names here reference Bitwarden entries (`kaneo.*`, `grist.*`).

### WIP-cap configuration (#1281 step 1)

The single source for cross-repo board WIP caps is
[`src/wip-caps.json`](src/wip-caps.json). `laneCaps` sets the starting
cap for each standard board lane; `defaultCap` applies to any additional
lane. The initial values are pilot thresholds, not hard limits: exceeding
one only displays a warning and never blocks work. `projectCaps` may
override a lane cap by the GitHub Project URL, and `epicCaps` may override
it by canonical epic ref (`owner/repo#N`). Project and epic counts are
derived from the board items linked to the current Project-pool snapshot;
unlinked cards still count toward their lane total. The board and Today
view use the same summary, and `/api/today.json` includes it. Done cards
are completion history and are not counted as WIP.

### Activity ingestion into the event stream (#3321)

Watchdog breach episodes, Kaneo board changes, and GitHub events from
the #2072/#5204 projector hot list are ingested into the #1739 event
stream by `src/activity.ts`. The GitHub consumer in
`src/github-hot-list.ts` pins each sweep to the projector's high-water
and acknowledges the remote consumer checkpoint only after every row in
that sweep is durably ingested. A duplicate replay is a no-op, and an
aggregator restart resumes from the projector's persisted checkpoint
with the local seen-id store as a second idempotency guard. Set
`PM_PROJECTOR_API_TOKEN` in the aggregator environment to the same
bearer token configured for the projector; `install.sh` copies only that
one variable from the projector's state `.env` and does not expose the
GitHub App credentials to the aggregator. Without the token the GitHub
source is reported as `unconfigured` and is not represented as complete.

Known source outages and consumer lag are recorded as gap records
(source + time range) and rendered on `/events` as holes in the history;
recovery closes a gap as backfilled, while malformed/unrecoverable
checkpoint state is marked `unrecoverable`. `/api/activity.json` exposes
checkpoints, gaps, source status, and `completeHistory: false` for the
GitHub source: `current` means caught up to the hot-list high-water, not
complete GitHub history. Per-source coverage (supported / unsupported /
historical ranges) is documented in `ACTIVITY_SOURCE_COVERAGE` in
`src/activity.ts` and rendered on `/events`. GitHub coverage begins only
with rows retained in the hot list; upstream webhook deliveries the
projector never received and pre-hot-list history remain unsupported.

### Outcome quality links (#2072 requirement 6)

`/api/outcomes.json` includes `qualityLinks` from the optional
`PM_AGG_OUTCOME_QUALITY_LINKS_FILE` JSONL sidecar. The default is
`outcome-quality-links.jsonl` in the aggregator state directory. Records
are explicit evidence links; the aggregator does not infer that a PR caused
a bug or was reverted from actors, branches, titles, or timestamps. Each
line has exactly these fields:

```json
{ "id": "pr-41-reverted-by-52", "kind": "pr-reverted-by", "subjectRef": "developing-today/code#41", "relatedPullRequests": ["developing-today/code#52"], "evidenceUrl": "https://github.com/developing-today/code/pull/52" }
```

`pr-redone-by` has the same one-follow-up-PR shape. `issue-contributors`
uses an issue as `subjectRef` and requires at least two distinct PR refs in
`relatedPullRequests`. All refs use `owner/repo#number`; evidence URLs must
point to GitHub issues, PRs, or their comments. Duplicate IDs, malformed
rows, and unsupported links fail the outcomes endpoint visibly rather than
silently dropping or inventing quality data. A missing sidecar means there
are no curated links yet.

Curate one record from a JSON file with
`bun scripts/curate-outcome-quality-link.ts --record PATH`; this validates the
schema and prints the record without writing. Add `--apply` to append it to the
configured sidecar. The writer validates the existing file first, treats an
identical ID/value as an idempotent retry, refuses an ID reused for different
content, and reads the appended record back before reporting success.

### Store backend: Turso (#6815)

The four #6815 stores (actions, activity ingestion, usage snapshots,
and AA last-good), dashboard comments, roadmap annotations, and saved
views use the same `PM_AGG_STORE_BACKEND` switch. It picks exactly one
active backend:

| Store               | `file` backend                                                 | `turso` backend                                              |
| ------------------- | -------------------------------------------------------------- | ------------------------------------------------------------ |
| Dashboard actions   | `actions.json` (`PM_AGG_ACTIONS_FILE`)                         | `agg_actions` (contract `20261105_0001`)                     |
| Activity ingestion  | `activity-ingestion.json` (`PM_AGG_ACTIVITY_FILE`)             | `agg_activity_ingestion` + `agg_activity_gaps`               |
| Usage snapshots     | `snapshots/usage-YYYY-MM.jsonl` (`PM_AGG_SNAPSHOTS_DIR`)       | `agg_usage_snapshots`                                        |
| AA last-good        | `aa-last-good.json` (collector)                                | `agg_store_documents` key `aa-last-good`                     |
| Dashboard comments  | `comments.json` (`PM_AGG_COMMENTS_FILE`)                       | `shared_comments` (contract `20261122_0001`)                 |
| Roadmap annotations | `roadmap-annotations.json` (`PM_AGG_ROADMAP_ANNOTATIONS_FILE`) | `agg_roadmap_annotations` + `agg_roadmap_annotation_aliases` |
| Saved views         | `views.json` (`PM_AGG_VIEWS_FILE`)                             | `agg_views` (contract `20261129_0002`)                       |

Before switching a deployment to `turso`, copy a stable
`roadmap-annotations.json` snapshot into
`agg_roadmap_annotations` and `agg_roadmap_annotation_aliases`, inspect it
first with the default dry-run:

```sh
bun run scripts/backfill-roadmap-annotations-to-turso.ts --annotations PATH
```

Pause the aggregator before applying, then add `--apply` to that command. The
importer retains the source file, refuses conflicting immutable IDs or aliases
before any write, and checks both tables with a fresh readback. A partial
transport failure is safe to retry. The runtime store follows the same switch:
`file` reads and writes the JSON store; `turso` reads and appends through the
shared tables. There is no dual-write or silent local-file fallback. The code
change adds this backend path but does not claim a live backfill or deployment.
After Turso accepts new annotations, changing back to `file` requires a
verified remote-to-file restore first; the retained pre-cutover JSON is not
automatically kept current.

Saved views follow the same guarded cutover. Before selecting `turso`, run
`bun run scripts/backfill-views-to-turso.ts --views PATH` to validate and
preview the `views.json` import. Pause the aggregator, apply with `--apply`,
and require the importer's fresh readback to verify every source row before
changing `PM_AGG_STORE_BACKEND`. The backfill is idempotent for identical IDs
and refuses conflicting content. In `turso` mode all reads and mutations use
`agg_views`; the local file is neither read nor written. Once Turso accepts
new view changes, restore a fresh verified export of `agg_views` to
`views.json` before switching back to `file`—the retained pre-cutover file
will be stale. Pause the aggregator, preview with
`bun run scripts/export-views-from-turso.ts --output "$PM_AGG_VIEWS_FILE"`,
then write and verify the replacement with
`bun run scripts/export-views-from-turso.ts --output "$PM_AGG_VIEWS_FILE" --apply --replace`.
This code change adds the backend path but does not claim a live backfill or
deployment.

### Alert ledger: shared-schema opt-in (#1744 slice 3)

Alert incidents, incident events, and notification-send history have a
per-store selector because their current source is the existing `alerts.*`
Turso ledger, not a JSON file. `PM_AGG_ALERTS_BACKEND` defaults to `legacy`;
`shared` selects `public.agg_alerts_incidents`,
`public.agg_alerts_incident_events`, and
`public.agg_alerts_notification_sends`. This selector is independent of
`PM_AGG_STORE_BACKEND`, so enabling another store cannot cut alerts over
before this ledger has been copied and verified. Push endpoints, preferences,
and Web Push key material remain on the push-registry backend.

Before selecting `shared`, pause the aggregator and capture the current
legacy ledger to a mode-0600 file:

```sh
bun scripts/export-alerts-from-legacy.ts --output PATH --apply
bun scripts/backfill-alerts-to-turso.ts --alerts PATH
```

Review the dry-run report; then apply the backfill while the aggregator is
paused. The importer verifies a fresh readback and refuses conflicting IDs or
content. Only after `verified: true` should the operator set
`PM_AGG_ALERTS_BACKEND=shared`. This PR adds the path and tools but performs no
live copy or backend switch.

```sh
bun scripts/backfill-alerts-to-turso.ts --alerts PATH --apply
```

To roll back after shared writes, pause the aggregator, export the current
shared rows, and backfill them to the legacy tables before selecting
`PM_AGG_ALERTS_BACKEND=legacy`:

```sh
bun scripts/export-alerts-from-turso.ts --output PATH --apply
bun scripts/backfill-alerts-from-turso.ts --alerts PATH
```

The restore dry-run reports conflicts without writes. If the shared export is
the authoritative snapshot and matches the intended rollback point, pause the
aggregator and apply with `--replace`; that explicitly clears the legacy alert
tables, reimports incidents before child ledgers, and verifies a fresh
readback before any backend change. If apply fails, leave the backend on
`shared` and rerun the restore from the validated export. The source export
remains mode 0600 for a later retry or comparison.

```sh
bun scripts/backfill-alerts-from-turso.ts --alerts PATH --apply --replace
```

Rules the implementation holds to:

- **One backend, no dual writes.** `parseStoreBackend()` accepts only
  `file` (the default: dev, tests, and rollback) or `turso`; any
  other value (including the retired `supabase`) refuses to start. In
  `turso` mode a remote failure is
  fail-closed — the process reports the error and never silently falls
  back to the local file.
- **One writer.** `pm-aggregator.service` is the only writer of the
  aggregator stores; the collector writes only its `aa-last-good`
  document and is recorded as writer `fleet-feed-collector`
  (`PM_AGG_STORE_WRITER`). Rows carry that identity.
- **Local files are not implicit fallbacks.** With `turso` active, any remaining
  local copy (`actions.json`, `activity-ingestion.json`,
  `snapshots/`, `aa-last-good.json`, `comments.json`, `views.json`) is a rebuildable
  cache, not the source of truth: a fresh state dir boots empty and
  reconstructs from Turso (covered by `test/store-remote-backends.test.ts`
  and `test/views-backend-1744.test.ts`).
  `roadmap-annotations.json` is retained as a pre-cutover rollback snapshot;
  it is not read or written in Turso mode and must be restored from a verified
  remote export before switching back to `file` after remote writes.
  The same rule applies to `views.json`; after a Turso view mutation, restore
  the current remote rows before switching back.
- **Schema is consumed, not redesigned.** `agg_actions` follows the
  #3142 contract in migration `20261105_0001`; the additive
  `20261116_0001_aggregator_remote_stores` adds the activity, snapshot
  and document tables, `20261122_0001_shared_comments` (#1744) adds
  the comments table, and `20261129_0002_agg_views` adds saved views.
  Those PostgreSQL files are the contract; the
  live Turso tables mirror them, and `src/turso-stores.ts`
  (`storeStatement`) translates the statements in
  `src/remote-stores.ts` to SQLite.

- **Unchanged rows are not rewritten.** Action, comment and activity
  UPSERTs compare their existing mutable fields in SQLite. The activity
  tables' raw `updated_at` columns mark the last stored content change,
  not the last attempted save; source status/checkpoint timestamps and
  active gap windows still advance as before. The daily export is full
  and ordered by primary key, not incremental by timestamp.

- **Optional internal measurement.** A controlled probe can inject a
  `TursoWriteMetrics` instance into `createTursoStoreGetter` and read its
  in-process cumulative snapshot. The running service does not create
  a meter or publish metrics. Counters only reflect successful responses
  for the four UPSERT families and distinguish missing counts from zero.
  Skipped means input candidates minus reported affected rows, only when
  both are valid. Reported provider writes are not an invoice estimate.

Deploy with `PM_AGG_STORE_BACKEND=turso` (rendered by `install.sh` and
set in the NixOS unit); the store token is resolved from Bitwarden by
name (`src/turso-stores.ts`). The Supabase project these stores first
lived in (muse-dev2) has been deleted and its one-off import script
removed; there is no `supabase` backend any more.

Rollback is the reverse: set `PM_AGG_STORE_BACKEND=file` and restart; the
file stores were never deleted. The tables are additive and the down
migration refuses to drop a non-empty table.

Backup / RPO (#1514, recorded on #6815): `pm-dashboard-backup.sh`
exports the store tables (plus the alerts ledger and `orch_runs`) as JSON
into `turso/*.json` in the daily archive whenever the deployed backend is
`turso` (via `pm-aggregator-export-turso-stores`), and records them as
conditionally-required manifest members. Without that export a restore
would have no canonical store to read.

Out of scope here (follow-on, #3989): the sibling stores
`freshness.json`, `notifications.jsonl`, `needs-drew.json`,
`decisions.json`, `decision-events*.jsonl`, `stack-health.json` and
`item-history.jsonl` still live only as laptop-local files and need the
same treatment in their own change.

### Push registry backend: D1 (#15561)

The five push registry tables — `push_endpoints`, `push_preferences`,
`push_item_stages`, `push_item_stage_events`, `push_registry_meta` —
are canonical in D1 `fleet-platform` under the #14866 Cloudflare-first
ruling. `PM_PUSH_REGISTRY_BACKEND=d1` (rendered by `install.sh`)
routes the registry readers and writers, the stage pipeline and the
sender's endpoint lookup through the D1 client (`src/d1-stores.ts`);
the `alerts_*` ledger tables stay on the Turso client either way. The
switch is fail-closed: D1 requested but unavailable rejects instead of
silently serving the registry from Turso.

Deploy: run `scripts/copy-push-registry-to-d1.ts --copy` first (the
refresh-at-flip — any Turso writes since the previous copy would
otherwise be missed), then `install.sh` on the laptop, then verify
live with a real registration lookup and a test send.

Rollback is the reverse: remove the rendered line (or set the variable
to anything but `d1`) and re-run `install.sh`. The Turso copy is never
written by the D1 path, so it stays exactly as the flip left it.

## Capability provenance matrix (#1200)

The single source of truth for what the aggregator reads, facet by
facet. **Live source** is what the facet reads in the deployed
configuration (`PM_AGG_SOURCE=live`, rendered by `install.sh`;
`PM_PROJECTOR_URL` pinned by the NixOS module). **Deployment** states
what the stack definition declares — configuration, not observed
runtime; the one observed check on record is dated in the notes under
the table. Everything else in this README and in `program.ts` must
agree with this table; `scripts/check-provenance-matrix.ts` verifies
the load-bearing claims against the code and configuration (see
"Keeping the matrix honest" below).

| Facet                        | Live source (provenance)                                                                                                                                                | Fallback                                                   | Deployment                                                                                                                                                                                                                    |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Board                        | Kaneo REST (`/api/task/tasks/<project>`, all four projects), enriched with projector registry links                                                                     | none: empty, `unavailable` names the cause (#14065)        | Kaneo container (compose, `pm-stack/`)                                                                                                                                                                                        |
| Roadmap                      | Grist REST (`/api/docs/<doc>/tables/Roadmap/records`), enriched with projector registry links                                                                           | none: empty, `unavailable` names the cause (#14065)        | Grist container (compose, `pm-stack/`)                                                                                                                                                                                        |
| Registry links               | Projector `GET /links?subject=…`, unioned into board cards and roadmap rows                                                                                             | Kaneo external links / text refs                           | projector (below)                                                                                                                                                                                                             |
| Items (refs)                 | Fleet feed's GitHub Project pool FIRST (#910 stage 5); refs outside the pool resolve via projector `GET /items?refs=…`                                                  | none: unresolved, `unavailable` names the cause (#14065)   | aggregator in-process fleet-feed scheduler (5m, #8570) + projector                                                                                                                                                            |
| Comments (GitHub projection) | Projector `GET /comments?refs=…`                                                                                                                                        | none: empty, `unavailable` names the cause (#14065)        | projector (below)                                                                                                                                                                                                             |
| Dashboard comments           | Aggregator-local store (`PM_AGG_COMMENTS_FILE`, default `./comments.json`) — written by the dashboard itself, never projected                                           | none (local file)                                          | aggregator unit                                                                                                                                                                                                               |
| Quota (#851)                 | Fleet feed file (`fleet-feed.json`), overlaid by the quota gatherer's `quota-current.json`                                                                              | none: no pools, `unavailable` names the cause (#14065)     | aggregator in-process PM-core schedulers (5m fleet-feed + 15m quota; `fleet-feed-collector.timer` and `quota-gatherer.timer` retired, #8570)                                                                                  |
| Attention (#852)             | Laptop OpenCode server live (state file, 45s cache) + sandbox via fleet feed                                                                                            | none: empty, `unavailable` names the cause (#1116)         | OpenCode servers (both hosts)                                                                                                                                                                                                 |
| DNS (#906)                   | Fleet feed `dns` section, parsed collector-side from the #902 register                                                                                                  | none: the page says the section is not collected           | aggregator in-process fleet-feed scheduler (5m, #8570)                                                                                                                                                                        |
| Registry (#906)              | Feed registry records (sandbox OpenCode, Muse launches) merged with live laptop OpenCode records into the durable registry file                                         | the stored registry, marked `store only`                   | aggregator unit (including in-process 5m fleet-feed scheduler, #8570)                                                                                                                                                         |
| **Projector** (service)      | GitHub projection + link registry at `PM_PROJECTOR_URL` (default `http://127.0.0.1:7801`); 15-minute reconcile timer keeps it fresh (no public webhook route by design) | facets fall back per the rows above when it is unreachable | **Deployed**: `pm-projector` user unit declared in `nixos/services/pm-stack`; the aggregator unit `Wants`/`After` it and pins `PM_PROJECTOR_URL` to it                                                                        |
| **Pad** (service)            | — (the aggregator reads no Pad data; Pad is not a facet source)                                                                                                         | —                                                          | **Deployed as the planning layer only**: NixOS OCI container `pm-pad`, declared by `services.pm-apps` (`nixos/services/pm-apps/default.nix`); named here so its absence from the facet rows is a stated fact, not an omission |

A facet that is `unavailable` or `partial-unavailable` also says since when: `provenanceDetail` carries `unavailableSince`, the time the facet's string turned unavailable in this process, and its freshness chip shows it in UTC minutes (#14065).

Observed runtime (checked 2026-11-02 by task 6104 via the stack's status
surfaces): at `06:04:56.726Z`, the aggregator briefly reported the
projector `down` (1.5s probe timeout) and Comments `fixtures`, while Pad
was `up` (HTTP 200). At `06:07:46.665Z`, its `/api/health` recheck showed
Pad and projector `up` (HTTP 200), Comments `live (projector)`, and
`degraded=false`. Direct checks during the same pass found `pm-pad`
running/healthy with `/api/v1/health` version `0.18.1`; projector `/health`
returned 8,189 items and 41,961 comments, and a direct `/comments` read
returned a projected issue comment. This later read supersedes the brief
timeout and the earlier task 4902 successful read (8,134 items, 41,169
comments). These are point-in-time observations, not standing health
claims. The deployment cells above describe declared configuration; they
do not imply that a service is currently healthy or that its live data is
reaching the aggregator.

### Keeping the matrix honest

```bash
bun run scripts/check-provenance-matrix.ts
```

The check derives the load-bearing facts from the configuration and
code — the `PM_PROJECTOR_URL` pin and the `pm-projector` unit in
`nixos/services/pm-stack/default.nix`, `PM_AGG_SOURCE=live` in
`install.sh`, the reader wiring in `src/sources/live.ts` (pool-first
items, projector comments) — and fails if this matrix, the pm-stack
README pointer, or `/program` (`src/program.ts`) contradicts them.
Run it after changing any facet's source, the projector's deployment,
or the matrix itself.

The projector's wire schema is its `schema.sql` (Session J, PR #859):
snake_case fields, `state` is only `open|closed` with `merged` as a
separate 0/1 flag, `labels`/`assignees` are JSON array strings, and
comment rows carry `created_at` / `review_state`. The mapping to this
app's read model lives in `src/sources/live.ts`
(`mapProjectorItem` / `mapProjectorComment` / `parseProjectorLabels`),
covered by `test/projector.test.ts` — including a stub-server test that
refs survive the query string (`#` is percent-encoded, otherwise it
would start a URL fragment and the projector would never see the
number). Registry subjects are `kaneo:<projectSlug>/<taskId>` and
`grist:<docId>/<tableId>/<rowId>`; board cards and roadmap rows are
enriched with `GET /links?subject=…` so cross-repo links (the
requirement Kaneo cannot provide) render live.

The footer of every page states, facet by facet, whether it is live or
fixture-backed. When a live reader is unreachable, that facet alone
falls back to fixtures and the footer says why.

## Roadmap Horizon contract (#1207)

`Program roadmap.Horizon` accepts a real calendar date (`YYYY-MM-DD`), a
quarter (`Q1`–`Q4 YYYY`), or one of `Now`, `Next`, `Later`, `Ongoing`, and
`Unscheduled`. Dates must exist in the Gregorian calendar. Leading/trailing
whitespace and bucket/quarter case are normalized for classification only;
the reader never rewrites a Grist cell. `Now`/`Next`/`Later` are retained as
legacy relative buckets, while blank and unknown values are invalid.

Invalid rows are not filtered: the original value stays on the roadmap card,
with a warning and an invalid-value banner. Correct cells in Grist explicitly;
the seed command validates `seed/roadmap.json` before making API calls, but
does not migrate or overwrite an existing populated table (seed is not a
migration mechanism). Day views also show dated rows outside the selected
window and undated/coarse rows, and every grain displays per-theme Done/total
counts over the full roadmap set.

## The fleet feed (quota + sandbox attention, slice 1 — #890)

The sandbox OpenCode server binds its own loopback and the quota
sources of record live on the sandbox, so those two facets travel as
a file. Live feed collection now runs **in-process inside
`pm-aggregator.service`** on the laptop every 5 minutes (plus a startup
refresh via `startPmCoreSchedulers`, `#8570`); `scripts/collect-fleet-feed.ts`
remains the manual CLI entrypoint (the original sandbox timer was retired
in `#3362`, and the intermediate laptop `fleet-feed-collector.timer` was
retired in `#8570`):

- **Quota** — per-pool extractors (`src/quota-extract.ts`) over the
  stewardship quota view's dated reads. Fail-soft by design: a pool
  whose read pattern stops matching renders with its identity and a
  "no current read" note — never a vanished pool, never an invented
  number. Live per-pool burn (active sessions + their token totals)
  is attributed from the sandbox server at collection time, and
  model-choice guidance (`src/quota-guidance.ts`) is computed then.
  The pool map is the corrected one from the provider-quota
  registry: exactly one Meta pool (Muse API High Usage, `meta`
  provider the only door); no "muse plan" pool exists.
- **Usage & billing hub sections** — the same collector run extracts
  quota-view Part (b) via `src/saas-extract.ts` into `saas` / `payg` /
  `charges` / `subscriptions` feed sections (the provider registry's
  billing incidents supply the gateway accrual + card-alert charges).
  The aggregator's `Source.usage()` serves them with snapshot history
  from the §4 store; older feeds without the sections fall back to a
  direct read of the two source documents. A five-minute background
  writer tick lands feed snapshots into the local store; `Source.usage()`
  and its GET routes are read-only. Seed historical observations once
  with `bun run scripts/backfill-usage-snapshots.ts` (idempotent one-shot
  recovery, not normal history startup).
- **Snapshot writers (hub §4)** — history accumulates three ways, all
  riding the feed: the collector derives records from its own hub
  sections (`src/snapshot-records.ts`) and embeds them in the feed's
  `snapshots` field; stewardship-cycle (after a quota-view refresh)
  and the keeper's check-usage append records to
  `usage-snapshot-outbox.jsonl` beside the keeper state — via
  `bun run scripts/append-usage-snapshots.ts` (add
  `--from-provider-usage` for the keeper snapshot) or, for
  check-usage, from Python directly — and the collector drains the
  outbox into the same field. The server's background feed-ingest tick
  copies feed records into the local store; dedupe on (service, metric,
  timestamp, value) makes every writer safe to re-run.

## The quota gatherer (Stage 2 — #1151)

`scripts/gather-quota.ts` implements the quota plane's 15-minute tick on
the **laptop** (nothing executes on the sandbox). Since `#8570`
(verified 2026-12-04), the scheduled 15-minute cadence runs
**in-process inside `pm-aggregator.service`** (via
`startPmCoreSchedulers`, with `QUOTA_HEARTBEAT_PATH` and
`QUOTA_GATHERER_STATE_PATH` preserved under
`~/.local/state/pm-aggregator`). The legacy `quota-gatherer.timer` was
disabled and uninstalled on 2026-12-04 (do not reinstall it while the
in-process scheduler is active); `systemd/quota-gatherer.service` and
the NixOS `quota-gatherer` oneshot unit remain for manual invocations
only.

Each tick:

- runs the OpenDesign session keeper (Drew's provider browser-auth
  auto-renewal rule): the one browser-session credential in the
  system is read, slid, or re-captured over CDP before it is used,
  with its horizon recorded in `opendesign-renewal.json`. The keeper
  maintains a credential; it is not a quota source.
- invokes the ONE quota source - the opencode fork's quota
  subcommand, `opencode quota --json` (#6125/#6127) - whose
  per-provider quota functions live in the providers that own the
  credentials. A second invocation asks explicitly for the
  route-disabled live pools (`meta`, `command-code`), which a named
  ask always fetches. The gatherer fetches no provider itself and
  imports no quota module; a provider failing degrades only its own
  rows, and #1268 retention keeps last-known rows for errored runs.
- writes **`quota-current.json`** - the latest-state contract
  (`QuotaCurrentFile` in `src/model.ts`: per provider/credential,
  windows carrying value, % of limit, reset, measured-at, source,
  state; the file's `source` is `opencode-quota`) - and
  `quota-gatherer-heartbeat.json` (tick time, per-provider
  state/duration; the heartbeat also rides inside
  quota-current.json), both in the aggregator state directory beside
  `fleet-feed.json`.
- appends S4 snapshot records for windows whose value **moved**
  since the last appended record, directly to the snapshot store
  (`SnapshotStore.append` dedupes; change-tracking state in
  `quota-gatherer-state.json`). Setting `USAGE_SNAPSHOT_OUTBOX_PATH`
  reroutes records to the writers' outbox instead.
- appends one Turso `agent_quota_records` row per pool entry to
  fleet-platform (source `opencode-quota`), so the readings land in
  the quota ledger on the same tick as the dashboard file
  (`TURSO_QUOTA_SINK=0` disables it). Fail-soft: a sink failure is
  logged and never fails the tick.

Fail-soft: a subcommand failure or unparseable output writes a
heartbeat with the error, exits non-zero, and leaves the previous
`quota-current.json` untouched. The aggregator does read
`quota-current.json`: `overlayQuotaCurrent` (`src/quota-current.ts`)
overlays the latest tick onto the /quota display, consumed by the
live source (`src/sources/live.ts`). That consumption is
display-only — decision consumption (measured placement, rotation,
demotion) is the OpenCode-side remainder tracked by
developing-today-forks/opencode#566.

- **Sandbox attention** — sessions mapped by the shared OpenCode v2
  mapper (`src/sources/opencode.ts`), stamped `opencode-sandbox` with
  parent/agent/outcome.
- **Orchestration section** (slice 2, #899 — the unified contract) —
  the orchestration job republishes
  `~/workspace/goals/keep-the-four-repos-healthy/hidden_files/orchestration.json`
  on the sandbox every run: an `OrchestrationSection` v1 (types in
  `src/model.ts`) with tiered queue items (`tiers.needsDrew` /
  `tiers.needsOrchestrator`, each with its reason), a flat dependency
  view, per-goal measurements (momentum, tasks lined up by horizon,
  what progressed), and the actions the run pushed back into motion.
  The collector embeds it as `feed.orchestration` after a structural
  check (fail-soft; override the path with `ORCHESTRATION_PATH`). The
  Before publishing, run the publisher's pre-publish gate from this
  checkout:

  ```sh
  bun run contract:check -- --publisher /path/to/orchestration.json
  ```

  `scripts/check-contract-corpus.ts` runs the aggregator's actual
  validators over the file exactly as the collector gates it, so a
  #1110-class drift fails at the source, not as missing sections
  downstream. The
  aggregator serves it raw at `/api/orchestration.json`; the needs-you
  view lets its classification win for anything it names (non-session
  items render as tier cards), and the today view maps its goals —
  until a section exists, the today view derives and labels itself.
  The shared publisher/collector/aggregator contract corpus (#1176)
  lives in `test/contract-corpus/v1/` (scrubbed captures of real
  published orchestration, quota, DNS, registry, and projects sections;
  synthetic producer-adapter inputs are in `publisher/`), exercised by
  `test/contract-corpus.test.ts` and `test/contract-collector.test.ts`.

- **DNS register** (slice 3, #906) — the register Markdown (#902's
  file; override with `DNS_REGISTER_PATH`) parsed by `src/dns.ts`
  into a `dns` section: entries with renewal dates, list prices, and
  an active/earmarked/unused status read from the register's own
  Plan cell. Absent file or unparseable table → no section (the page
  says why).
- **Registry records** (slice 3, #906) — normalized session records
  (`src/registry.ts`) for sandbox OpenCode sessions (with per-session
  token totals read off the server at collection time) and
  Muse launch records (JSONL at
  `CLAUDE_LAUNCH_RECORDS_PATH`, written by
  `scripts/record-claude-launch.ts`). The aggregator merges them with
  live laptop records into its durable registry.

Feed collection runs on the laptop **in-process inside
`pm-aggregator.service`** (`startPmCoreSchedulers`, 5-minute cadence
plus startup refresh, `#8570`), writing the feed straight to
`~/.local/state/pm-aggregator`. The aggregator states the feed's age in
the page provenance; a stale feed keeps rendering. Both earlier external
timers are retired: the original sandbox push timer (`#3362`;
`scripts/push-fleet-feed.sh` remains for manual use only) and the
intermediate laptop `fleet-feed-collector.timer` (`#3363`/`#3368`,
retired by `#8570`, verified absent 2026-12-04 — do not reinstall it
while the in-process feed scheduler is active). `scripts/collect-fleet-feed.ts`
remains available for manual runs.

**Deployment (laptop):** run `install.sh` from the `~/git/code`
checkout. The service runs directly from
`~/git/code/pm-stack/aggregator`; `install.sh` renders the mode-600
environment file and runtime paths under `~/.local/state/pm-aggregator`
from `~/secrets/pm-stack.sops.yaml` (keys by name), installs the
repository-owned systemd units, and health-checks loopback + tailnet.
The legacy `~/pm-stack/aggregator` symlink to that state directory is a
compatibility bridge for sandbox feed pushes and must remain until the
sandbox has pulled the updated push script and delivery is verified.
Slice 2 (per #890) replaces the feed with projector-ized live
per-source feeds.

## What is fixture-backed vs live

Per the capability provenance matrix above: in the deployed
configuration nothing is fixture-backed by default — every facet
reads its live source, and each falls back to fixtures independently
when its source is unreachable (the fixtures are shaped like the
live readers' output and sit behind the same `Source` interface,
`src/source.ts`). Two facets deserve the explicit sentence the
matrix's brevity drops:

- **Items** resolve pool-first: the fleet feed's GitHub Project pool
  is the primary source (#910 stage 5), the projector serves refs
  outside the pool, and fixtures are the last resort per ref.
- **Comments** (the GitHub projection) read live from the projector,
  which is a deployed service of this stack — see the matrix's
  Projector row for the deployment evidence and the dated observed
  check. Roadmap fixtures are the real Grist seed rows; the design
  record's known refs (#752, #754, #762, #763, nix #501–#508,
  opencode #365) are real; the rest are illustrative.

The live board is the curated in-flight set (in-progress / in-review
/ recent done columns; the to-do backlog is excluded). Kaneo project
slugs map to repos as in `pm-stack/kaneo-projects.json` (Session H):
`code`, `opencode`, `openchamber` under `developing-today/`, `nix`
under `dezren39/`.

## Honesty + freshness (#1139, #1267, #1138)

- **No silent zeros (#1139).** The orchestration section is
  diagnosed on every read — live / stale (>90 min) / absent /
  invalid (with the failing check named) — via
  `diagnoseOrchestrationSection` in `src/feed.ts` and
  `Source.diagnostics()`. `/attention` banners an absent, invalid, or
  stale tier source at the point of display and renders the tier
  counts as "unknown" rather than a confident 0 when the source is
  missing; `/today`'s derived-view banner names the section's true
  state. The stale/absent banner is also the aggregator-side
  dead-man's switch for #1148: if the orchestration job dies, the
  surfaces Drew reads say so. Visible tier wording is role-based —
  NEEDS USER, not NEEDS DREW (Drew's 2026-10-27 direction; internal
  field names and the orchestration contract are unchanged). The
  NEEDS USER queue is an intake the orchestrator works first; only
  items it cannot resolve escalate to the user.
- **Health primes (#1267).** Provenance strings populate lazily, one
  facet per method call, so `/api/health` exercises every facet
  (60 s-cached) before answering — its report no longer depends on
  which pages were visited since boot. The response also carries the
  structured `sections` diagnosis beside the provenance strings.
- **Freshness chips (#1138).** Pages render per-source chips
  (source · state · age, counts always with their noun) for exactly
  the sources they use, from `Source.provenanceDetail()`; the full
  provenance line moves to a collapsed "source detail" disclosure in
  the footer. The registry chip counts the merged store total — the
  same number the /sessions header renders.

## Design notes — the two new views (#851, #852)

Both were added as **design issues** (2026-10-25) and are implemented
here as machine-first surfaces with a GUI over the same data.

- **#851 quota + throughput:** the data model is `QuotaPool` /
  `QuotaWindow` / `BurnSegment` / `QuotaView` (`src/model.ts`); wall
  detection and near-limit thresholds live in `src/derive.ts`
  (`poolState`, `NEAR_PCT = 85`). Slice 1 (#890) reads quotas from
  the fleet feed (above) rather than the projector; per-source live
  readers (projector-ized) are slice 2. No estimator duplicates the
  OpenChamber quota picker; picker values are logged, not
  re-estimated (standing rule 2026-10-24).
- **#852 needs-you:** the state taxonomy and classification rules are
  `AttentionState` + `classifyAttention`/`attentionSorted` in
  `src/derive.ts`. Ordering is stopped-for-question and errored first,
  then needs-poke / stuck-retrying / stalled-on-CLI, then in-motion;
  every non-in-motion entry carries its evidence inline. Slice 1
  maps the OpenCode v2 servers directly (`src/sources/opencode.ts`);
  a projector-ized session feed is slice 2.

Neither view vendors anything from the CCC reference design
(`claude-command-center`, FSL-1.1-MIT) — only its idea of a
machine-first data surface with a GUI on top is used.

## Layout

```
src/
  model.ts      read model (refs, board, roadmap, quota, attention,
                dns, comments, registry)
  source.ts     the one Source interface
  pages.ts      the page manifest — nav, dropdown, /pages (#906)
  program.ts    the /program page's editorial record + live-data
                builder (tracked issues, pool summary, freshness) (#1046)
  project-config.ts  the project registry: one ProjectConfig per
                project + validation + the per-project live builders
                the index, project pages, and JSON twins read (#1120)
  derive.ts     execution strip, timeline lanes, quota/attention rules
  topology.ts   the services & ports registry: what runs where, bound
                how, consumed by whom (#1137)
  health.ts     /health assembly: cached service probes, feed ages,
                job runs, the render registry (#1147)
  render.ts     pure HTML rendering of every view
  server.ts     Bun HTTP server (pages, JSON twins, comment writes)
  config.ts     env config
  feed.ts       fleet-feed file format + loader
  dns.ts        the #902 register parser (#906)
  comments.ts   the dashboard comment store (#906)
  registry.ts   session records + identity normalization (#906)
  quota-extract.ts  per-pool extractors over the quota view's dated reads
  quota-guidance.ts headroom / burn-before-reset / do-not-start derivation
  sources/
    fixtures.ts   fixture data (real Grist seed + design-record refs)
    live.ts       Kaneo/Grist/projector readers with per-facet fallback
    opencode.ts   OpenCode v2 server -> SessionFeedEntry mapper (shared)
opencode-tools/
  session-identity.ts  OpenCode tool: a session reports its own id (#906)
scripts/
  collect-fleet-feed.ts  collector: quota + attention + dns + registry
                         records -> feed (manual CLI; live 5 min cadence
                         runs in-process in pm-aggregator.service, #8570)
  push-fleet-feed.sh     RETIRED sandbox producer: collect + push the feed
                         to the laptop (manual use only, #3362)
  record-claude-launch.ts append a Muse launch record to the JSONL (#906)
test/
  render.test.ts    unit derivations + render smoke
  boot.test.ts      boots the server, serves all views from fixtures
  projector.test.ts projector wire-schema mapping + stub-server reads
  opencode.test.ts  mapper against a stub OpenCode v2 server
  quota.test.ts     extractors + guidance against the dated-read format
  slice2.test.ts    tiers, expiry, hierarchy, roadmap
                    grains, today derivation, slice-2 render smoke
  slice3.test.ts    dns parser, registry normalization, comment store,
                    page manifest, slice-3 renders + HTTP flows
  program.test.ts   /program manifest entry, live-data builder
                    (empty/absent/null inputs), render smoke (#1046)
  health.test.ts    health assembly vs fake fetchers (up/down/timeout/
                    cache/degraded), fixtures story, /health boot
                    (#1137, #1147)
```

## Store contract: define semantics (#2953)

Define semantics for externally-spelled keys (#2953). A value keyed by a
name a caller, document, feed, file, peer or user can spell is stored with
define semantics, never assignment semantics: the store is built in a Map
or a null-prototype object and converted at the boundary with
Object.fromEntries / spread, or the entry is written with
Object.defineProperty. The non-conforming forms for external keys are
obj[key] = v, obj[key] ??= ..., dst[k] = src[k] copy loops, and
Object.assign(dst, src) with an externally-keyed src — all go through
[[Set]], and for the one spelling "**proto**" [[Set]] invokes the
Object.prototype setter instead of creating an own property, silently
dropping the entry or moving the container's prototype. Keys are data:
preserve, don't reject. Code-constructed tables whose keys are all
internal are exempt. Probe matrix for every covered site — keys
"**proto**" (string value), "**proto**" (object value), "constructor",
"toString", and an ordinary key: the entry exists as an own property with
its value, a JSON round-trip preserves it, and neither the container's
prototype nor Object.prototype moves or gains own properties.

### Cached Designs and Roadmaps (#8864)

Program status includes the seven named Project #4 design views, its five
named repository roadmap views, and Project #5 Ideas grouped by Theme.
The existing fleet-feed collector caches both boards in optional
`designBoards`; requests only read the cached feed. Draft idea titles are
retained separately from the linked-issue pool. No new collector timer is
required. The APIs `/api/program.json` and `/api/projects.json` expose the
same cached snapshots.

Panels use the live named view filters (Design Register is `label:design`;
area views are not implicitly intersected with that label). Unsupported
filter syntax is explicitly unavailable, never an unfiltered fallback.
Roadmaps display cards with Start/Target dates, count undated matches, and
sort by Start then Target date. Empty dated views do not mean no work.
Board timestamps are shown, with a stale warning after 15 minutes. Missing
or invalid snapshots are unavailable; personal-repository token coverage
remains a stated caveat. These views are read-only and do not redefine
Parked or Abandoned statuses.

### Independent quota gatherer heartbeat (#1175)

`PM_AGG_QUOTA_HEARTBEAT_FILE` selects the standalone tick record. Its default
is `quota-gatherer-heartbeat.json` beside the configured `quota-current.json`.
The quota view uses the newer valid embedded or standalone heartbeat, so a
failed tick remains visible when current measurements are missing, unreadable,
or older. Missing/invalid heartbeat files do not erase valid embedded status.
Future-skewed timestamps and malformed records are rejected; old valid ticks
remain historical evidence and are visibly stale after 20 minutes.

Tick duration and sanitized failure reasons appear in the existing quota UI.
Heartbeat-only provider failures have no measurement timestamp; successes do
not invent fresh measurements or pools. Quota measurement precedence, refresh
behavior and the existing current-file read retry remain unchanged.

## Schedule Registry

All recurring loops owned by the live aggregator process are inventoried in
[`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) under
**Surface 6** (live-mode intervals only):

- **SLO journal sampler** (`60s`, `src/server-schedulers.ts`, started in `src/server.ts`)
- **PM-core quota refresh** (`15m` + startup, `src/pm-core-scheduler.ts` via `src/pm-core-wiring.ts`)
- **PM-core fleet-feed collection** (`5m` + startup, `src/pm-core-scheduler.ts` via `src/pm-core-wiring.ts`)
- **Freshness reconciler** (`5m` + startup, `src/freshness-reconcile.ts`)
- **Snapshot ingest** (`5m` + startup, `src/server-schedulers.ts`)
- **GitHub hot-list sync** (`60s` + startup, `src/server.ts`)
- **Watchdog derivation** (`5m` + startup, `src/server.ts`)
- **Alert engine tick** (`cfg.alerts.tickMs`, default `60s`, `src/alerts.ts`)
- **Actions-exec applier** (`60s`, first pass `10s`, `src/actions-exec-apply.ts`)
- **Notify-relay heartbeat** (`60s` when `PM_AGG_NOTIFY_RELAY_URL` is set, `src/notify-relay.ts`)
- **C7 daily report publisher** (`5m` + startup, `src/report-scheduler.ts`)
- **Spend rollup ingestion** (`cfg.alerts.tickMs`, default `60s` + startup when `PM_SPEND_INGESTION_ENABLED` is `1`/`true`, `src/spend-ingestion.ts` via `src/server-wiring.ts`)

Companion laptop systemd timers under `pm-stack/aggregator/systemd/` are tracked
in **Surface 2b** of [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md):

- [`systemd/age-feed-drill.timer`](systemd/age-feed-drill.timer) (`OnCalendar=Wed 03:43`, `RandomizedDelaySec=15min`, `Persistent=false`, `#1283`)
- [`systemd/design-register-audit.timer`](systemd/design-register-audit.timer) (`OnCalendar=Sun *-*-* 03:45:00`, `RandomizedDelaySec=10min`, `Persistent=true`, `#8986`)
- [`systemd/digest-daily.timer`](systemd/digest-daily.timer) (`OnCalendar=*-*-* 07:00:00`, `RandomizedDelaySec=60`, `Persistent=true`, `#1278`)
- [`systemd/digest-weekly.timer`](systemd/digest-weekly.timer) (`OnCalendar=Mon *-*-* 07:05:00`, `RandomizedDelaySec=60`, `Persistent=true`, `#1278`)
- [`systemd/drop-service-drill.timer`](systemd/drop-service-drill.timer) (`OnCalendar=Fri 04:07`, `RandomizedDelaySec=15min`, `Persistent=false`, `#1283`)
- [`systemd/standing-refresh.timer`](systemd/standing-refresh.timer) (`OnCalendar=hourly`, `RandomizedDelaySec=120`, `Persistent=true`, `#13983`)

Scheduled GitHub Actions CI exercising the aggregator is tracked in **Surface 4**
of [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md):

- [`.github/workflows/pm-stack-tests.yml`](../../.github/workflows/pm-stack-tests.yml) —
  scheduled daily at `17 7 * * *` (07:17 UTC) plus manual `workflow_dispatch`
  (`#17379`); job `provenance` (5 min timeout) runs `bun run provenance:check`,
  and job `test` (20 min timeout) runs `bun test` and `bash test/install-rehearsal.sh`
  (`#18121`) in `working-directory: pm-stack/aggregator`.
- [`.github/workflows/pm-aggregator-tests.yml`](../../.github/workflows/pm-aggregator-tests.yml) —
  manual `workflow_dispatch`-only (unscheduled, `#1579`, `#2936`, `#6126`);
  runs the aggregator and projector `bun test` suites, contract pre-publish
  check, and typecheck.

Update the registry whenever any interval, timer cadence, or gating condition changes.

### AInventory workbook lookup maintenance

Fleet-platform D1 uses a raw workbook table behind the existing batch-scoped
collector queries. In a six-hour D1 Insights sample on 2026-12-27, numeric
validation alone scanned 16.85 million rows across 99 queries. The live
table had no secondary indexes, and the selected-batch predicate did not
prevent a full-table scan.

[`scripts/ainventory-sheet-rows-d1-index.sql`](scripts/ainventory-sheet-rows-d1-index.sql)
restores a single lookup by import batch, sheet and row. This is an explicit
operator migration, not application startup logic. It does not change
writes to workbook values, readiness, validation or retention. Before
applying to fleet-platform D1, check for an equivalent index, confirm
the current raw staging write rate and approximate backfill size, and
schedule an appropriate low-traffic window. Each indexed row adds one
index entry to maintain, so compare the measured write cost with the
expected query savings. Verify with `EXPLAIN QUERY PLAN` and same-window D1
read/write metrics; if needed, roll back with
`DROP INDEX IF EXISTS ainventory_sheet_rows_batch_sheet_row_idx`.
The raw workbook data remains unchanged throughout.
