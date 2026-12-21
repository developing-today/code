# Atlas sources inventory (for #9097)

Parent: [#9097](https://github.com/developing-today/code/issues/9097) — continuous
ingestion, workstream E of [#8983](https://github.com/developing-today/code/issues/8983).
Acceptance item 1 of #9097: every source, its store, volume, update mechanism
(hook/sweep), and owner issue — including the thinking-traces decision.

**Ownership of this file:** one section per #9097 source group. Each slice owns
its group section; do not edit another slice's section. Append-only: a slice
adds its section (or extends it) without rewording settled sections.

| Group                                                                                        | #9097 item                                                               | Slice                       | State       |
| -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | --------------------------- | ----------- |
| 1. Turso queue / PM-stack                                                                    | item 1: fleet-queue data, PM-stack aggregator state / boards / reconcile | S1 (this slice, task 22929) | LANDED here |
| 2. GitHub — all orgs/repos                                                                   | item 2                                                                   | S2                          | LANDED here |
| 3. Muse conversations + data                                                                 | item 3                                                                   | S3 (this slice, task 22931) | LANDED here |
| 4. OpenCode sessions + data (incl. thinking-traces decision)                                 | item 4                                                                   | S4 (lane 7)                 | LANDED here |
| 5. ID objects                                                                                | item 5                                                                   | S5 (lane 7)                 | LANDED here |
| 6. Inventory-pass extras (notes/zettel, Reports Space, ask-ledger, quota/burn, laptop state) | item 6                                                                   | S6 (lane 7)                 | LANDED here |
| 7. Continuous-update design + connector filings index                                        | acceptance items 2–3                                                     | S7 (lane 7)                 | LANDED here |

Corpus anchor (last verified census, NOT a live count): **18,325 sessions /
122,124 messages / 107,639 chunks** (2026-10-31 publish, recorded on #3125;
Turso monolith ~7.3 GB over the same 107,639 chunks + 29 topic shards per
#9092/#9097, 2026-11-12 — explicitly **without a verified recount**). No number
in this file may reuse the anchor as a current measurement; §3 defines the
recount procedure that replaces it.

---

## Group 1 — Turso queue data + PM-stack data (S1)

Verified 2026-11-24 against `origin/main` in developing-today/code.
LiveReads in this slice: queue-broker `health` + `list` (broker answers);
repo paths below read from the tree. Turso row counts and PM-store sizes that
need a store credential are recorded as last-verified/UNVERIFIED with the
exact recount command — never backfilled from the anchor.

### 1a. Fleet-queue data (queue broker's Turso backend)

- **Store:** dedicated Turso (libSQL) database **`fleet-queue`**, the queue
  broker's only backend. Code of record:
  `pkgs/fleet/crates/fleet-queue/src/turso_queue.rs` (+ `turso_queue/` —
  `core.rs`, `claim.rs`, `lifecycle.rs`, `admin.rs`, `placement_sessions.rs`,
  `stacks_outbox.rs`, …). Schema-created tables include `tasks`, `leases`,
  `lanes`, `workers`, `checkpoints`, `repo_task_lane_ledger`, `events`,
  `creation_outbox` (+ circuit), `reprioritize_sync_outbox`, `merge_intents`,
  `placement_sessions`, `actions_exec_sessions` (see `core.rs` DDL).
  Queue = coordination only (claims, leases, heartbeats); durable truth lives
  on GitHub (per `infra/fleet-queue-backup/README.md`). Analytics/backup copy:
  Cloudflare D1 `fleet-queue-backup` (daily export) + Turso home
  `d1-backup-fleet-queue-backup` (weekly class-D leg).
- **Fresh volume (measured live 2026-11-24 ~06:25 CST via `fleet queue health`,
  broker-resolved project `fleet-queue-dezren39.aws-us-east-1.turso.io`):**
  `repo-health-code-pilot`: 178 queued / 116 claimed / 273 parked / 279 blocked
  / 222 dep-blocked / 13,635 done / 788 cancelled / 5 failed / **15,274 total**;
  `repo-health-opencode-pilot`: 8 / 2 / 5 / 1 / 1 / 1,511 / 99 / 2 / 1,628;
  `repo-health-openchamber-pilot`: 14 / 2 / 4 / 3 / 3 / 1,721 / 75 / 0 / 1,819;
  `repo-health-nix-pilot`: 30 / 15 / 7 / 15 / 4 / 813 / 176 / 0 / 1,056.
  Per-table row counts inside the Turso DB (SELECT COUNT(*) per table):
  **UNVERIFIED in this slice** — needs the queue-store read path; see §3 step 2.
- **Current update mechanism:** manual. No queue→Atlas connector exists
  (confirmed by the 2026-11-23 sources-inventory research: "#9097 item 1 …
  no connector built"). Queue content changes constantly via broker verbs
  (claim/heartbeat/checkpoint/block/complete); nothing stages it to Atlas
  today. Atlas-side staging path that a connector would land into exists in
  code (`atlas_stage` v1, `pkgs/atlas-search/crates/atlas-core/src/stage.rs`;
  promotion gated on the embedding-model contract).
- **Target update mechanism:** broker-watermark delta sweep + event hook where
  the source supports it, per #9097's rule (event hooks where possible,
  scheduled sweeps otherwise; delta-only #6028; ingest watermark doubles as
  the corpus-change signal for cache policy). Concretely: poll per-(queue,
  stream) cursors over `tasks`/`events`/`checkpoints` (incremental, idempotent
  upserts keyed by task id + event seq), plus a `events-append`-fed hook for
  near-real-time task transitions; backfills bounded per the #6019 runbook
  (one queue + one range per run, human approval beyond 7 days / 10,000 items).
  Task-attached session transcripts inherit session classification rules;
  queue rows default to internal tier; secret-tier rows are `secret-tier-held`
  until the local embedder route (#6059) exists.
- **Owner issue:** #9097 (this inventory is its acceptance item 1). **No
  per-source connector issue exists yet for queue/PM** — filing it is
  acceptance item 2 of #9097 and belongs to slice S7's connector-filings
  index; the connector issue must cite this section's store + recount steps.

### 1b. PM-stack data (aggregator state, boards, reconcile)

Three sub-sources, one group. None has an Atlas connector today.

- **Aggregator state (cross-repo read view).**
  - Store: `pm-stack/aggregator/` — read-mostly projection over GitHub/Kaneo/
    Pad/Grist; disposable by design. Own local stores: dashboard-local comments
    (`src/` comments store), alerts store (`src/alerts.ts`), decision-events
    sync (`src/decision-events-sync.ts` → Turso `fleet-platform` ref), plus
    per-page render registry. Code: `pm-stack/aggregator/src/turso-stores.ts`
    (`getTursoStoreClient`), `src/push.ts`, `src/secrets.ts`.
  - Fresh volume: **UNVERIFIED in this slice** — no row-count query run
    against the aggregator's stores (needs store credentials + which Turso DB
    backs each `getTursoStoreClient` caller). Recount: §3 step 3.
  - Current mechanism: none (no export feed; the aggregator reads live APIs).
  - Target: scheduled sweep over the aggregator's own stores (comments,
    decision events, render registry) on each store's natural cadence +
    webhook where available; delta via per-store cursors; internal tier by
    default.
- **Boards (Kaneo execution boards + roadmap files + Grist mirror).**
  - Store: Kaneo (per-repo projects; upstream one-repo-per-project limit) as
    execution board; `planning/roadmaps/*.md` (roadmap of record, incl.
    `planning/roadmaps/pm-stack.md`) as the plan layer; Grist "Program
    roadmap" table as mirror (roadmap-sync job mirrors files→Grist; a
    Grist-only row is seed/mirror, never truth). Design record:
    `doc/2026-10-24T11-05-38Z_design_project-management-stack/`.
  - Fresh volume: **UNVERIFIED in this slice** — Kaneo task counts per project
    - roadmap-row counts + Grist row counts not pulled (needs Kaneo/Grist
      credentials). Recount: §3 step 4.
  - Current mechanism: none (roadmap-sync mirrors files→Grist only; nothing
    feeds Atlas).
  - Target: sweep over Kaneo tasks per project + roadmap files at rest (git is
    the cursor: new/changed rows per commit) + Grist mirror diff; board moves
    are activity events (comment-activity projection already exists in the
    projector — see below — and is the natural hook point).
- **Reconcile / projector (link registry + comment projection).**
  - Store: projector's Turso-backed projection (`pm-stack/projector/`):
    webhook intake (`POST /github/webhook`, delivery-GUID dedupe), reconcile
    reads (`POST /reconcile`, `bun run src/cli.ts reconcile`, per-(repo,
    stream) cursors, idempotent upserts), link registry (`/links`), joined
    views `pmp_v_links_items` / `pmp_v_subject_activity`. README:
    `pm-stack/projector/README.md`; contract #4302 (projection writes only
    what the event proves).
  - Fresh volume: **UNVERIFIED in this slice** — link/comment/delivery row
    counts not queried (needs projector DB credential). Recount: §3 step 5.
  - Current mechanism: the projector already reconciles GitHub→itself on
    webhook + poll; nothing projects projector→Atlas.
  - Target: consume the projector's own cursors/views as the delta feed
    (per-(repo, stream) cursors make each poll incremental already — the
    Atlas connector reuses them rather than re-polling GitHub); webhook
    delivery-GUID log doubles as the near-real-time hook. Internal tier;
    PR-interior comments included (the projector already captures what Kaneo
    never syncs).
- **Owner issue (all of 1b):** #9097. Same connector-filing note as 1a: no
  PM-stack connector issue exists; S7 files/links it.

---

## Recount procedure (per-source, so totals cannot freeze silently again)

Run on the laptop (the seat that holds the credentials). Every run records
`measured_at` (UTC), the exact command, and the raw number — then updates that
source's section above. Never copy a prior run's number forward. If a step
cannot run (credential/token/DB unreachable), record the step as FAILED with
the error and keep the previous number untouched and dated.

1. **Canonical corpus anchor replacement.** Query the canonical DB directly
   (laptop path `~/atlas/turso-atlas/data/atlas.db`, cf. `nixos/home/atlas-backup.sh`):
   `sqlite3 ~/atlas/turso-atlas/data/atlas.db "SELECT COUNT(*) FROM sessions; SELECT COUNT(*) FROM messages; SELECT COUNT(*) FROM chunks;"`
   plus Turso monolith size (DB size + chunk count over HTTPS with the
   read-only token resolved at runtime — env, Bitwarden `atlas-ro`, or
   turso-CLI-minted `--read-only`; never stored in the repo). Compare against
   18,325 / 122,124 / 107,639 (2026-10-31): any drift retires the anchor for
   that source; identical numbers still get a fresh `measured_at`.
2. **Fleet-queue store.** `fleet queue health` (all queues — the broker
   resolves the Turso project itself) for the headline per-queue totals, then
   per-table counts over the queue-store read path
   (`SELECT name FROM sqlite_master WHERE type='table'` → `SELECT COUNT(*)`
   per table: `tasks`, `leases`, `lanes`, `workers`, `checkpoints`,
   `repo_task_lane_ledger`, `events`, `creation_outbox`, `placement_sessions`,
   `actions_exec_sessions`, `merge_intents`). This slice measured the headline
   half (see §1a); the per-table half remains open until a credentialed read
   runs.
3. **Aggregator stores.** For each `getTursoStoreClient` caller in
   `pm-stack/aggregator/src/` (comments, alerts, decision events, render
   registry): record the backing DB + table, then `SELECT COUNT(*)` (+
   `MAX(updated_at)` where the table carries one) with the store's runtime
   credential. Record DB, table, count, watermark triple per store.
4. **Boards.** Kaneo: per-project task counts via the Kaneo API/export for
   each connected repo project; roadmap files: `git log --oneline -- <file>`
   cursor + row counts per `planning/roadmaps/*.md`; Grist: row count of the
   "Program roadmap" table. The three numbers must reconcile directionally
   (files = truth; Grist = mirror; Kaneo = execution layer) — a Grist-only
   surplus is seed/mirror, never a new source.
5. **Projector.** Against the projector DB: per-table counts for links,
   comments (by `kind`), deliveries/delivery-errors, plus
   `MAX(cursor)` per (repo, stream) from the reconcile state. Reuse the
   projector's own per-(repo, stream) cursors as the next sweep's `cursor_from`.
6. **Recording rule.** Each source section keeps `measured_at` + command +
   raw result. A scheduled sweep (slot: with the #7969 runner once it lands;
   until then, a dated manual re-run no older than the corpus publish it is
   compared against) re-runs steps 1–5. A publish whose numbers equal the
   previous publish without a fresh run is a defect, not a steady state.

---

## Placeholders for other slices (do not fill in S1)

### Group 2 — GitHub (S2)

Verified 2026-11-26 against GitHub APIs and the merged #6023 implementation.
This inventory covers the in-scope _our-repos_ estate; external repositories
are a separate, enumerated candidate set and remain gated as noted below.

- **Source and scope:** GitHub API via `gh api` is the system of record for
  issues, pull requests, commits, repository files, and their activity.
  Enumerate all repositories owned by `developing-today`,
  `developing-today-forks`, `Clustered-Computing`, and personal account
  `dezren39`. On an all-visibility scope the first three organizations
  currently expose 47, 38, and 3 repositories respectively:
  `developing-today` is 31 public + 16 private = 47 total (`gh api
orgs/developing-today` reports `public_repos` 31 and
  `total_private_repos` 16, and a paginated `orgs/developing-today/repos`
  recount also returns 47; the earlier version of this section counted
  that org public-only as 31, which understated the estate - #15867).
  The authenticated, paginated
  `/user/repos?visibility=all&affiliation=owner` endpoint returned 546 repos
  whose owner is `dezren39` (536 are also visible from
  `users/dezren39/repos?type=owner`). The current live census is therefore
  634 repos across these four owners, not a current item/file count.
  `#6023`'s first estate run recorded 615 repos from its original three
  owners (the two developing-today orgs and `dezren39`) on 2026-11-16.
  That 615 is not directly comparable to an all-visibility recount: it
  equals today's count for those same three owners only when
  `developing-today` is counted public-only (31 + 38 + 546 = 615), while
  the all-visibility count for the same three owners is 631
  (47 + 38 + 546); the 3 Clustered-Computing repos then bring the
  four-owner total to 634. Recount with paginated `gh api` calls to
  `orgs/<org>/repos?type=all&per_page=100` and the authenticated
  `/user/repos?visibility=all&affiliation=owner&per_page=100` endpoint,
  filtering the latter to `owner.login == dezren39`; deduplicate by
  `owner/repo`. Record the endpoint, permissions, measured date, and returned
  count because visibility can differ by credential.
- **Store and volume:** the completed #6023 baseline extracted **35,819
  comment records** (35,749 issue comments, 69 review comments, 1 review)
  across 615 repos; the run skipped one HTTP-451-blocked repo. These are
  extraction counts reported on #6023, not a fresh count and not evidence that
  35,819 records were promoted into the canonical Atlas corpus. The feed emits
  `atlas-github-comment/v1` JSONL records for the Atlas writer; current
  published Atlas row/chunk counts are **UNVERIFIED**. Counts for issues,
  PRs, commits, and repository files—the broader #9097 item 2 corpus—are also
  **UNVERIFIED**. Recount those with paginated per-repo API enumeration:
  `issues?state=all` (separate `pull_request` objects from issues),
  `pulls?state=all`, `commits`, and the default-branch recursive Git tree
  (report truncated trees as incomplete and count unique tree paths, not blobs
  assumed from a partial response). Preserve the repo list and per-repo raw
  counts so removals, private-repo visibility, and inaccessible repositories
  are explicit.
- **Existing coverage and gaps:** #6023 is closed; PR #10688 merged the
  `atlas-github-comments` extractor and Atlas comment writer, and PR #10834
  added skip-and-log behavior for HTTP 451 repos. The feed is gh-API-only,
  paginated, sequential (rate-limit disciplined), watermark-incremental by
  per-repo `updated_at`, and persists state after each repo. It extracts issue
  comments, PR review comments, and PR reviews with thread context, author,
  and provenance. It does **not** yet inventory or extract full issue/PR
  descriptions, commits, or files. The live source code enumerates the two
  developing-today organizations and `dezren39`, but not `Clustered-Computing`;
  that org's three repos therefore need inclusion in any complete estate run.
  No scheduled recurring run is verified; #7969 is the related runner issue.
- **Update mechanism:** current delivered mechanism is a manually invoked,
  resumable `atlas-github-comments` CLI, not an always-running connector. Its
  comment feed uses API `updated_at` watermarks; the broader issues/PRs,
  commits, and files need source-specific cursors (issue/PR updates, commit
  history, and default-branch tree/object changes) before they can be called
  continuous. Target: webhook/event hooks where supported plus scheduled
  `updated_at`/commit/tree sweeps with durable per-repo watermarks and
  idempotent upserts; advance only after successful source processing, record
  inaccessible repos/errors, and publish per-repo counts. Do not imply the
  comment watermark covers commits or file changes.
- **External set and gates:** `pkgs/atlas-search/docs/external-set-enumeration.md`
  records 31 external candidates from fork upstreams and dependency manifests;
  account activity contributed no candidates within its documented 1,000-item
  search window (not an exhaustive history). The artifact is enumeration only:
  zero external comment text was extracted. External-content ingestion remains
  gated on licensing work #6024 and policy #6052; #7608's license-capture
  implementation does not itself clear those gates.
- **Owner:** #9097 owns this source inventory and continuous-ingestion
  acceptance. #6023 is the existing comments connector/extraction issue; its
  shipped feed is partial coverage, not a substitute for the broader issues,
  PRs, commits, and files inventory/ingestion. #7969 tracks recurring sweep
  runner work. No separate owner issue for the missing object/metadata feeds
  was verified in this slice.

### Group 3 — Claude conversations + data (S3)

Verified 2026-11-28 against `origin/main` in developing-today/code
(S3 slice, task 22931). Three sub-sources, one group. No slice edits
outside this section.

#### 3a. Main + side chats (conversation transcripts)

- **Store:** the Claude platform side. There is no repo-side store
  and no platform export/API path on record (2026-11-23
  sources/consumers research §2.3: "[unverified mechanism]" — no
  export/API path recorded on any issue found). Code check this
  slice: `pkgs/atlas-search/crates/atlas-core/src/` carries no
  Claude-session reader — `memory.rs` stages memory _files_ (§3b),
  `github_comments.rs` + `bin/atlas-github-comments.rs` cover
  GitHub only. Session material reaches Atlas today only insofar
  as transcripts land in stores other connectors already read.
- **Fresh volume:** **UNVERIFIED in this slice** — no transcript
  count pulled (no export surface to count against). Recount: once
  an export surface exists, record drop-dir file count + bytes with
  `measured_at`; until then this line stays UNVERIFIED by rule, not
  by omission.
- **Current mechanism:** none.
- **Decided mechanism (S3 decides here):** export-drop sweep. The
  platform offers no hook, so event hooks are impossible until it
  does; the connector is a scheduled sweep over a laptop drop dir
  of transcript exports: intern content-addressed via the #3125
  phase-2 CAS path (working precedent: ChatGPT export, 12,092 files
  / ~2.6 GB interned with `ATLAS-EXTRACTS VERIFY OK`), stage via
  `atlas_stage` v1 with per-file export-date/mtime as `updated_at`,
  idempotent restage on content comparison (the same discipline
  `stage_memory_files` already implements for §3b). Delta key: file
  identity + content hash; full re-ingest is the exception per
  #6028. Internal tier by default; secret-tier transcripts are
  `secret-tier-held` until the local embedder route (#6059) exists.
- **Owner issue:** #9097 (this inventory is its acceptance item 1).
  **No connector issue exists yet for chats** — filing it is S7's
  connector-filings index (acceptance item 2); the issue must cite
  this section's store + recount steps.

#### 3b. Memory tree (MEMORY.md, topic files, daily logs)

- **Store:** the laptop memory tree (design
  `pkgs/atlas-search/docs/memory-integration-design-8567.md` §1:
  "The Claude memory tree (`MEMORY.md`, topic files, daily logs)";
  research §2.3: `~/MEMORY.md`, `~/memory/**`; §2.7:
  `~/memory/topics/**`). The connector scans a tree root for every
  `*.md` file in sorted tree-relative order.
- **Connector: BUILT.** PR #14521 (merged) — "stage fleet memory
  files into fleet-memory unit (#8626)": `scan_memory_files` +
  `stage_memory_files`
  (`pkgs/atlas-search/crates/atlas-core/src/memory.rs`), one
  `items` row plus its `chunks_raw` per markdown file, the file's
  mtime as `updated_at`, replay-safe re-staging on text/mtime
  comparison. Registry corpus `fleet-memory`, owner recorded as
  `muse`, Tier::Internal (design §1 corpus table +
  `MEMORY_CORPORA`). Sibling #8622 slice-1a connector (agent
  memory, `agent-memory` unit, owner `openclaw`): PR #13319, plus
  replay-safe #14024 and native LanceDB reader #15767.
- **Fresh volume:** **UNVERIFIED in this slice** — no laptop read
  run (this lane's seat does not hold Drew's laptop home).
  Recount on the laptop:
  `find ~/memory -name '*.md' | wc -l; du -sh ~/memory; ls -la ~/MEMORY.md`
  with `measured_at`.
- **Current mechanism:** manual connector runs (Atlas-wide current
  state per #9097: manual/script-driven; the only schedule is the
  daily backup timer).
- **Target mechanism:** scheduled sweep over the tree root on file
  mtime (mtime is already the connector's `updated_at`, so each
  poll is incremental by construction) + the #7969 runner once it
  lands; internal tier.
- **Owner issue:** #8626 (CLOSED 2026-11-25; fleet-memory half
  landed via #14521; sibling corpus connectors zettelkasten #14594,
  repo-docs #14652, research-reports #14872 — all merged). #8622
  (CLOSED 2026-11-24) owns the agent-memory connector. #9097 owns
  the inventory acceptance.

#### 3c. Artifacts / documents produced for Drew

- **Store:** UNVERIFIED as a separate store — no platform-side
  artifact location identified in this slice. Artifacts that land
  as files in the memory tree or repo doc trees are swept with
  those corpora (§3b / #8626 repo-docs); anything platform-side
  only rides the §3a export-drop path once it exists.
- **Fresh volume / mechanism:** UNVERIFIED / none standalone.
  Recount: inventory platform-side artifact locations on the
  laptop; if a location holds Drew's documents outside the two
  paths above, it gets its own store entry and connector issue
  via S7.
- **Owner issue:** #9097; connector filing (if a standalone store
  is found) via S7's index.

### Group 4 — OpenCode sessions + data (S4)

Verified 2026-12-03 against `origin/main` in developing-today/code and
by read-only queries on the laptop's stores (S4 slice, lane 7). Every
query opened the database with `mode=ro` and `PRAGMA query_only`; no
store was copied. Times are the laptop's UTC clock at
2026-12-03T03:07Z. No slice edits outside this section.

#### 4a. OpenCode session store

- **Store:** `~/.local/share/opencode/opencode.db` (SQLite, WAL mode,
  written live by the OpenCode server). On-disk size **49.4 GB**
  (`opencode.db`, 49,444,225,024 bytes) plus a 17.6 MB WAL. Two table
  generations sit in the one file, as the adapter header says:
  `session_v2` + `session_message` (authoritative) and the legacy
  `session` / `message` / `part` tables. A second `session_part` table
  also exists.
- **Fresh volume (measured 2026-12-03T03:07Z):**
  - `session_v2`: **43,694** sessions (exact `count(*)`), created
    2026-01-18 to 2026-12-02. 41,418 of them were created in
    November 2026.
  - `session_message`: about **1.22 million** rows. This is
    `max(rowid)`, an upper bound, because a full `count(*)` over the
    49 GB file was not run on a live laptop.
  - Legacy `session`: 515 sessions, of which **7** have no `session_v2`
    row (the adapter's legacy fallback covers them). Legacy `message`
    and `part` are about 55k and 192k rows (`max(rowid)`).
  - Rate, last 7 days: 179,731 `session_message` rows, 491 MB of raw
    message JSON. Of the assistant content parts in that window,
    visible `text` is 1.2 MB, readable reasoning text 2.2 MB, and tool
    parts 210 MB.
  - Session token totals (`session_v2`): 227 million output tokens and
    251 million reasoning tokens. 33,976 of the 43,694 sessions report
    reasoning tokens.
- **Legacy JSON layout:** `~/.local/share/opencode/storage/` (3.1 GB).
  `message/` and `session/` hold a handful of entries, `part/` is 51 MB,
  and `session_diff/` is 3.0 GB of per-session file diffs (newest
  2026-09-01). `storage/session.db` is an empty file. The adapter reads
  this layout only when `opencode.db` is absent, so it is not read on
  this laptop. The diffs are code-change data, not conversation, and
  stay out of this source (repo history already covers code).
- **Other file:** `opencode-local.db` (14 MB) holds 3 `session_v2`
  rows, the newest from 2026-11-05. It is negligible and needs no
  connector; a recount should still list it.
- **Connector: BUILT, manual.**
  `pkgs/atlas-search/crates/atlas-core/src/opencode.rs` (#14162)
  ports `adapt_opencode` from `atlas-ingest.py`: it opens the file
  read-only, prefers the v2 tables, falls back to legacy for
  textless ids, keeps `user` / `assistant` roles, and stages **only
  `type=text` parts** through `session_stage`. Reasoning, tool and
  step parts are skipped. It runs by hand; nothing schedules it.
- **Current mechanism:** manual runs (the Atlas-wide state #9097
  records). The founding corpus count (18,325 sessions, 2026-10-31)
  predates the November growth above, so the store now holds more than
  twice that anchor in OpenCode sessions alone.
- **Decided mechanism (S4 decides here): scheduled sweep, not a
  hook.** A session-close hook cannot be built on the event stream:
  the 2.x event vocabulary has no native `session.idle`; busy and idle
  are synthesized from `execution.*` events (OpenCode event-system
  research, `doc/2026-11-24T02-09-40Z_research_opencode-research/`).
  The store itself, though, persists a terminal marker:
  `session_v2.time_idle` and `idle_outcome` (`succeeded` 32,374,
  `failed` 10,066, `interrupted` 291, null 963). The sweep therefore:
  1. Reads new rows through the indexed
     `session_message.time_created` with a stored cursor, and collects
     their session ids.
  2. Stages a session once it is finalized for the #6019 session-logs
     class: `time_idle` is set and no message is newer than it. Busy
     sessions are held (`Hold(None)` in `sweep.rs`), as the design
     says.
  3. Restages on content comparison, so a session that wakes again is
     replay-safe.

  **`session_v2.time_updated` must not be the delta key.** In the last
  7 days it moved on 39,928 sessions, and 39,081 of those are archived,
  which shows bulk archive passes touching rows with no new
  conversation. The message-level cursor avoids re-staging them.
  Delta key: session id plus its highest `seq`. Internal tier by
  default; secret-tier sessions stay `secret-tier-held` until the
  #6059 local embedder route exists.

- **Owner issue:** #9097 (this inventory). The adapter's issue is
  #14162. **No sweep-connector issue exists yet** for running the
  adapter on a cursor; filing it is S7's job, and it must cite this
  section.

#### 4b. OpenChamber data

- **Store:** OpenChamber is a UI over the same OpenCode store (adapter
  header), so its sessions are §4a's sessions. Its own directory,
  `~/.config/openchamber/` (3.3 GB), holds one large file:
  `message-search.sqlite` (2.7 GB). That file is OpenChamber's
  **derived search index** over OpenCode messages: 37,275 sessions,
  about 720k message rows (`max(rowid)`), with per-session sync
  cursors, an FTS table, and a `meta.reasoning = 1` flag. In the last
  7 days it holds 31,229 assistant, 45,500 reasoning and 4,522 user
  rows.
- **Decision:** **not a source.** Ingesting the derived index would
  double-count §4a and import OpenChamber's own text splitting. The
  rest of the directory is app state and settings (preferences,
  queues, credentials files, `chats/` empty, `goals/` 36 KB): no
  corpus value. Any of it that later proves worth keeping is S6's
  disposition. Credential files are never a source.
- **Owner issue:** #9097.

#### 4c. Thinking traces: investigation and recommendation

#9097 asks for an explicit decision on ingesting thinking traces, with
volume, value and classification. Measured on the 7-day window above
(18,085 assistant reasoning parts):

- **What a reasoning part holds.** Each is `{type, text, time, state}`.
  By bytes, 96.5% of it is `state.reasoningEncryptedContent` (50.0 MB):
  provider-encrypted reasoning that cannot be read or searched.
  The rest is `state.itemId` (0.9 MB), `time`, small
  `reasoningDetails` / `reasoningField` / `signature` values, and the
  readable `text` (2.2 MB).
- **Readable volume.** The readable reasoning text is about 1.85 times
  the visible assistant text in the same window (2.2 MB against
  1.2 MB). 5,043 parts (28%) have empty text: they are encrypted-only.
  By provider label, the readable text is concentrated in a few
  routes: `nvidia` 1.69 MB, `_openai.main` 0.33 MB, smaller amounts
  elsewhere; the `_muse` and `_claude` routes carry none.
- **Value.** Readable reasoning carries the "why" behind a decision
  (rejected options, what a tool result meant), which the visible
  answer often drops. That fits the session-logs question (_what was
  decided/done, and what evidence supports it?_). It also repeats tool
  output and drafts that the final answer superseded, so it is noisier
  per byte.
- **Classification.** Reasoning restates tool output more freely than
  the final answer does, including file contents and environment
  values a tool printed. It is the likeliest place in a session for a
  secret to surface. It must pass the boundary and secret scan before
  staging, take the session's tier or stricter, and never appear on a
  public surface (workstream D disclosure contexts).

**Recommendation:**

1. Never ingest `reasoningEncryptedContent`, `signature`, `itemId` or
   other opaque provider state. They have no search value and are
   96% of the bytes.
2. Ingest readable reasoning `text` as its **own chunk kind**
   (`reasoning`), kept apart from the assistant's visible text, and
   **excluded from default search results**. A caller opts in through a
   corpus or kind filter (workstream A's filter surface). This keeps
   default answers to what was actually said, while the reasoning
   stays findable when someone asks why.
3. Run the secret scan on every reasoning chunk. A hit holds the
   chunk as `secret-tier-held`, never as an internal chunk.
4. Sequence it after the §4a sweep runs for visible text. Adding the
   kind loosens the session-logs inclusion test, which the #6019
   design gates on human approval. So this is a recommendation for
   that approval, not a change that ships on its own.

---

### Group 5 — ID objects (S5)

Verified 2026-12-03 against `origin/main` in developing-today/code and
by unprivileged reads on the laptop (S5 slice, lane 7). No slice edits
outside this section. Scope per #9097 item 5: ID objects _into_ Atlas.
That is the reverse of the designed Atlas-to-ID publication line
(#6062, projectors #11182 to #11186). The end state in #9109 Part C
(automatic vectorization feeding ID's own search) is ID-side work and
is not this connector.

#### 5a. Native node stores (redb + iroh blobs)

- **Store:** an `id serve` node keeps its state in its working
  directory: `events.redb` (the signed event log,
  `pkgs/id/crates/id-store/src/event_types.rs`), `.identity.redb`
  (identity registry, `id-cli` `serve.rs`), `.default-home.redb`
  (default home store, `id-store/src/default_home_store.rs`) and the
  iroh blob store (`.iroh-store`, `.iroh-meta`). The laptop runs one
  such node: `id-primary.service`, from the NixOS module
  `pkgs/id/nix/id-module.nix` (`DynamicUser`, `StateDirectory`
  `id-primary`), started 2026-12-02 17:32 CST with `--web --world`.
  Its state lives in `/var/lib/private/id-primary`.
- **Fresh volume:** **UNVERIFIED in this slice.** The state directory
  belongs to the service's dynamic user and is readable only with root,
  which this lane does not use. Recount on the laptop, as root:
  `du -sh /var/lib/private/id-primary; ls -la /var/lib/private/id-primary`
  with `measured_at`, then the event count from the store's own chain
  rows (below).
- **Other node directories:** `~/id-demo-data` (844 KB, last written
  2026-10-29) is a demo node with `.identity.redb`, an `events/`
  directory and `groups.jsonl`. It is test data with no corpus value;
  a recount lists it and nothing ingests it. Scratch probe
  directories under `~/tmp` hold only keys and locks.
- **Connector:** **none.** Atlas has only the opposite direction
  (`atlas-core/src/id_projection.rs`, #11183).
- **Decided mechanism (S5 decides here): tail the event log, not a
  file sweep.** The event store is already an append-only change feed:
  every author has a chain row (next sequence number and head hash),
  `EventStore::chains()` lists them, and
  `EventStore::event(author, seq)` reads one event. The connector
  keeps one cursor per author
  (the last sequence it staged) and reads forward from it, so each run
  is incremental by construction and replay-safe by event hash. It
  opens the store read-only on a schedule, or reads through the node's
  own API once one serves ranges, because the running service holds
  the redb file open. `prune_behind_cut` can drop events behind a
  cut: a cursor older than the cut records the gap as a gap and never
  invents the missing events. Blob bytes are staged only when an event
  references them and they pass the usefulness filter; the blob store
  is never swept on its own.
- **What may be staged (the gate on this source):** ID objects belong
  to their authors and groups, and Atlas is an internal corpus. So the
  connector stages only events authored by Drew's own identities, plus
  events in groups whose roster is Drew's alone, until per-reader
  visibility of derived search results is defined (#13583, OPEN). A
  group with any other member stays out, whatever its tier. Widening
  that rule is a new inclusion test, which #6019 gates on human
  approval.
- **Owner issue:** #9097. **No connector issue exists yet**; filing it
  is S7's job, and it must cite this section and #13583.

#### 5b. Turso / libSQL ID databases

- **Store:** `turso-libsql-http` is a supported ID record-store profile
  for hosted placements (`pkgs/id/book/research/store.md`, #9082;
  placement decision #5681). **No ID database on Turso is named
  anywhere in the repo** (no `libsql://` or `*.turso.io` address for
  ID), and none was found in this slice.
- **Decision:** no source today. When one is provisioned, it gets its
  own entry here and is read through the same event-log cursor as
  §5a, because the record profile carries the same chains.

#### 5c. Hosted stores (D1, Durable Objects, R2)

- **Store:** `pkgs/id/hosted-worker/wrangler.toml` binds a D1
  registry (`id-hosted-tenancy`), per-user and per-tenant Durable
  Objects, and one R2 bucket per jurisdiction. Its header says the
  config is for local development only and that deployment waits on
  account gates. Those gate issues (#2285, #3403) are now closed, so
  whether a deployment exists was **not verified** in this slice (no
  Cloudflare account read).
- **Decision:** no source until a deployment holds tenant data. Hosted
  tenants are other people's data by design, so the §5a ownership rule
  applies with no exception: only Drew's own tenant would be eligible,
  and only after #13583.

---

### Group 6 — Inventory-pass extras (S6)

Verified 2026-12-03 against `origin/main` in developing-today/code and
the live issue states (S6 slice, lane 7). No slice edits outside this
section. #9097 item 6 asks for a hunt for sources the first five groups
missed. Each candidate gets one disposition: **covered** (a connector
exists or another group owns it), **connector needed** (S7 files the
issue), **decision needed** (Drew decides before any connector), or
**not a source**.

| Candidate                                               | Disposition      | Where it stands                                                                                                                                                                                                                                                                                                        |
| ------------------------------------------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Notes / zettel vaults                                   | covered          | Zettelkasten connector `atlas-core/src/notes.rs`, PR #14594 (merged, #8626). Manual runs; the §3b sweep shape (file mtime as `updated_at`) applies unchanged.                                                                                                                                                          |
| Research reports in the repo                            | covered          | `atlas-core/src/reports.rs`, PR #14872 (merged, #8626). Repo docs: `repo_docs.rs`, PR #14652 (merged).                                                                                                                                                                                                                 |
| Fleet Reports Space records and PM-stack report pages   | connector needed | The reporting design names the Space's 17 streams (`recordReport` plus a fallback JSONL), and `pkgs/reports-index/` is a derived index over the report records, not a store. The ingest itself is C8, #9576 (OPEN, `status/blocked`). S7 links #9576 as this source's connector issue rather than filing a second one. |
| Ask-ledger                                              | not a source     | `atlas-ask-ledger` is a Turso database of ask exports, queries and usage counters, with 20 rows at the 2026-11-23 migration audit. It records Atlas's own use, so ingesting it would feed Atlas its own queries. Workstream G (#9099) already owns query history as data.                                              |
| Quota and burn records                                  | covered by §1b   | They live in the `fleet-platform` PM store (quota family, PM-stack data-stores chapter), which §1b inventories. They belong to the #6019 statistics class: stage period rollups, never raw counter rows.                                                                                                               |
| Laptop state stores (lane and plan JSON files, ledgers) | not a source     | Small operational state files beside the agents' stores. Live state is read live, never from a corpus (#9101, item 1), and their decisions already reach Atlas through the sessions and issues that made them.                                                                                                         |
| Gmail                                                   | decision needed  | No connector. The 2026-11-23 research records Drew's 2026-11-22 order pausing Gmail background reads. Any mail ingest needs that order lifted and a tier decision first.                                                                                                                                               |
| Google Drive and Docs                                   | decision needed  | Not in #9097's list and no design on record. Drew's own documents are private by default, so whether they enter the corpus, and at which tier, is Drew's call before a connector.                                                                                                                                      |
| Slack                                                   | connector needed | The #6019 chat-logs class already defines it: hourly sweep over the export delta, a channel allowlist approved per channel by a human, bot and heartbeat posts excluded. No connector issue exists.                                                                                                                    |
| CI run history                                          | connector needed | Statistics class: per-day rollups by workflow, and failure summaries that link the run, which feed C8's error-driven boosts (#9576). Never raw logs.                                                                                                                                                                   |
| Other Turso databases in the estate (50 on 2026-11-23)  | covered or none  | Queue and PM stores are §1; ID databases are §5; Atlas's own shards are the corpus itself. The PM-stack data-stores chapter names every other database and its role. This slice did not open those databases; a later pass that finds conversation or decision text in one gives it its own row.                       |

**Also found: a Claude export adapter.** `atlas-core/src/claude_export.rs`
(added 2026-11-29, #14162) stages a Claude data export's
`conversations.json`. It postdates §3a's 2026-11-28 code check, which
found no Claude-session reader. §3a's export-drop sweep can use this
adapter, so the S7 connector issue for chats should cite it.

- **Owner issue:** #9097. The three "connector needed" rows and the
  OpenCode and ID connectors from §4 and §5 are S7's filings index.
  The two "decision needed" rows go to Drew in #9091's open-questions
  batch, not to a connector issue.

---

### Group 7 — Continuous-update design + connector filings index (S7)

Verified 2026-12-03 against `origin/main` and the live issue states (S7
slice, lane 7). No slice edits outside this section. It closes #9097's
acceptance items 2 and 3.

**The continuous-update design** is
[`doc/2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/note.md`](2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/note.md).
In short: each source's sweep is its only write path; hooks only write a
nudge that starts the sweep early; and the corpus-change signal for caches is
`corpus_watermark`, which only a promote moves (A4). Source cursors stay on
the ingestion side.

**The recount procedure is promoted** to the living
[corpus recount runbook](living/atlas-corpus-recount-runbook.md), which keeps
S1's steps 1–6 and adds the recount commands from §§2–5. The "Recount
procedure" section above stays as S1 wrote it, as the record of where the
runbook came from. The runbook is the copy to update.

**Connector filings index.** Every "connector needed" note in §§1–6 maps to
one issue. Each new issue has its own acceptance criteria and is a native
sub-issue of #9097.

| Source (section)                                 | Connector issue                   | State                       |
| ------------------------------------------------ | --------------------------------- | --------------------------- |
| Fleet-queue data (§1a)                           | #18759 (E1)                       | filed                       |
| PM-stack data (§1b)                              | #18760 (E2)                       | filed                       |
| GitHub comments (§2)                             | #6023                             | linked, closed (feed built) |
| GitHub bodies, commits and files (§2)            | #18761 (E3)                       | filed                       |
| Muse and Claude chats (§3a)                      | #18762 (E4), adapters from #14162 | filed                       |
| Memory tree, notes, repo docs, reports (§3b, §6) | #8626, #8622                      | linked, closed (built)      |
| Artifacts (§3c)                                  | none: ride §3b and §3a            | no separate store found     |
| OpenCode sessions (§4a)                          | #18763 (E5), adapter from #14162  | filed                       |
| OpenCode reasoning text (§4c)                    | none: a decision, not a connector | goes to #9091's batch       |
| ID event log (§5a)                               | #18764 (E6), gated on #13583      | filed                       |
| Turso ID databases and hosted stores (§5b, §5c)  | none until one holds data         | no source today             |
| Fleet Reports Space and report pages (§6)        | #9576, #12304                     | linked, open                |
| Slack (§6)                                       | #18765 (E7)                       | filed                       |
| CI run history (§6)                              | #18766 (E8)                       | built (`ci_history.rs`)     |
| Gmail, Drive (§6)                                | none: a decision, not a connector | goes to #9091's batch       |
| Hook nudges and census (design §2, §5)           | #18767 (E9), #18768 (E10)         | filed                       |

- **Owner issue:** #9097. Turning any schedule on stays Drew's decision on
  #7969; the design's §7 lists every gated decision for #9091's
  open-questions batch.

---

## Verification log (this slice)

- 2026-11-24: `gh issue view 9097` (OPEN, labels kind/feature task/small-fix
  status/blocked queue/blocked work/assigned priority/normal effort/l
  status/triaged epic/atlas-program, acceptance unchecked); #8983 program home
  confirmed via #9097 body refs.
- 2026-11-24: tree reads on `origin/main` — `turso_queue.rs` header (fleet-queue
  DB identity, table set, broker-only backend), `turso_queue/` module list,
  `core.rs` DDL table names; `pm-stack/aggregator/` (read-mostly projection,
  own comment/alert/decision-event stores), `pm-stack/projector/README.md`
  (webhook + reconcile + link registry + views), `planning/roadmaps/pm-stack.md`
  (Kaneo / Pad / Grist mirror / aggregator roles), `infra/fleet-queue-backup/`
  (D1 copy + Turso home, queue = coordination only).
- 2026-11-24: live `fleet queue health` + `fleet queue list` via the broker —
  per-queue totals recorded in §1a. Per-table Turso counts, aggregator/Kaneo/
  Grist/projector credentialed counts: NOT run (need store credentials) —
  recorded as UNVERIFIED with exact commands in §3, per the "never assumed"
  rule.
- Prior art cited, not duplicated: #6019 operations design (§§2–6: source
  classes, delta→filter→land→promote pipeline, guardrails, plan ceiling,
  runbook); 2026-11-23 Atlas sources/consumers research (§2.1 item-1 holder
  - status "no connector built", §2.7 candidates, §4 gates).

## Wave 5 Cross-Programme & Live Surface Addendum (2026-12-20)

- **Programme Status & Census Ledger:** [`doc/living/program-status-tracker/README.md`](living/program-status-tracker/README.md) · [`census-verification-ledger.md`](living/program-status-tracker/census-verification-ledger.md)
- **Research Catalog (34 entries):** [`doc/living/research-catalog/README.md`](living/research-catalog/README.md) (Root Epic `#28659`, BM25 + `[[` bridge `#28661`, `agent-fs`/`llm-wiki` spike `#28663`, research `#28664`–`#28669`)
- **ROC Arcade Program & Per-Game Docs (298 indexed):** [`doc/roc-arcade-program/games/INDEX.md`](roc-arcade-program/games/INDEX.md) (`#28437`, `#28438`, `#28443`–`#28455`, `#28315`–`#28324`, `#28140`, `#28142`)
- **Drive Exchange & Batch Automation:** `#20785`, Root Epic `#28658`, CI-gate runner `#28662`, Wave 4 tracking `#28687`, Sheet `1Nt3NcbIgpsjPsOHOC1UAJJxxB-4P8PrC045BAddBIHE`
- **Live Cloudflare / Fleet Surfaces:**
  - `https://id-launchpad.developing-today.workers.dev` (HTTP 200 @ `1231b38d`)
  - `https://id-hosted-worker.developing-today.workers.dev` (HTTP 503 fail-closed, D1 `daf46d3c-3961-4ed7-8318-cf0bec6d2294`, GHA `50694208149`/`50694568454`, `#27686`, `#28660`)
  - `https://id-explorer.developing-today.workers.dev` (Access-gated)
  - Related: `#27657`, `#27692`, `#25896`, `#25900` (closed via `#28651`), `#25907` (landed via `#28652`), `#13926`, `#8805`
