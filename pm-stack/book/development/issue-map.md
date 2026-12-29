# Project Management: prioritised issue map and dependency map

## December 24 PM Stack inventory

**198 core issues and 237 broad issues were open at 2026-12-24 22:10 UTC.** The [full PM Stack inventory](issue-map-2026-12-24.json) gives titles, links, priority, membership, parent, queue status and native blockers for each open issue. Use it for current work. The November 30 tracker tables and December 15 filing counts below are historical.

| Scope                  | Open Nov 30 | Open Dec 24 | High / normal / low | Internal open dependencies | All open dependencies into scope |
| ---------------------- | ----------: | ----------: | ------------------- | -------------------------: | -------------------------------: |
| Strict `epic/pm-stack` |         161 |         134 | 21 / 103 / 10       |                        113 |                              118 |
| Core                   |         238 |         198 | 44 / 135 / 19       |                        134 |                              139 |
| Broad                  |         285 |         237 | 51 / 159 / 27       |                        146 |                              147 |

The core union includes the seven PM labels listed in the November scope table, titles containing `pm-orchestration` or starting with `CF-` followed by digits, and [#13844](https://github.com/developing-today/code/issues/13844), [#13871](https://github.com/developing-today/code/issues/13871), [#14866](https://github.com/developing-today/code/issues/14866). Broad adds 39 issues carrying `epic/fleet-orchestration`. No broad issue has critical priority. [#14866](https://github.com/developing-today/code/issues/14866) now has high priority. The only open blocker outside the broad union is [#21729](https://github.com/developing-today/code/issues/21729) blocking [#9990](https://github.com/developing-today/code/issues/9990).

### Changes that affect pickup

- [#18656](https://github.com/developing-today/code/issues/18656) depends on [#1672](https://github.com/developing-today/code/issues/1672) and [#6972](https://github.com/developing-today/code/issues/6972). Both blockers are in the Fleet portion of the broad union.
- [#19542](https://github.com/developing-today/code/issues/19542) covers hosted identity wiring, with [#19854](https://github.com/developing-today/code/issues/19854) as a child. [#19596](https://github.com/developing-today/code/issues/19596) and [#19598](https://github.com/developing-today/code/issues/19598) cover recurring ingestion and link-aware ranking. [#19822](https://github.com/developing-today/code/issues/19822) covers a satellite-board writer change and rollback.
- [#730](https://github.com/developing-today/code/issues/730), [#1149](https://github.com/developing-today/code/issues/1149), [#1224](https://github.com/developing-today/code/issues/1224), [#1234](https://github.com/developing-today/code/issues/1234), [#1253](https://github.com/developing-today/code/issues/1253), [#1255](https://github.com/developing-today/code/issues/1255) have closed. Of the 22 open children under closed parents, 19 belong to [#1234](https://github.com/developing-today/code/issues/1234), two to [#1253](https://github.com/developing-today/code/issues/1253) and one to [#9206](https://github.com/developing-today/code/issues/9206). The inventory lists every child and parent pair.

### Selected open prerequisites

Arrows run from prerequisite to dependent. This diagram shows every open prerequisite for hosted close-out [#14952](https://github.com/developing-today/code/issues/14952) and identity integration [#13416](https://github.com/developing-today/code/issues/13416), including the intermediate dependencies.

```mermaid
flowchart LR
  P14944["#14944 Front door"] --> P14946["#14946 Interactive surfaces"]
  P14945["#14945 Read surfaces"] --> P14946
  P14945 --> P14947["#14947 Indexed projections"]
  P14944 --> P14952["#14952 Tier drills and close-out"]
  P14945 --> P14952
  P14946 --> P14952
  P14947 --> P14952
  P13411["#13411 GitHub login"] --> P13415["#13415 Account linking"]
  P13411 --> P13416["#13416 Consumer integration"]
  P13414["#13414 Microsoft login"] --> P13416
  P13415 --> P13416
```

The same paginated GitHub GraphQL read covered all 1,733 open issues in `developing-today/code`. Its 252 open native blocker links admitted a complete topological order with zero cycles. The [graph evidence](../../../pkgs/id/book/research/evidence/current-issues-2026-12-24.json) records every node and edge. The [ID chapter](../../../pkgs/id/book/research/current-issue-map.md#astra-sweep-progress) tracks the remaining 12 Astra filings.

## November 30 baseline

**Snapshot: `2026-11-30T10:27Z` (fully paginated live GitHub GraphQL census of `developing-today/code`).** At this snapshot, `developing-today/code` holds **`748` open issues** repo-wide (`238` Core PM-Stack open issues; `285` Broad PM-Stack open issues including `47` `epic/fleet-orchestration` issues; `161` strict `epic/pm-stack`). Across the Broad PM-Stack union, GraphQL records **`194` internal open→open native `blockedBy` edges** (`200` total open blockers targeting Broad PM-Stack), **`0` cycles**, and **`0` cross-repo native edges**. Issue states move daily; read the live issue and its newest comments before acting on any row below.

See [High-level roadmap](high-level-roadmap.md) for the Code Book tier placement, [PM stack research and implementation roadmap](program-roadmap.md) for the design register and architectural supersedence record, and [The forks programme dependency map](../opencode-openchamber/dependency-map.md) for the sister-repository issue maps (`opencode`, `openchamber`, `darwin-nix`, `hatch`).

## Astra backlog sweep note (`2026-12-15`)

On `2026-12-15` the Astra backlog sweep filed **288 new issues** repo-wide under Focus Epic [#20785](https://github.com/developing-today/code/issues/20785), across six wave sub-epics: games-puzzle [#25987](https://github.com/developing-today/code/issues/25987) (55 children), games-arcade [#25988](https://github.com/developing-today/code/issues/25988) (44), utilities [#25989](https://github.com/developing-today/code/issues/25989) (72), web [#25990](https://github.com/developing-today/code/issues/25990) (48 sweep children + existing leaf [#23492](https://github.com/developing-today/code/issues/23492)), android [#25991](https://github.com/developing-today/code/issues/25991) (28 sweep children + existing leaf [#22205](https://github.com/developing-today/code/issues/22205)) and substrate [#25992](https://github.com/developing-today/code/issues/25992) (30), plus 11 `effort/m` leaves parented directly to #20785. A Phase 4a wiring pass attached 156 existing issues into the native graph, leaving 1,271 parentless issues as documented residual. Post-sweep `verify-dag`: **2,038 open issues, 0 cycles**. None of the 288 sweep issues is PM-Stack-scoped, so this map's per-issue rows are unchanged; this dated summary entry is the sweep's record here. The full rollup is in the [ID current issue map](../../../pkgs/id/book/research/current-issue-map.md#december-15-astra-backlog-sweep-2026-12-15).

## Scope and priority summary (`2026-11-30T10:27Z`)

| Scope definition                                   | Live open | Priority breakdown                                                             | Notes                                                                                                                                                                                                                                                                                      |
| -------------------------------------------------- | --------: | ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Total `developing-today/code` open**             |   **748** | —                                                                              | Down from `768` at `2026-11-30T03:17Z`                                                                                                                                                                                                                                                     |
| **Strict `epic/pm-stack`**                         |   **161** | —                                                                              | Direct `epic/pm-stack` label only                                                                                                                                                                                                                                                          |
| **Core PM-Stack union (enumerated in full below)** |   **238** | `critical`: **1** (`#14866`), `high`: **63**, `normal`: **150**, `low`: **24** | `epic/pm-stack` (161) ∪ `app/pm-stack` (170) ∪ `epic/opencode-platform` (21) ∪ `epic/turso-cloudflare` (15) ∪ `epic/pm-stack-coherence` (5) ∪ `epic/pm-stack-maintenance` (4) ∪ `roadmap/pm-stack` (1) ∪ `pm-orchestration` title (70) ∪ `#14866`/CF-* family (17) ∪ `#13844`/`#13871` (2) |
| **Broad PM-Stack domain union**                    |   **285** | `critical`: **1** (`#14866`), `high`: **73**, `normal`: **176**, `low`: **35** | Core PM-Stack (238) + `epic/fleet-orchestration` (47; primary ownership in [Fleet high-level roadmap](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html))                                                                                                  |

## Retired / closed programme trackers and settled references

| Slice                                                                                                                                                                               | State at the snapshot, per the programme's comments on #13900                                                                                             |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| PM-SURVEY: the stack's real surface, from the code                                                                                                                                  | Complete. 60 primary pages and routes, 36 components, question sets F1–F8, disagreements D1–D14                                                           |
| PM-CENSUS: the coverage ledger                                                                                                                                                      | Posted. The worker and Turso census above                                                                                                                 |
| TURSO-SETTLE: the ledger's 50-against-52 count discrepancy                                                                                                                          | Resolved. A live `turso db list` returned exactly 50; the audit's internal-shard figure was the sole error                                                |
| LLM-EVIDENCE: the dated evidence pack for the LLM-plans chapters                                                                                                                    | Complete. 30 plan rows, 6 tier rows, 16 evidence items, every figure dated at its source                                                                  |
| Writing lanes: the book's chapters, section by section                                                                                                                              | In progress at the snapshot. This chapter is one lane's output                                                                                            |
| Sidelines: the mcpx door Worker chapter for the mcpx book; the commander door and bridge coverage for the fleet book                                                                | Assigned in the programme body; the gaps they close are named in the ledger                                                                               |
| Placement and deploy: the book at `pm-stack/book/` with `pm-stack/book.toml`, a flake output and build workflow in the fleet book's shape, and a subpath in the single Pages deploy | Recorded in the programme's placement correction and skeleton. The book's guessed placement in the issue body, `pkgs/pm-stack/docs/`, is superseded (D15) |
| The Project Management Space                                                                                                                                                        | After the book lands, per the programme body. Not started at the snapshot                                                                                 |

The previous `2026-11-23` edition of this chapter cited `28` `code#N` references, of which `18` (`64.3%`) are now closed issues or merged PRs. None of the items below is active; they are recorded here with exact closure dates so zero closed trackers are presented as open work:

| Ref                                                                                               | Type   | Final state & date (UTC)               | Summary & successor                                                                                                             |
| ------------------------------------------------------------------------------------------------- | ------ | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `#13900`                                                                                          | Issue  | **CLOSED `2026-11-24T02:09:25Z`**      | PM Book programme tracker; standing freshness now governed by [Keeping this book current](keeping-this-book-current.md)         |
| `#13905`                                                                                          | Issue  | **CLOSED `2026-11-26T23:54:51Z`**      | Code Book + Lab Book programme tracker; all seven books deployed                                                                |
| `#8569`                                                                                           | Issue  | **CLOSED `2026-11-23T17:37:22Z`**      | Notifications Phase 2; relay deployment now under `#14950` (`CF-10`) & `#14084`; Phase 3 consolidation is `#8570`               |
| `#13895`                                                                                          | Issue  | **CLOSED `2026-11-24T01:22:56Z`**      | Bridge class/name notes, wake signal, Archer hook (Fleet book owns bridge coverage; `#14951` `CF-11` tracks hosted bridge door) |
| `#13907`                                                                                          | Issue  | **CLOSED `2026-11-25T19:05:14Z`**      | `fleet bridge` send/get/inbox/watch CLI                                                                                         |
| `#6815`                                                                                           | Issue  | **CLOSED `2026-11-23`**                | First four canonical aggregator stores; follow-on cutover is `#15008` → `#3989`/`#6816`                                         |
| `#9335`                                                                                           | Issue  | **CLOSED `2026-11-24`**                | Decision Sets v2 acceptance                                                                                                     |
| `#13873`                                                                                          | Issue  | **CLOSED `2026-11-24`**                | AUDIT-7 initial packet generation; umbrella `#13871` remains OPEN                                                               |
| `#14941`                                                                                          | Issue  | **CLOSED `2026-11-25T11:17:32Z`**      | `CF-1` (`#14866`): Workers versions deploy standard                                                                             |
| `#14948`                                                                                          | Issue  | **CLOSED `2026-11-25T09:24:00Z`**      | `CF-8` (`#14866`): beside-products at the tunnel tier (M8)                                                                      |
| `#3286`                                                                                           | Issue  | **CLOSED `2026-11-25T02:25:18Z`**      | OpenCode platform item; replaced by open `#730`, `#1234`, `#2841`                                                               |
| `#9443`                                                                                           | Issue  | **CLOSED `2026-11-30T09:12:55Z`**      | Former #2 `pm-orchestration` root (hard dependency DAG cycle-safe mutation; previously blocked 48 transitive)                   |
| `#9491`                                                                                           | Issue  | **CLOSED `2026-11-30T09:12:45Z`**      | Former #3 `pm-orchestration` root (pure reference selector; promoted `#9440` to live root #2)                                   |
| `#9084`                                                                                           | Issue  | **CLOSED `2026-11-30T05:13:03Z`**      | Content-addressed media/data plane — R2 dedup                                                                                   |
| `#17071`                                                                                          | Issue  | **CLOSED `2026-11-30T05:55:35Z`**      | Unified P0–P3 playbook tracker (merged via PR `#17073`)                                                                         |
| `#17084`                                                                                          | Issue  | **CLOSED `2026-11-30T06:33:58Z`**      | Apply edge-recorded decision answers on return (merged via PR `#17101`)                                                         |
| `#13501`                                                                                          | Issue  | **CLOSED `2026-11-30T06:34:24Z`**      | Seal kept screen copies in the Worker's cache                                                                                   |
| `#1134`, `#1183`, `#1198`, `#1258`, `#1259`, `#1260`, `#1281`, `#1518`, `#1734`, `#2576`, `#8568` | Issues | **CLOSED (`2026-10-30`–`2026-11-17`)** | Earlier coherence, durability, notification Phase 1, and health-lag items from the `2026-11-11` register                        |
| PR `#12032`, PR `#13213`, PR `#13845`                                                             | PRs    | **MERGED (`2026-11-20`–`2026-11-23`)** | Message bridge v1, `fleet bridge --help`, and `#13844` Turso-to-D1 audit design record                                          |

## Prioritised live issue map (all 238 Core PM-Stack open issues)

Every open issue in the `238`-issue Core PM-Stack union is assigned to exactly one track below (`31 + 72 + 31 + 23 + 13 + 26 + 6 + 36 = 238`), ordered by live priority and dependency criticality.

### Track 1 — `priority/critical` `#14866` (Workers + D1 emergency) & hosted PM platform (31 open)

`priority/critical` **[#14866](https://github.com/developing-today/code/issues/14866)** (_program: move PM Stack, queues, and all unblocked services to Workers + D1 (Cloudflare-first)_, `status:in-review`, `meta/epic`, `app/fleet`) is the highest-priority open programme in PM-Stack. It explicitly **retires** the old Workers aggregator no-go (`program-roadmap.md` P1.12) and **supersedes** `#13844`'s `"fleet-queue stays on Turso"` boundary via `CF-2` (`#14942`) / `CF-2b` (`#14987`) and `CF-5e` (`#15561`).

#### Direct native sub-issues of `#14866` (12 total: 2 CLOSED, 10 OPEN)

| #        | Slice | Live state                | Priority / Status                                         | Native `blockedBy` (open)              | Native `blocking` (open)     | Title                                                                                                                                |
| -------- | ----- | ------------------------- | --------------------------------------------------------- | -------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `#14941` | CF-1  | **CLOSED** (`2026-11-25`) | `high`                                                    | —                                      | —                            | CF-1 (`#14866`): versions deploy standard for all Workers + adoption by hand-deployed Workers _(closed — not counted in open total)_ |
| `#14942` | CF-2  | OPEN                      | `high` · `status/in-progress`                             | —                                      | `#14943`                     | CF-2 (`#14866`): fleet queue live plane — cut over to D1 `fleet-queue`                                                               |
| `#14943` | CF-3  | OPEN                      | `high` · `status/blocked`, `user/review`, `work/assigned` | `#14942`                               | —                            | CF-3 (`#14866`): queue backup/DR retargeted to the D1 plane                                                                          |
| `#14944` | CF-4  | OPEN                      | `high` · `status/in-progress`                             | —                                      | `#14946`, `#14952`           | CF-4 (`#14866`): PM front door + tunnel tier (M1+M3)                                                                                 |
| `#14945` | CF-5  | OPEN                      | `high` · `status/parked`, `queue/parked`                  | — _(prose: `#14084`)_                  | `#14946`, `#14947`, `#14952` | CF-5 (`#14866`): PM hosted read surfaces (M4+M5)                                                                                     |
| `#14946` | CF-6  | OPEN                      | `high` · `status/blocked`, `work/assigned`                | `#14944`, `#14945`                     | `#14952`                     | CF-6 (`#14866`): PM interactive surfaces — attention + answer flows (M6)                                                             |
| `#14947` | CF-7  | OPEN                      | `high` · `status/blocked`, `queue/blocked`                | `#14945`                               | `#14952`                     | CF-7 (`#14866`): PM heavy surfaces over indexed projections (M7)                                                                     |
| `#14948` | CF-8  | **CLOSED** (`2026-11-25`) | `high`                                                    | —                                      | —                            | CF-8 (`#14866`): beside-products at the tunnel tier (M8) _(closed — not counted in open total)_                                      |
| `#14949` | CF-9  | OPEN                      | `high` · `status/blocked`, `queue/blocked`                | — _(prose: `#14107`/`#14863`)_         | —                            | CF-9 (`#14866`): laptop PM edition follows `main` + drift alarm (M2)                                                                 |
| `#14950` | CF-10 | OPEN                      | `high` · `status/in-progress`, `work/assigned`            | —                                      | —                            | CF-10 (`#14866`): `pm-notify` relay — deploy and prove the dead-man's switch                                                         |
| `#14951` | CF-11 | OPEN                      | `high` · `queue/parked`                                   | —                                      | —                            | CF-11 (`#14866`): bridge-adjacent — hosted bridge door live + bridge state backup                                                    |
| `#14952` | CF-12 | OPEN                      | `high` · `status/blocked`, `status/needs-triage`          | `#14944`, `#14945`, `#14946`, `#14947` | —                            | CF-12 (`#14866`): tier drills + programme close-out (M9)                                                                             |

#### Parent `#14866`, 6 open CF-* grandchildren & 14 companion hosted-PM issues (21 open; 31 total in Track 1)

| #        | Priority     | Status                                   | Parent   | Native `blockedBy`             | Native `blocking`            | Title                                                                                                                    |
| -------- | ------------ | ---------------------------------------- | -------- | ------------------------------ | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `#14866` | **critical** | `status:in-review`                       | —        | —                              | —                            | program: move PM Stack, queues, and all unblocked services to Workers + D1 (Cloudflare-first)                            |
| `#14967` | high         | `status/needs-triage`                    | —        | —                              | —                            | CF-5a (`#14945`): M4 decision surfaces hosted at `pm.security.cab`                                                       |
| `#14968` | high         | `status/needs-triage`                    | —        | —                              | —                            | CF-5b (`#14945`): M4 ledger surfaces hosted — `/alerts`, `/notifications`, `/dns`, `/comments`                           |
| `#14969` | high         | `status/in-progress`                     | —        | —                              | `#14970`                     | CF-5c (`#14945`): `pm-service` serving substrate — async tenant store + Worker entry                                     |
| `#14970` | high         | `status/blocked`                         | —        | `#14969`                       | —                            | CF-5d (`#14945`): M5 read waves over tenant-DB projections                                                               |
| `#14987` | high         | `status/blocked`                         | —        | — _(D5)_                       | —                            | CF-2b (`#14942`): broker door-client end-state + live traffic cutover to D1 `fleet-queue`                                |
| `#15561` | high         | `status/in-progress`                     | `#14945` | —                              | —                            | CF-5e (`#14945`): move the push registry tables from `fleet-platform` Turso to D1 `fleet-platform`                       |
| `#14107` | high         | `status/in-progress`                     | —        | —                              | —                            | PM stack: migrate fully to Cloudflare hosting (fallbacks: CF Tunnel, then Tailscale DNS)                                 |
| `#14084` | high         | `status/in-progress`, `status:in-review` | —        | —                              | —                            | PM push unification: one registry, one sender, the Android app as a first-class endpoint                                 |
| `#14059` | high         | `status:in-review`                       | —        | —                              | `#13983`, `#14048`, `#14060` | `pm-aggregator` deployment is 4,687 commits behind `main` — PM apps must follow `main`                                   |
| `#14048` | high         | `status/needs-triage`                    | —        | `#14059`                       | —                            | PM push delivery dark since `2026-11-17`: no push subscriptions registered in alerts store _(D4: missing blocked label)_ |
| `#14060` | high         | `status:in-review`                       | `#12458` | `#14059`, `#16762`             | —                            | `pm-aggregator`: search takes 33s and registry twin ships 6.7 MB _(D4: missing blocked label)_                           |
| `#13983` | normal       | —                                        | —        | `#14059`                       | —                            | pm-stack: standing-set seeding + hourly-job update for decision sets _(D4: missing blocked label)_                       |
| `#13504` | normal       | `status/in-progress`                     | —        | —                              | —                            | PM platform on Cloudflare: what is left _(child `#13501` CLOSED `2026-11-30`)_                                           |
| `#13496` | normal       | `status/in-progress`                     | `#13504` | —                              | —                            | Platform: see and manage the stores (Turso) from the app                                                                 |
| `#13503` | normal       | `status/parked`                          | `#13504` | —                              | —                            | Platform: fold the decision events and the queue's alert into the PM console                                             |
| `#9078`  | normal       | `status:to-do`                           | `#8987`  | —                              | —                            | epic: hosted editions — PM service, ID service, and fleet tool as Cloudflare Workers equivalents                         |
| `#9079`  | normal       | `status:in-review`                       | `#9078`  | —                              | `#9456`, `#9477`             | design(pm-stack): PM service, Workers edition (`5` transitive blocked, depth `5`)                                        |
| `#12829` | normal       | `status/needs-triage`                    | `#9079`  | `#12828` _(CLOSED — D1 stale)_ | —                            | impl(pm-stack): Workers dashboard surfaces — V1 parity list (component A slice 4)                                        |
| `#12831` | normal       | `status/needs-triage`                    | `#9079`  | `#12825` _(CLOSED — D1 stale)_ | —                            | impl(pm-stack): ReconcileDO + writer-of-record lease, laptop lease guard, flip runbook                                   |
| `#12832` | normal       | —                                        | `#9079`  | —                              | —                            | impl(pm-stack): hosted PM identity wiring — H/`#9077` session to E binding + role checks                                 |

### Track 2 — `pm-orchestration` critical component (72 open: `#9196` + 71 issues)

The `pm-orchestration` family dominates the native dependency DAG across Broad PM-Stack. On `2026-11-30`, two former top roots closed (`#9443` at `09:12:55Z` and `#9491` at `09:12:45Z`), leaving **`#9434`**, **`#9440`**, and **`#8581`** (Fleet verb contract v2, `epic/fleet-orchestration`) as the top three live unblocked roots:

#### Top live unblocked critical-path roots across Broad PM-Stack (`2026-11-30T10:27Z`)

| Rank | Root         | Transitive / Direct blocked | Max chain depth | Live status                                                                         | Longest live open chain                                                                                                         |
| ---: | ------------ | --------------------------: | --------------: | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
|    1 | **`#9434`**  |                 **51** / 14 |          **16** | OPEN (`high`, `status:in-review`) — PR `#13341` landed, open for parent integration | `#9434 → #9458 → #9459 → #9460 → #9511 → #9487 → #9507 → #9508 → #9432 → #9464 → #9499 → #9515 → #9517 → #9518 → #9519 → #9489` |
|    2 | **`#9440`**  |                  **30** / 2 |          **13** | OPEN (`normal`, `status:to-do`, `work/assigned`) — promoted after `#9491` closed    | `#9440 → #9502 → #9487 → #9507 → #9508 → #9432 → #9464 → #9499 → #9515 → #9517 → #9518 → #9519 → #9489`                         |
|    3 | **`#8581`**  |                  **21** / 5 |          **10** | OPEN (`high`, `status/parked`, `epic/fleet-orchestration`) — Fleet verb contract v2 | `#8581 → #9506 → #9447 → #9449 → #9514 → #9515 → #9517 → #9518 → #9519 → #9489`                                                 |
|    4 | **`#2072`**  |                   **7** / 7 |           **2** | OPEN (`high`, `status/needs-review`, `queue/parked`) — Observability & usage export | `#2072 → {#15339, #15340, #15341, #15342, #15343, #15344, #15345}`                                                              |
|    5 | **`#9079`**  |                   **5** / 2 |           **5** | OPEN (`normal`, `status:in-review`) — PM service Workers edition                    | `#9079 → #9456 → #9453 → #9454 → #9457` (plus `#9477`)                                                                          |
|    6 | **`#1342`**  |                   **4** / 4 |           **2** | OPEN (`normal`, `status/blocked`, `epic/fleet-orchestration`) — Pool A/B tests      | `#1342 → {#1191, #1409, #6254, ...}`                                                                                            |
|    7 | **`#14945`** |                   **3** / 3 |           **3** | OPEN (`high`, `status/parked`) — CF-5 hosted read surfaces                          | `#14945 → #14946 → #14952` (and `#14947 → #14952`)                                                                              |
|    8 | **`#14059`** |                   **3** / 3 |           **2** | OPEN (`high`, `status:in-review`) — `pm-aggregator` behind `main`                   | `#14059 → {#13983, #14048, #14060}`                                                                                             |
|    9 | **`#1744`**  |                   **3** / 3 |           **3** | OPEN (`high`, `status/needs-review`) — Shared DB schema                             | `#1744 → #5006/#5007 → #5008`                                                                                                   |
|   10 | **`#15008`** |                   **2** / 2 |           **2** | OPEN (`high`, `status/blocked`) — Replacement canonical-store target                | `#15008 → {#3989, #6816}`                                                                                                       |
|   11 | **`#14944`** |                   **2** / 2 |           **3** | OPEN (`high`, `status/in-progress`) — CF-4 PM front door + tunnel tier              | `#14944 → #14946 → #14952`                                                                                                      |
|   12 | **`#14261`** |                   **2** / 2 |           **3** | OPEN (`normal`, `status/triaged`) — SSO relying-party H3                            | `#14261 → #14262 → #14264`                                                                                                      |

#### `pm-orchestration` parent rollup & all 72 open issues (flagging 21 orphaned children under 3 CLOSED sub-epics)

> **D7 Hierarchy hygiene alert:** **21 open `pm-orchestration` issues** are still natively parented under three **CLOSED** sub-epics: `#9207` (`9` open children), `#9203` (`7` open children), and `#9200` (`5` open children). They require reparenting to open parents under `#9196`.

| Parent epic (state)                                                                 | Open count | Live open issues (priority · key native edges)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ----------------------------------------------------------------------------------- | ---------: | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `#9196` (OPEN, `high`, parent `#8990`) — PM Stack & Fleet orchestration design mill |          9 | `#9196` (root epic), `#9198` (`high`, blocks `#9489`), `#9199` (`normal`), `#9201` (`high`, blocks `#9473`), `#9204` (`high`, `status/parked`), `#9206` (`high`), `#9208` (`high`, blocks `#9441`), `#9209` (`high`), `#10136` (`high`, close authority — automation must never close an issue)                                                                                                                                                                                                                                                                                                                                                                                                              |
| `#9198` (OPEN) — Requirement crosswalk & census                                     |          2 | **`#9434`** (`high`, **unblocked root #1**, blocks 14 direct / 51 transitive), `#9437` (`normal`, ← `#9429`, `#9508`, `#9513`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `#9199` (OPEN) — Distributed priority model                                         |          3 | `#9480` (`normal`, ← `#9446`, `#9511`, blocks `#9485`, `#9498`), `#9485` (`low`, ← `#9480`), `#9511` (`normal`, ← `#9460`, blocks `#9480`, `#9487`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `#9201` (OPEN) — PM projection & mobile control surface                             |          8 | `#9469` (`normal`, unblocked), `#9470` (`normal`, blocks `#9471`), `#9471` (`normal`, ← `#9470`), `#9473` (`normal`, ← `#9201`, `#9178`), `#9474` (`normal`, ← `#9505`), `#9475` (`normal`, ← `#8581`, `#9508`), `#9476` (`normal`, ← `#8581`), `#9477` (`normal`, ← `#9079`)                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `#9204` (OPEN) — Queue selection & bounded exploration                              |          5 | `#9492` (`normal`, ← `#9440`, `#9487`, `#9514`, blocks `#9493`, `#9494`), `#9493` (`normal`, ← `#9492`, blocks `#9494`, `#9495`), `#9494` (`normal`, ← `#9492`, `#9493`, `#9513`, blocks `#9495`), `#9495` (`normal`, ← `#9493`, `#9494`), `#9497` (`normal`, unblocked shadow/rollback controls)                                                                                                                                                                                                                                                                                                                                                                                                            |
| `#9206` (OPEN) — Work-item lifecycle & fleet subcommand surface                     |          3 | **`#9440`** (`normal`, **unblocked root #2**, blocks `#9492`, `#9502` / 30 transitive), `#9441` (`normal`, ← `#9208`), `#9502` (`normal`, ← `#9440`, blocks `#9465`, `#9487`, `#9508`, `#9509`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `#9208` (OPEN) — Typed dependencies, notes, journal & field authority               |          9 | `#9429` (`high`, ← `#9434`, blocks 9 direct), `#9430` (`normal`, ← `#9434`, `#9499`, `#9513`, `#9514`, `#9515`), `#9432` (`normal`, ← `#9429`, `#9508`, `#9513`, blocks `#9464`), `#9442` (`normal`, ← `#9429`, `#9464`, blocks `#9510`, `#9518`), `#9444` (`normal`, ← `#9434`, blocks `#9446`), `#9464` (`normal`, ← `#9432`, blocks `#9442`, `#9465`, `#9499`), `#9465` (`high`, ← `#9458`, `#9464`, `#9502`, `#9513`), `#9498` (`normal`, ← `#9434`, `#9480`), `#9499` (`normal`, ← `#9434`, `#9464`, `#9513`, blocks `#9430`, `#9515`, `#9516`)                                                                                                                                                         |
| `#9209` (OPEN) — Leases, fencing, outbox & verified completion                      |         11 | `#9487` (`normal`, ← `#9502`, `#9511`, blocks 5 direct), `#9488` (`normal`, ← `#9434`, `#9487`), `#9489` (`normal`, sink: ← `#9198`, `#9434`, `#9487`, `#9515`, `#9519`), `#9490` (`normal`, ← `#9513`–`#9517`), `#9513` (`high`, ← `#9434`, `#9448`, blocks **20 direct**), `#9514` (`normal`, ← `#9449`, `#9507`, `#9513`, blocks 6 direct), `#9515` (`normal`, ← `#9499`, `#9514`, blocks 4 direct), `#9516` (`normal`, ← `#9429`, `#9434`, `#9499`, `#9513`, blocks 3 direct), `#9517` (`high`, ← `#9429`, `#9487`, `#9508`, `#9513`–`#9516`, blocks `#9490`, `#9518`), `#9518` (`normal`, ← `#9442`, `#9517`, blocks `#9519`), `#9519` (`normal`, ← `#9429`, `#9508`, `#9513`, `#9518`, blocks `#9489`) |
| `#9207` (**CLOSED — D7**) — Hydration & activity ingestion                          |          9 | `#9458` (← `#9434`), `#9459` (← `#9458`), `#9460` (← `#9434`, `#9458`, `#9459`, blocks `#9511`, `#9461`, `#9462`), `#9461` (← `#9429`, `#9434`, `#9458`, `#9460`), `#9462` (← 9 blockers), `#9507` (← `#9434`, `#9458`, `#9487`, `#9513`, blocks 4), `#9508` (← `#9502`, `#9507`, blocks **9 direct**), `#9509` (← `#9502`, `#9508`, `#9513`), `#9510` (← `#9442`, `#9461`, `#9507`–`#9509`, `#9513`)                                                                                                                                                                                                                                                                                                        |
| `#9203` (**CLOSED — D7**) — Source integration & dispatch reservation               |          7 | `#9446` (`high`, ← `#9444`, blocks `#9448`, `#9450`, `#9480`), `#9447` (`normal`, ← `#9505`, `#9506`, blocks `#9449`, `#9450`), `#9448` (`normal`, ← `#9446`, blocks `#9513`), `#9449` (`normal`, ← `#9447`, `#9513`, blocks `#9514`), `#9450` (`high`, ← `#9446`, `#9447`, `#9505`, `#9506`, `#9513`), `#9505` (`normal`, ← `#9513`, blocks 4), `#9506` (`normal`, ← `#8581`, `#9505`, `#9513`, blocks `#9447`, `#9450`)                                                                                                                                                                                                                                                                                    |
| `#9200` (**CLOSED — D7**) — Projector webhook & snapshot reconciler                 |          5 | `#9453` (← `#9456`, `#9513`, blocks `#9454`), `#9454` (← `#9429`, `#9453`, blocks `#9457`), `#9455` (← `#9514`, `#9516`), `#9456` (← `#9079`, blocks `#9453`), `#9457` (← `#9454`, `#9513`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Unparented `pm-orchestration` impl                                                  |          1 | `#16933` (`normal`, unblocked — Build MOB-03 responsive queue views from shared read model)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

### Track 3 — Coherence (`#1184` 100-sub-issue cap), multi-board (`#9060`) & store migrations (`#13844` / `epic/turso-cloudflare`) (31 open)

> **Hard GitHub API Cap on `#1184` blocking `#9060`:** Epic **[#1184](https://github.com/developing-today/code/issues/1184)** (`epic(dashboard): PM stack coherence`, OPEN, `status/parked`) has hit GitHub's hard **`100/100` sub-issue ceiling** (`5` OPEN: `#1182`, `#1224`, `#1253`, `#1255`, `#1282` + `95` CLOSED). No additional sub-issues can be parented under `#1184` — directly blocking **[#9060](https://github.com/developing-today/code/issues/9060)** (_pm stack: multi-board hierarchy + full task genealogy_, `status/blocked`, `queue/blocked`) — until closed sub-issues are detached.

> **Architectural update on `#13844`:** As noted in Track 1 and [PM stack research and implementation roadmap](program-roadmap.md), `priority/critical` `#14866` (`CF-2` `#14942`, `CF-2b` `#14987`, `CF-5e` `#15561`) **supersedes** `#13844`'s earlier `"fleet-queue stays on Turso"` boundary — both `fleet-queue` and `fleet-platform` push tables are cutting over to D1.

| #        | Priority | Status                                        | Parent                  | Native `blockedBy` / `blocking`                       | Title                                                                                                         |
| -------- | -------- | --------------------------------------------- | ----------------------- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `#1184`  | normal   | `status/parked`                               | —                       | **100/100 sub-issue cap** (blocks `#9060` in prose)   | epic(dashboard): PM stack coherence — single-URL, fresh data, triage-able, hierarchical                       |
| `#1182`  | normal   | `status/triaged`, `status:in-review`          | `#1184`                 | —                                                     | design(pm-stack): one public URL for the dashboard behind Cloudflare Access                                   |
| `#1224`  | normal   | `status/triaged`                              | `#1184`                 | —                                                     | pm-stack: staleness lane — surface >90d-untouched items per repo                                              |
| `#1253`  | normal   | `status/in-progress`                          | `#1184`                 | blocking `#1255`                                      | design(pm-stack): one identity across the stack — SSO propagation                                             |
| `#1255`  | low      | `status/blocked`, `status/triaged`            | `#1184`                 | blockedBy `#1253`                                     | design(aggregator): conversational layer over PM data                                                         |
| `#1282`  | normal   | `status/in-progress`                          | `#1184`                 | —                                                     | feat(aggregator): source-conflict inbox                                                                       |
| `#9060`  | normal   | `status/blocked`                              | —                       | prose-blocked by `#1184` cap (D5)                     | pm stack: multi-board hierarchy + full task genealogy                                                         |
| `#15008` | high     | `status/blocked`                              | —                       | blocking `#3989`, `#6816` (D5)                        | ops(pm-stack): provision replacement canonical-store target + execute `#6816` live cutover                    |
| `#3989`  | high     | `status/triaged`                              | `#1258` _(CLOSED — D7)_ | blockedBy `#15008` _(D4)_                             | impl(pm-stack): move stateful services off the laptop and prove host failover                                 |
| `#6816`  | high     | `status/blocked`                              | —                       | blockedBy `#15008`                                    | impl(pm-stack): Kaneo/Grist/Pad canonical stores to Supabase-backed homes + cold-restore runbook              |
| `#1744`  | high     | `status/needs-review`                         | —                       | blocking `#5006`, `#5007`, `#5008`                    | pm stack: centralize all service data as shared tables in one database schema                                 |
| `#3142`  | low      | `status/triaged`                              | —                       | —                                                     | Long-term: migrate the pm stack into Supabase (parent of `#5006`–`#5008`)                                     |
| `#5006`  | normal   | `status/blocked`, `status/waiting-dependency` | `#3142`                 | blockedBy `#1744`; blocking `#5008`                   | pm stack → Supabase phase 3 (`#3142`): fleet-feed snapshots as DB rows first                                  |
| `#5007`  | normal   | `status/blocked`, `status/waiting-dependency` | `#3142`                 | blockedBy `#1744`; blocking `#5008`                   | pm stack → Supabase phase 4 (`#3142`): backlog state derived from DB + GitHub, markdown as view               |
| `#5008`  | normal   | `status/blocked`                              | `#3142`                 | blockedBy `#1744`, `#5006`, `#5007`                   | pm stack → Supabase phase 5 (`#3142`): central management surface                                             |
| `#1752`  | normal   | `status/triaged`                              | —                       | —                                                     | nixos: bring Grist, Kaneo, Pad, ready-for-agent in as flake services                                          |
| `#13844` | normal   | `status:in-review`                            | —                       | —                                                     | Turso-to-D1 migration audit + programme _(PR `#13845` merged; `fleet-queue` boundary superseded by `#14866`)_ |
| `#8987`  | normal   | `status/needs-triage`                         | —                       | —                                                     | epic: Turso + Cloudflare integration — databases, edge, gateway, and DNS                                      |
| `#8870`  | normal   | `status:in-review`                            | `#8987`                 | —                                                     | design(P6): Turso + Cloudflare integration — DRAFT for Drew's ratification                                    |
| `#6581`  | high     | `status:in-review`                            | `#8987`                 | blocking `#5692`                                      | Supabase → Turso migration — merged wave plan (executes `#5690`–`#5693`)                                      |
| `#5690`  | normal   | `status/blocked`                              | `#8987`                 | — _(D5)_                                              | design: move agent append streams (`agent.events`, `agent.quota_records`) from Supabase to Turso              |
| `#5692`  | normal   | `status/blocked`                              | `#8987`                 | blockedBy `#6581`                                     | design: move sheet-derived domain staging + curated rows (19 tables) from Supabase to Turso                   |
| `#6827`  | low      | `status/needs-triage`                         | `#8987`                 | —                                                     | turso CLI: no rename and no libsql→TursoDB mode conversion                                                    |
| `#8807`  | normal   | `status/blocked`                              | `#8986`                 | — _(D5)_                                              | Grounded search plane: AI Gateway billing decision                                                            |
| `#8808`  | normal   | `status/needs-triage`                         | `#8986`                 | —                                                     | Registrar/DNS: per-domain classification for Drew's transfer/DNS picks                                        |
| `#8820`  | low      | `status/needs-triage`                         | `#8986`                 | —                                                     | Cloudflare credential architecture — scoped tokens + Bitwarden backup (shipped — tracking home)               |
| `#8821`  | low      | `status/needs-triage`                         | `#8986`                 | —                                                     | AI Gateway `opencode-gateway` (shipped — tracking home)                                                       |
| `#8832`  | low      | `status/needs-triage`                         | `#8986`                 | —                                                     | Turso + Cloudflare idea engine — standing idea cron (shipped — tracking home)                                 |
| `#10032` | normal   | `status/in-progress`                          | —                       | —                                                     | S1: generic prompt widget + section/page widgets on main PM-stack pages                                       |
| `#17050` | normal   | —                                             | —                       | blockedBy `#17049` _(CLOSED — D1)_; blocking `#17051` | impl(atlas/d1): copy + verify the 54 config rows Supabase to D1 (`#5695` follow-on 2)                         |
| `#17051` | normal   | —                                             | —                       | blockedBy `#17050` _(D4)_                             | impl(atlas): dual-read + flip sources registries and `muse_notes` to D1                                       |

### Track 4 — OpenCode platform in `developing-today/code` & observability wave (23 open)

Cross-repo fork issues (`18` open in `opencode`, `10` open in `openchamber`) are mapped in [OpenCode: prioritised issue map](../opencode-openchamber/opencode-issue-map.md), [OpenChamber: prioritised issue map](../opencode-openchamber/openchamber-issue-map.md), and [The forks programme dependency map](../opencode-openchamber/dependency-map.md).

| #        | Priority | Status                                                | Parent  | Native `blockedBy` / `blocking`               | Title                                                                                           |
| -------- | -------- | ----------------------------------------------------- | ------- | --------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `#1234`  | high     | `status/triaged`, `status:in-review`                  | —       | —                                             | epic(openchamber): session dispatch + babysitting — OpenChamber as workhorse executor           |
| `#1187`  | high     | `status/triaged`, `status:in-review`                  | `#1234` | —                                             | OpenChamber dispatch v1.1: admission control, hand-backs, stall nudges, harvesting              |
| `#1657`  | high     | —                                                     | —       | blocking `#1658`                              | feat(fleet): daily lane-share measurement, publishing + below-floor alert                       |
| `#1658`  | high     | `status/blocked`                                      | —       | blockedBy `#1657`                             | rollout(fleet): OpenCode-half pilot on code queue + extension to opencode/openchamber/nix       |
| `#1862`  | high     | —                                                     | —       | —                                             | Files under `$TMPDIR/opencode` are being deleted (`user/escalated`)                             |
| `#2072`  | high     | `status/needs-review`                                 | —       | blocking `#15339`–`#15345` (`7` direct)       | External-system observability: unified PM + queue + quota attribution                           |
| `#2174`  | high     | `status/parked`                                       | —       | —                                             | OpenCode scheduled tasks: migrate Muse→OpenCode cron wrappers into OpenChamber scheduled tasks  |
| `#5060`  | high     | `status/blocked`                                      | —       | prose → `opencode#2490`, `opencode#2491` (D5) | quota(opendesign): billing quota ask cannot terminate at OpenCode server (consolidation ruling) |
| `#730`   | normal   | `status/parked`, `status/triaged`, `status:in-review` | —       | blocking `#2841`                              | OpenCode 2: validate `.opencode` config against v2 schema and port v1 plugins                   |
| `#1362`  | normal   | `status/blocked`, `status:in-review`                  | —       | — _(D5)_                                      | chore(fleet): align opencode build revs across laptop service, laptop CLI, sandbox CLI          |
| `#1409`  | normal   | `status/blocked`                                      | —       | blockedBy `#1342`                             | pool flag: add Kimi K3.1 Pro via `opencode-go` to summit                                        |
| `#2171`  | normal   | `status/parked`                                       | —       | —                                             | OpenClaw: finish setup, begin passing jobs, and review results against OpenCode                 |
| `#11711` | normal   | `status/waiting-dependency`                           | —       | prose ← `opencode#2638`                       | `[developing-today-forks/opencode#2638]` main CI failure — agents workflow mirror               |
| `#15339` | normal   | `status/blocked`                                      | —       | blockedBy `#2072`                             | Migrate `openchamber-conductor` to OpenChamber scheduled task                                   |
| `#15340` | normal   | `status/parked`                                       | —       | blockedBy `#2072` _(D4)_                      | Migrate `new-issue-creator` lanes to OpenChamber scheduled tasks (`#2174` wave 1)               |
| `#15341` | normal   | `status/blocked`                                      | —       | blockedBy `#2072`                             | Complete `repo-queue` worker shift migration to OpenChamber scheduled lanes (`#2174` wave 1)    |
| `#15342` | normal   | `status/parked`                                       | —       | blockedBy `#2072` _(D4)_                      | Migrate `repo-fleet-monitor` gathering half to OpenChamber scheduled task (`#2174` wave 2)      |
| `#15343` | normal   | `status/blocked`                                      | —       | blockedBy `#2072`                             | Migrate `pr-diff-review` pair to draft-native OpenCode reviews (`#2174` wave 2)                 |
| `#15344` | normal   | `status/parked`                                       | —       | blockedBy `#2072` _(D4)_                      | Replace `pool-quota-steward` Claude pass with check over quota-gatherer (`#2174` wave 2)        |
| `#15345` | normal   | `status/blocked`                                      | —       | blockedBy `#2072`                             | Migrate daily OpenCode launcher jobs to OpenChamber scheduled tasks (`#2174` wave 2)            |
| `#1241`  | low      | —                                                     | —       | —                                             | T3 Code provider warnings: close model-list/usage gap                                           |
| `#1377`  | low      | `status/blocked`                                      | —       | — _(D5)_                                      | chore(fleet): scope tailnet policy for laptop `opencode serve` endpoint (`amd-6:443`)           |
| `#6254`  | low      | `status/blocked`                                      | —       | blockedBy `#1342`                             | pool flag: add Tencent Hy4 to Flash pool family via `opencode-go`                               |

### Track 5 — Identity & SSO relying-party integration (13 open)

| #        | Priority | Status                | Parent  | Native `blockedBy` / `blocking`               | Title                                                                                          |
| -------- | -------- | --------------------- | ------- | --------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `#9077`  | high     | `status:in-review`    | `#1253` | —                                             | SSO for fleet services: GitHub/Google/Microsoft login gated to Drew + `devtoday` OIDC provider |
| `#13973` | high     | `status/needs-review` | —       | blocking `#13975`                             | SSO (`#9077`): passkey support (WebAuthn)                                                      |
| `#9086`  | normal   | `status/needs-triage` | `#9078` | —                                             | design(pm-stack): SSO relying-party integration — hosted editions consume `#9077`              |
| `#9605`  | normal   | `status/triaged`      | `#1253` | —                                             | impl(pm-stack): stack-token minting + agent token-exchange; Kaneo/Pad/Grist verification       |
| `#13411` | normal   | `status/needs-triage` | —       | blocking `#13416`                             | SSO (`#9077`): GitHub federated login                                                          |
| `#13414` | normal   | `status/needs-triage` | —       | blocking `#13416`                             | SSO (`#9077`): Microsoft federated login                                                       |
| `#13415` | normal   | `status/needs-triage` | —       | blocking `#13416`                             | SSO (`#9077`): account linking UI/flow with retained identity history                          |
| `#13416` | normal   | `status:in-review`    | —       | blockedBy `#13411`, `#13414`, `#13415` _(D4)_ | SSO (`#9077`): first consumer integration proving the full loop (PM stack)                     |
| `#13974` | normal   | `status/needs-review` | —       | blocking `#13975`                             | SSO (`#9077`): configurable two-factor — any two factors (SSO and/or passkey)                  |
| `#13975` | normal   | `status/needs-review` | —       | blockedBy `#13973`, `#13974` _(D4)_           | SSO (`#9077`): account merge — uniqueness audit, primary selection, no-loss join               |
| `#14261` | normal   | `status/triaged`      | —       | blocking `#14262`, `#14264`                   | impl(pm-stack): SSO relying-party H3 — surface A browser login Code+PKCE + session cookie      |
| `#14262` | normal   | `status/blocked`      | —       | blockedBy `#14261`; blocking `#14264`         | impl(pm-stack): SSO relying-party H4 — agent credentials + surface C integration               |
| `#14264` | normal   | `status/blocked`      | —       | blockedBy `#14261`, `#14262`                  | impl(pm-stack): SSO relying-party H6 — first-consumer full loop + `#1182` retirement           |

### Track 6 — Reporting architecture (`#9568` C1–C8), quota plane & Phase 3 consolidation (26 open)

| #        | Priority | Status                               | Parent   | Native `blockedBy` / `blocking` | Title                                                                                     |
| -------- | -------- | ------------------------------------ | -------- | ------------------------------- | ----------------------------------------------------------------------------------------- |
| `#1149`  | high     | `status:in-review`                   | `#1047`  | —                               | epic(quota-plane): Stage 2 — 15-minute quota gathering in PM stack, token adapters        |
| `#1173`  | high     | `status:in-review`                   | —        | —                               | feat(quota-plane): daily model + route audit                                              |
| `#2490`  | high     | `status/needs-review`                | —        | —                               | unify(quota-plane): one quota read path — server endpoint, CLI, and aggregator gatherer   |
| `#9568`  | high     | `status:to-do`                       | `#8990`  | blocking `#2155` _(D5)_         | Reporting architecture — event-driven reporting, quota forecasting, living report pages   |
| `#9570`  | high     | `status:in-review`                   | `#9568`  | —                               | C2 — Event pipeline: webhook/catchup queues, threshold hook drains, cron triage           |
| `#12694` | high     | —                                    | —        | —                               | epic(quota-plane): Stage 3 — predictive, self-tuning quota operations                     |
| `#1047`  | normal   | `status/triaged`                     | —        | —                               | epic(usage-hub): SaaS/cloud services completion — v2 live collectors, daily console reads |
| `#1054`  | normal   | `status/blocked`                     | —        | — _(D5)_                        | blocked(usage-hub): Open Design quota instrumentation                                     |
| `#1111`  | normal   | `status:in-review`                   | `#1047`  | —                               | feat(usage-hub): v2 collectors — Modal credits + Bitwarden SM counts                      |
| `#1270`  | normal   | `status/triaged`                     | `#1149`  | —                               | feat(quota-plane): plan-store / tracker / measured reconciliation diff (daily)            |
| `#8570`  | normal   | `status/needs-triage`                | —        | —                               | pm-stack Phase 3: consolidation — merge aggregator, quota gatherer, collector, projector  |
| `#9571`  | normal   | `status/parked`, `status:in-review`  | `#9568`  | —                               | C3 — Health hooks: failure-triggered checks that troubleshoot and report                  |
| `#9572`  | normal   | `status/triaged`, `status:in-review` | `#9568`  | —                               | C4 — Quota forecasting: exhaustion, downtime, and reset-duration predictions              |
| `#9573`  | normal   | `status:to-do`                       | `#9568`  | —                               | C5 — Efficiency accounting + provider/model policy                                        |
| `#9575`  | normal   | —                                    | `#9568`  | —                               | C7 — Rollups, design pages, per-project spaces, reports timeline                          |
| `#9576`  | normal   | `status/blocked`, `status:to-do`     | `#9568`  | blockedBy `#9091`               | C8 — Atlas ingestion of reports & pages + error-driven investigation boosts               |
| `#10630` | normal   | `status/triaged`, `status:in-review` | —        | —                               | quota scrape resilience: stale-read detection, failure classification, CDP wedge probe    |
| `#12200` | normal   | —                                    | —        | — _(D5)_                        | watchdog incident: meta quota producer failing (unknown)                                  |
| `#12698` | normal   | `status:in-review`                   | `#12694` | —                               | impl(quota-plane): stage-3 S4 — live forecast-driven admission (`pace_hold`)              |
| `#13259` | normal   | `status:in-review`                   | —        | —                               | C4.3 — Day-type and spike-day adjustments for quota forecasts (data-gated)                |
| `#13260` | normal   | `status:in-review`                   | —        | —                               | C4.4 — New model / plan arrival predictions (watch-based, honesty-first)                  |
| `#13261` | normal   | `status:in-review`                   | —        | —                               | C4.5 — Forecast push alerts (downtime + wall predictions to push notifications)           |
| `#13262` | normal   | `status/needs-triage`                | —        | —                               | C4.6 — Downtime-window demonstration against a known wall                                 |
| `#1055`  | low      | `status/blocked`                     | `#1047`  | — _(D5)_                        | chore(usage-hub): close master-tracker open checks                                        |
| `#9569`  | low      | `status:in-review`                   | `#9568`  | —                               | C1 — Chat operating model: category side chats, insert-only job writes                    |
| `#13591` | low      | —                                    | `#12694` | —                               | quota S7: verify laptop timer activation and first automatic weekly review                |

### Track 7 — Design register (`#8986`, `#13871`), pending rulings & operations / edge / maintenance (42 open)

#### Design register & AUDIT-7 tracking (6 open)

| #        | Priority | Status                | Parent   | Title                                                                                                    |
| -------- | -------- | --------------------- | -------- | -------------------------------------------------------------------------------------------------------- |
| `#8986`  | normal   | `status/in-progress`  | —        | epic: design register — every design tracked, boarded, and monitored                                     |
| `#13871` | normal   | `status/in-progress`  | —        | Audit programme: seven-lane review of PRs, issues and designs (`2026-11-23`)                             |
| `#8829`  | low      | `status/needs-triage` | `#8986`  | Project-tracking tooling evaluation — GitHub Projects vs Linear vs self-hosted (shipped — tracking home) |
| `#8830`  | low      | `status/needs-triage` | `#8986`  | PM stack needs-user action model — design + contracts (shipped — tracking home)                          |
| `#8831`  | low      | `status/needs-triage` | `#12951` | Pending-questions ledger / Outstanding Questions system (shipped — tracking home)                        |
| `#12951` | low      | `status:in-review`    | `#8986`  | epic: decisions system — P2 design family (tracking home)                                                |

**Pending design rulings in the decisions ledger (register P2.3):** Twelve rulings await Drew by ledger id — `fleet-tiers-2230`, `lifecycle-verdict-2311`, `replica-operator-806`, `design-adoption-1678`, `watcher-scope-1441`, `shutdown-delete-1414`, `luna-route-terra-low`, `atlas-secret-remediation-8479` _(note: `#8479` decided on Atlas)_, `backups-provisioning-8584`, `turso-remedy-5468`, `code1394-mimo-flag-superseded`, `bws-runner-5451` — plus the needs-user auto-delegation mode default (proposed per-item explicit opt-in, with access and policy classes hard-excluded).

#### Operations, edge console, alerts, maintenance & cross-cutting PM-Stack issues (36 open)

| #        | Priority | Status                      | Parent                  | Native `blockedBy` / `blocking`    | Title                                                                                                   |
| -------- | -------- | --------------------------- | ----------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `#6992`  | high     | `status/triaged`            | —                       | prose → fork sync fan-out          | `pm-dispatch`: `POST /v1/sessions` and `/v1/tasks` answer HTTP 502 — daily upstream sync dead           |
| `#7030`  | high     | `status:in-review`          | —                       | —                                  | fleet-stalling: Drew's expedite set has no active worker                                                |
| `#12518` | high     | `status/blocked`            | —                       | — _(D5)_                           | `pm-console` edge: do queue and GitHub operations from Cloudflare while laptop is away                  |
| `#14043` | high     | `status:in-review`          | —                       | —                                  | pm-stack: push answer write-back to queue broker — phone tap applies decision                           |
| `#16886` | high     | `status/needs-triage`       | —                       | —                                  | `pm-dispatch` hosted control plane — slice 1: Worker scaffold, read-only jobs API, cron heartbeat       |
| `#16909` | high     | `status/needs-triage`       | —                       | —                                  | impl(observability): universal session identity — queue-pickup assignment + OpenClaw/Codex mapping      |
| `#902`   | normal   | `status/parked`             | —                       | —                                  | impl(dns-registry): recurring DNS backup job, renewal/cost tracking, dashboard view                     |
| `#1248`  | normal   | `status/triaged`            | —                       | blocking `#1400`                   | Model data pipeline: workbook-free append-only event log + agent interpretation                         |
| `#1262`  | normal   | `status/triaged`            | —                       | —                                  | impl(orchestrator): sub-issue Area/Status inheritance in Project reconciliation                         |
| `#1400`  | normal   | `status/in-progress`        | —                       | blockedBy `#1248` _(D3 + D4)_      | Cost Explorer ChatGPT-parity follow-ups: lane charts, chart extras, evidence cards                      |
| `#4825`  | normal   | `status/waiting-dependency` | `#1259` _(CLOSED — D7)_ | —                                  | impl(pm-stack): cost-anomaly detection to Needs-you _(production loader landed on `main`)_              |
| `#5715`  | normal   | `status/triaged`            | —                       | —                                  | feat(pm-stack): publish freshness notices from orchestration-pass after durable commits                 |
| `#7079`  | normal   | `status/in-progress`        | —                       | —                                  | Closure audit: every closed issue/PR verified; unmerged branches + unpushed worktrees inventoried       |
| `#8605`  | normal   | `status/parked`             | —                       | —                                  | needs-drew: close the alert incident when the question is answered                                      |
| `#8777`  | normal   | `status/blocked`            | —                       | — _(D5)_                           | Decisions page 'crash' `2026-11-11`: `pm-aggregator` + `pm-dispatch` SIGTERM'd mid-session              |
| `#8787`  | normal   | `status/blocked`            | —                       | — _(D5)_                           | Attribution: declarative `auditd` for signal syscalls on the laptop (follow-up to `#8777`)              |
| `#9068`  | normal   | `status/parked`             | `#9060`                 | —                                  | impl(pm-stack): design-spawn backfill — native parenting of sub-design tracking issues                  |
| `#9853`  | normal   | `status/ready`              | `#12458`                | —                                  | Muse Spaces (AI Benchmarks / AI Plans & Usage): feature parity with plan views                          |
| `#9990`  | normal   | —                           | —                       | — _(D5)_                           | impl(pm-stack): post-remediation verification + journal/feed mirroring (`#1260` follow-on 3)            |
| `#10142` | normal   | `status:in-review`          | `#10136`                | —                                  | Deployment hygiene: one manager for Kaneo, backups before end-state moves                               |
| `#12589` | normal   | `status/needs-review`       | `#9081` _(CLOSED — D7)_ | —                                  | impl(fleet-hosted): queue front door — broker protocol over hosted transports                           |
| `#13491` | normal   | `status/needs-triage`       | `#12458`                | —                                  | Questions, what needs you, and sessions: readable and answerable with no machine _(PR `#17083` merged)_ |
| `#13492` | normal   | `status/parked`             | —                       | —                                  | Machines: enrol a second machine under its own key, route actions to capable host                       |
| `#13962` | normal   | —                           | —                       | —                                  | LLM plans disagreement register (PM book programme `#13900`)                                            |
| `#14257` | normal   | `status/in-progress`        | —                       | —                                  | Platform stores: create a database / mint a token by workflow (org token never in Worker)               |
| `#14433` | normal   | —                           | —                       | —                                  | PM app: go through every screen in every theme, size and spacing, and one-off elements                  |
| `#15480` | normal   | `status/parked`             | `#9080` _(CLOSED — D7)_ | —                                  | id(hosted): one authoritative account and binding registry for hosted ID worker                         |
| `#15538` | normal   | `status/in-progress`        | `#9080` _(CLOSED — D7)_ | blockedBy `#15483` _(CLOSED — D1)_ | impl(id): rehome hosted tenant event log and blob references onto per-tenant D1                         |
| `#15707` | normal   | `status/triaged`            | `#9437`                 | blockedBy `#9429`, `#9508` _(D4)_  | CEN-07 remainder: conformance fixtures for receipt, cursor and field ownership                          |
| `#1850`  | low      | `status/triaged`            | —                       | —                                  | Event store: one table for every statistic, from any source                                             |
| `#10044` | low      | `status/parked`             | —                       | —                                  | impl(pm-stack): model data pipeline Phase 2 slice 6 — workbook retirement (calendar-gated)              |
| `#12458` | low      | —                           | —                       | —                                  | epic(pm-stack): maintenance                                                                             |
| `#13126` | low      | `status/parked`             | —                       | —                                  | `pm-console` on `amd` stopped taking merges at `2026-11-23T00:20Z`                                      |
| `#13490` | low      | `status/needs-triage`       | —                       | —                                  | Queue: file, cancel and unblock a task from Cloudflare with no machine                                  |
| `#14102` | low      | `status/needs-review`       | —                       | —                                  | `pm-console` edge: reconcile what the laptop may have done without waiting a day                        |
| `#17032` | low      | `status/needs-triage`       | —                       | —                                  | `pm-console` edge: dedicated GitHub App for the edge's API allowance                                    |

## Live graph hygiene scorecard (`2026-11-30T10:27Z`, Broad PM-Stack 285 open)

| Defect class                                                                 | Live count | Exact issues & remediation notes                                                                                                                                                                                                                                                                                             |
| ---------------------------------------------------------------------------- | ---------: | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **D1 — Stale CLOSED `blockedBy` edges**                                      |      **4** | `#12829` (← closed `#12828`), `#12831` (← closed `#12825`), `#15538` (← closed `#15483`), `#17050` (← closed `#17049`). Down from `58` at `03:17Z`; prune these final 4 closed blockers.                                                                                                                                     |
| **D3 — `status/in-progress` with open blocker**                              |      **1** | `#1400` (`blockedBy: #1248`). Note: `#14943`, `#14946`, `#9448`, and `#9517` moved cleanly to `status/blocked` prior to `10:27Z`.                                                                                                                                                                                            |
| **D4 — Open `blockedBy` lacking blocked/waiting label**                      |     **14** | `#1400`, `#3989`, `#10356`, `#13416`, `#13975`, `#13983`, `#14048`, `#14060`, `#15340`, `#15342`, `#15344`, `#15707`, `#16904`, `#17051`.                                                                                                                                                                                    |
| **D5 — `status/blocked` or `queue/blocked` without open native `blockedBy`** |     **20** | `#1054`, `#1055`, `#1342`, `#1362`, `#1377`, `#5060`, `#5690`, `#8777`, `#8787`, `#8807`, `#9060`, `#9568`, `#9990`, `#10357`, `#10417`, `#12200`, `#12518`, `#14949`, `#14987`, `#15008`. Either wire the native blocker (`#14949 ← #14107`, `#14987 ← #14942`) or document external/cap/human gates (`#9060 ← #1184 cap`). |
| **D7 — Open children with CLOSED native parent**                             |     **26** | Across 7 closed parents: `#9207` (`9`), `#9203` (`7`), `#9200` (`5`), `#9080` (`2`: `#15480`, `#15538`), `#1258` (`1`: `#3989`), `#1259` (`1`: `#4825`), `#9081` (`1`: `#12589`).                                                                                                                                            |
| **Sub-issue API cap**                                                        |      **1** | `#1184` at `100/100` (`5` open + `95` closed), blocking `#9060`.                                                                                                                                                                                                                                                             |

## Dependency map and Mermaid DAG

The diagram below shows the primary live dependency chains across the `2026-11-30T10:27Z` PM-Stack graph. Solid arrows (`-->`) denote verified native GitHub `blockedBy` edges (`blocker --> dependent`); dashed arrows (`-.->`) denote verified prose or API-cap gates.

```mermaid
flowchart TD
    subgraph WorkersD1["Workers + D1 Emergency (#14866)"]
        N14866["#14866 Workers + D1 Emergency (P0)"]
        N14942["#14942 CF-2 D1 fleet-queue"]
        N14943["#14943 CF-3 Queue backup/DR"]
        N14987["#14987 CF-2b Door-client cutover"]
        N14944["#14944 CF-4 PM front door"]
        N14945["#14945 CF-5 Hosted read surfaces"]
        N14969["#14969 CF-5c pm-service substrate"]
        N14970["#14970 CF-5d M5 read waves"]
        N15561["#15561 CF-5e Push registry to D1"]
        N14946["#14946 CF-6 Interactive flows"]
        N14947["#14947 CF-7 Heavy surfaces"]
        N14952["#14952 CF-12 Tier drills & close-out"]
        N14084["#14084 PM push unification"]
        N14107["#14107 Full Cloudflare hosting"]
        N14949["#14949 CF-9 Laptop follows main"]
        N14059["#14059 Aggregator main freshness"]
        N14048["#14048 Push delivery dark"]
        N14060["#14060 Search 33s / twin 6.7 MB"]
        N13983["#13983 Decision set seeding"]

        N14866 -.-> N14942
        N14866 -.-> N14944
        N14866 -.-> N14945
        N14942 --> N14943
        N14942 -.-> N14987
        N14084 -.-> N14945
        N14945 -.-> N14969
        N14969 --> N14970
        N14945 -.-> N15561
        N14944 --> N14946
        N14945 --> N14946
        N14945 --> N14947
        N14944 --> N14952
        N14945 --> N14952
        N14946 --> N14952
        N14947 --> N14952
        N14107 -.-> N14949
        N14059 --> N14048
        N14059 --> N14060
        N14059 --> N13983
    end

    subgraph Orchestration["pm-orchestration Critical Chains"]
        N9434["#9434 Schema owner (Root #1: 51 trans)"]
        N9440["#9440 Service composition (Root #2: 30 trans)"]
        N8581["#8581 Fleet verb contract v2 (Root #3: 21 trans)"]
        N9458["#9458 Hydration manifest"]
        N9460["#9460 Atomic publication"]
        N9511["#9511 Peer ordering"]
        N9502["#9502 Lifecycle transitions"]
        N9487["#9487 Monotone fence"]
        N9507["#9507 Durable ingestion"]
        N9508["#9508 Incremental revisions"]
        N9432["#9432 External attribution"]
        N9464["#9464 Private note CRUD"]
        N9499["#9499 Public mirror allowlist"]
        N9506["#9506 Dispatch reservation"]
        N9447["#9447 Launch receipt"]
        N9449["#9449 Recovery tests"]
        N9514["#9514 Mutation outbox"]
        N9515["#9515 Outbox relay"]
        N9517["#9517 Completion state machine"]
        N9518["#9518 Direct complete CLI"]
        N9519["#9519 Post-completion policy"]
        N9489["#9489 Migration & rollback sink"]

        N9434 --> N9458
        N9458 --> N9460
        N9460 --> N9511
        N9511 --> N9487
        N9440 --> N9502
        N9502 --> N9487
        N9487 --> N9507
        N9507 --> N9508
        N9508 --> N9432
        N9432 --> N9464
        N9464 --> N9499
        N9499 --> N9515
        N8581 --> N9506
        N9506 --> N9447
        N9447 --> N9449
        N9449 --> N9514
        N9514 --> N9515
        N9515 --> N9517
        N9517 --> N9518
        N9518 --> N9519
        N9519 --> N9489
    end

    subgraph CoherenceStores["Coherence, SSO & Data Migrations"]
        N1184["#1184 Coherence epic (100/100 cap)"]
        N9060["#9060 Multi-board hierarchy"]
        N1253["#1253 One identity SSO"]
        N1255["#1255 Conversational layer"]
        N14261["#14261 SSO RP H3 browser"]
        N14262["#14262 SSO RP H4 agent"]
        N14264["#14264 SSO RP H6 full loop"]
        N1744["#1744 Shared DB schema"]
        N5006["#5006 Phase 3 fleet-feed DB"]
        N5007["#5007 Phase 4 backlog derived"]
        N5008["#5008 Phase 5 central surface"]
        N15008["#15008 Provision canonical store"]
        N3989["#3989 Host failover"]
        N6816["#6816 Kaneo/Grist/Pad cutover"]
        N2072["#2072 Observability export"]
        N15339["#15339-#15345 Scheduled waves (7)"]

        N1184 -.-> N9060
        N1253 --> N1255
        N14261 --> N14262
        N14262 --> N14264
        N1744 --> N5006
        N1744 --> N5007
        N5006 --> N5008
        N5007 --> N5008
        N15008 --> N3989
        N15008 --> N6816
        N2072 --> N15339
    end
```

### Summary of primary verified edges

| Dependent item(s)                                      | Blocker / prerequisite                                                                      | Edge type & source                                       |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| `#14943` (CF-3)                                        | `#14942` (CF-2)                                                                             | Native GitHub `blockedBy`                                |
| `#14946` (CF-6), `#14947` (CF-7), `#14952` (CF-12)     | `#14944` (CF-4), `#14945` (CF-5), `#14946`, `#14947`                                        | Native GitHub `blockedBy`                                |
| `#14970` (CF-5d)                                       | `#14969` (CF-5c)                                                                            | Native GitHub `blockedBy`                                |
| `#13983`, `#14048`, `#14060`                           | `#14059` (`pm-aggregator` behind `main`; `#14060` also ← `#16762`)                          | Native GitHub `blockedBy`                                |
| `pm-orchestration` graph (`#9429`–`#9519`, `#15707`)   | Roots `#9434` (`51` trans), `#9440` (`30` trans), `#8581` (`21` trans), `#9079` (`5` trans) | Native GitHub `blockedBy`                                |
| `#9060` (multi-board hierarchy)                        | `#1184` (`100/100` sub-issue API cap — detach closed sub-issues)                            | Prose / GitHub API ceiling                               |
| `#3989`, `#6816`                                       | `#15008` (provision replacement canonical-store target)                                     | Native GitHub `blockedBy`                                |
| `#5006`, `#5007`, `#5008`                              | `#1744` (shared DB schema)                                                                  | Native GitHub `blockedBy`                                |
| `#15339`–`#15345` (7 OpenChamber scheduled-task waves) | `#2072` (observability & usage export)                                                      | Native GitHub `blockedBy`                                |
| `#14262`, `#14264` / `#13416` / `#13975` / `#1255`     | `#14261` / `#13411`+`#13414`+`#13415` / `#13973`+`#13974` / `#1253`                         | Native GitHub `blockedBy`                                |
| `#1658` / `#2841` / `#5692` / `#1400` / `#17051`       | `#1657` / `#730` / `#6581` / `#1248` / `#17050`                                             | Native GitHub `blockedBy`                                |
| `#14945` (CF-5) / `#14949` (CF-9)                      | `#14084` / `#14107` & `#14863`                                                              | Prose dependency (wire native edges under graph hygiene) |

Sources. Live paginated GitHub GraphQL census (`2026-11-30T10:27Z`) of `developing-today/code` (`748` open issues; `238` Core PM-Stack; `285` Broad PM-Stack; native `parent`, `blockedBy`, `blocking`, and `subIssues` counts); repo documents `pm-stack/design-register-2026-11-11.md`, `pm-stack/SHARED-SCHEMA-MAP.md`, `pm-stack/STORE-MIGRATION-PLAN-6816.md`, `pm-stack/decisions-ledger-system.md`; [High-level roadmap](high-level-roadmap.md); [PM stack research and implementation roadmap](program-roadmap.md).
