<!-- Landed from issue #17071 by lane 2337-I (alpha DRIVE, 2026-11-29) — source of truth for the playbook text is this file; the issue is the filing record. -->

# P0–P3 Priority Playbook: Execution Order, Importance, Unlocks & New-Issue Triage Guide

> **Home:** Canonical playbook at `doc/agents/priority-playbook.md` (consolidating the duplicate `doc/agents/p0-p3-priority-playbook.md`); filing record [#17071](https://github.com/developing-today/code/issues/17071) (closed 2026-11-30 via PR `#17073`).
>
> **Purpose:** Single reference combining (1) **rough guidelines for which `P0–P3` tier to assign every new issue going forward**, (2) the **ordered P0 → P3 execution & graph-remediation sequence** with importance and exact live unlock counts, (3) how the **Code Book's 30-item programme backlog (Tiers 0–6)** maps onto `P0–P3`, and (4) the **graph-hygiene CLI & Class [C] safety-stop escalation rules**.
>
> **Canonical Siblings:** [The Priority Model (`doc/agents/priority-model.md`)](priority-model.md) · [Label Taxonomy (`doc/agents/label-taxonomy.md`)](label-taxonomy.md) · [How Priorities Work (`pkgs/code-book/book/priorities/how-priorities-work.md`)](../../pkgs/code-book/book/priorities/how-priorities-work.md) · [The Merged Priority List (`pkgs/code-book/book/priorities/the-merged-list.md`)](../../pkgs/code-book/book/priorities/the-merged-list.md)
>
> **Live Baseline (Census B2):** Verified against `developing-today/code@main` via live paginated GraphQL census at **`2026-11-30T11:28Z`** — **`744` open issues** (`2` `priority/critical`, `145` `priority/high`, `445` `priority/normal`, `152` `priority/low`), **`17` open PRs**, **`7,405` closed issues**, **`314` open→open native `blockedBy` edges**, and **`0` Tarjan SCC cycles** (down from the R1 `03:17Z` baseline of `768` open issues / `318` edges).

---

## 1. Quick Rubric: Which `P0–P3` Level to Add to Every New Issue Going Forward

`developing-today/code` does **not** use literal `P0`–`P3` labels. Use the repo's canonical **`priority/*` labels** (mapped 1:1 to `P0–P3` below) and `fleet.queue` v1 stored urgency values:

| Tier | GitHub Label(s) | `fleet.queue` v1 | Importance & Urgency Meaning | Assign to a New Issue When… | Typical Unlock / Leverage Signal |
|---|---|---:|---|---|---|
| **P0** | `priority/critical` | `10` | **Drop everything.** Active harm, broken `main`, security exposure, repo-wide outage, or active emergency architecture cutover. | `main` CI is red (`main-broken`), production/data is at risk, credentials/security are exposed, or an emergency migration blocks core operations right now. | Stops active bleeding or unblocks CI/merges/production across the repo. |
| **P1** | `priority/high` *(+ optional `expedite` = `15` / `next-up` = `25`)* | `20` *(15 / 25)* | **Important AND time-sensitive, or major critical-path leverage.** Ahead of normal work. | Hard external/calendar deadline, substrate defect (Fleet queue, CI/build, Lab hardware, Backup/D1 data plane), or a **hard blocker choking multiple downstream issues/programs** (especially ≥3 transitive dependents). | Unblocks a critical chain, multi-issue milestone, or cross-program seam. |
| **P2** | `priority/normal` *(default)* | `40` | **Ordinary actionable work.** Planned feature, bugfix, or documentation update with normal cadence. | Standard feature slice, contained bug with workaround, normal single-book doc update, or leaf task that does not block an active critical path. | 0–2 local dependents; advances a tracked capability without halting other lanes. |
| **P3** | `priority/low` | `70` | **Nice to have / deferrable.** Useful, not time-sensitive. | Polish, non-urgent taxonomy cleanup, speculative research, convenience ergonomics, or cold-backlog ideas to revisit opportunistically. | 0 active blockers; purely opportunistic value. |

### Fast 5-Step Triage Checklist for New Issues
1. **Is `main` broken, data/security exposed, or an active emergency cutover halted?** → **`P0` (`priority/critical`)**.
2. **Does it have a verified near-term deadline, break core execution/data substrate (Tier 0–2), or hard-block ≥3 open issues / another programme?** → **`P1` (`priority/high`)**.
3. **Is it normal planned roadmap work or a contained bug?** → **`P2` (`priority/normal`)** *(the default when unsure)*.
4. **Is it polish, deferred cleanup, or speculative with no time pressure?** → **`P3` (`priority/low`)**.
5. **Apply minimum house labels & wire real blockers:**
   - Always include at least: one `priority/*`, one `kind/*`, one `source/*`, one `status/*`, plus `roadmap/*` or `app/*` where known.
   - **Never** assign legacy `priority/medium` or `priority/very-high`.
   - **Never** mutate `queue/*` labels manually or from hygiene scripts (`queue/*` is a Supabase mirror owned by `fleet-queue`).
   - **Never** inflate a ticket's `priority/*` just because it blocks a higher-priority issue or because you want immediate dispatch — wire a **native GitHub `blockedBy` link** for hard blockers (so pressure inherits cleanly) and use `effort/*` for sizing (`xs <30m`, `s <2h`, `m <1d`, `l multi-day`).
   - Within the same P-tier, execute in **dependency order first**, breaking ties by **downstream unlock count (leverage)**, then **smaller `effort/*`**, then **oldest first**.

---

## 2. Master Execution Order: Graph, Issue Hygiene & Book Remediation (`P0 → P3`)

Ordered strictly by **risk → transitive unlock leverage → dependency hygiene → documentation → governance**, reconciled to **`2026-11-30T11:28Z`**:

### P0 — Immediate Unblocks, Critical Issues & Stale-State Clearances (Do First)

| Order | Item | Repo Label | Importance | What It Unlocks (Live `11:28Z` Verified) | Trackers / Exact Targets |
|---:|---|---|---|---|---|
| **P0.1** | **Fix `main-broken` mcpx CI failure** | `priority/critical` | `main` CI red blocks clean verification & merges across MCPX. | Restores green `main` on `pkgs/mcpx` (`PR-01` fixes e2e leaked processes and macOS supervisor grace timing; `#3016` closed `07:31Z`, `#16797` closed `03:17Z`). | `#16561` *(open)* |
| **P0.2** | **Unblock & clean `#14866` Workers + D1 emergency cutover** | `priority/critical` | Active Cloudflare-first architecture emergency reshaping Tiers 0, 2, and 5 (overturning PM-Stack's old Workers no-go). | Unblocks CF-2..CF-12 queue & PM migration chain (`#14941`/`#14948` closed; `#14942`, `#14943`, `#14946`, `#14952`, `#17168` open) across Fleet, PM-Stack, and Code Book. | `#14866`, `#14942`, `#14943`, `#14946`, `#14952`, `#17168` *(open)* |
| **P0.3** | **Audit & close/re-scope remaining landed root bottleneck `#9434`** | `priority/high` *(P0 leverage)* | Former roots `#9443` and `#9491` **closed live at `09:12Z`**, leaving `#9434` (PR `#13341` merged) as the sole open top root choking the 65-node `pm-orchestration` / Fleet DAG. | **Massive unlock:** `#9434` alone blocks **51 transitive** (`14` direct) open downstream issues. | `#9434` *(open)*; `#9443` & `#9491` *(closed `09:12Z`)* |
| **P0.4** | **Decide parked high-fan-out root `#8581`** | `priority/high` | Parked root (`user/review`) choking the lower half of the 65-node Fleet/PM component (depth 10). | Unblocks or cleanly decouples **21 transitive** (`5` direct) downstream issues (`#9506 → #9447 → … → #9489`). *(Former root `#9084` [owned by `app/pm-stack`, NOT ID] closed `05:13Z`; its dependents `#10155` & `#10253` also closed `10:19Z`/`10:06Z`, leaving `#10156`, `#10170`, `#10171`, `#10173`, `#10194` open.)* | `#8581` *(open)*; `#9084` *(closed `05:13Z`)* |
| **P0.5** | **Clear remaining silently unblocked & stale blocked issues** | `priority/high` / `normal` | Down from `5 → 1` live silently unblocked issue by `11:28Z`: `#8231` closed `10:54Z` (PR `#17160`), `#6276`/`#9091`/`#10279` cleared, `#14403` legitimately blocked on CA gates `#9155`/`#13685`. | Immediately clears **`#10168`** (blocked solely on newly closed `#10155` @ `10:19Z`) plus remaining D5-(c) stale blocked labels (incl. `#12448`). | `#10168` *(silently unblocked)*; `#8231` *(closed)*; `#14403` *(legitimately blocked)* |
| **P0.6** | **Reconcile remaining `status/in-progress` issue with open native blocker** | `priority/high` | Down from `7 → 1` live violations: `#5203`, `#9448`, `#9517`, `#14251`, `#14943`, and `#14946` were all fixed live by `11:28Z`. | Preserves umbrella `#1400` by narrowing its native edge `#1400 ← #1248` to the specific blocked sub-slice. | `#1400 ← #1248` *(only remaining violation)* |
| **P0.7** | **Close remaining Xaltha close-ready issues & advance unblocking PRs** | `priority/high` / `normal` | Removes backlog drag and lands already-built unblocks (several items closed live by `11:28Z`: `#1384`, `#9963`, `#7969`, `#14774`, `#16849`, `#16880`, `#17049`, `#17071`, `#17074`, `#17143`, `#17165`). | Clears remaining Xaltha close-ready `code` issues + `10` personal-repo ruleset records; advancing draft PR **`#16943`** unblocks **3 SAML issues** (`#13794–#13796`); external gate **`#16050`** unblocks R2 backup chain (`#15539` → `#15515`/`#15501–#15503`/`#16207`). | PR `#16943`, `#16050`, remaining Xaltha close-ready cohort |

### P1 — Native Dependency Graph Hygiene & Cycle-Safe Wiring

| Order | Item | Repo Label | Importance | What It Unlocks (Live `11:28Z` Verified) | Trackers / Exact Targets |
|---:|---|---|---|---|---|
| **P1.1** | **Fix the `#6073 ↔ #6067/#6068` Lab switch cycle-inversion trap BEFORE wiring** | `priority/high` | Live native edges (`#6067 ← #6073/#6074/#6075`, `#6068 ← #6067`, `#6077 ← #6073/#6074/#6075`) still invert Drew's `2026-11-12` physical sequence (switches after router/mesh). Naive wiring creates a **cycle**. | Keeps the repo DAG 100% acyclic (`0` Tarjan SCC cycles) and fixes Lab Tier 1 hardware build-out order (requires `--confirm-inversion-flip` after owner sign-off because `#6073` carries `user/escalated`). | `#6073`, `#6067`, `#6068`, `#6074`, `#6075`, `#6077` |
| **P1.2** | **Prune remaining `29` stale closed `blockedBy` edges across `20` open issues** | `priority/high` | Live pruning already reduced stale closed edges **`125 → 29`** (`#10267` dropped **`26 → 0`** live!). | Restores 100% accurate blocker counts across the remaining `20` open issues; completes `#14863` tranche R1. | `#14863`, remaining `20` issues (`#10267` cleared) |
| **P1.3** | **Wire cycle-safe prose-only native edges + 4 book-level gates** | `priority/high` / `normal` | Prose-only blockers are invisible to Fleet scheduling and pressure inheritance (Charter §12 violation). | Prevents premature claims on hidden dependencies (`#13105 → #13107`, `#11757 ← #11754`, `#1086 → #10697`, etc.) with iterative Tarjan SCC 0-cycle gate and dual-endpoint safety stops; tracks **7 cross-repo dependencies** (`opencode`, `openchamber`, `darwin-nix`, `dezren39/fleet`). | `scripts/graph-hygiene/` `p1-edges` manifest (E.1, E.2, 4 book gates) |
| **P1.4** | **Add `status/blocked` to remaining `27` open-blocked issues missing blocked labels** | `priority/normal` | Down from **`46 → 27`** live by `11:28Z`. Stops intake ladders from surfacing issues that already have open native blockers. | Protects all remaining `27` open-blocked issues across Bedside & Away, Atlas, ID, Fleet, and PM-Stack. | `scripts/graph-hygiene/` `p1-edges` subcommand |

### P2 — Book Consolidation, Missing Chapters & Broken Link Repairs

| Order | Item | Repo Label | Importance | What It Unlocks | Trackers / Exact Targets |
|---:|---|---|---|---|---|
| **P2.1** | **Repair broken published/relative links + `#16849` Bedside reconciliation** | `priority/normal` | Published GitHub Pages docs shipped 404 cross-book links (MCPX deploys at the site root `/code/`, not a separate `mcpx` subpath). | Restores working navigation across Atlas, ID, Fleet, and Code Book (`PR-02` integrated on `series/p0-p3-remediation`). | `PR-02` (`pkgs/{atlas-search,id,fleet,code-book}/book/`) |
| **P2.2** | **Consolidate contradictory duplicate book maps (ID & Fleet)** | `priority/normal` | ID had 4+ conflicting maps and Fleet had two contradicting 190-row maps. | Single source of truth per book (`pkgs/id/book/research/current-issue-map.md` in `PR-03`, `pkgs/fleet/book/operations/program-issue-map.md` in `PR-04`); fixes `#9084` misattribution and separates `pm-orchestration`. | `PR-03` (`#13240`), `PR-04` (`#13272`) |
| **P2.3** | **Create missing chapters & run Code Book Census B2** | `priority/normal` | PM-Stack lacked `high-level-roadmap.md`; Lab lacked `roadmap/issue-map.md`; Code Book was frozen at `2026-11-23`. | Brings all 7 mdBooks + Bedside & Away + this playbook into `2026-11-30` parity (`PR-05` Lab, `PR-06` PM-Stack, `PR-07` Atlas/MCPX/Bedside, `PR-08` Code Book Census B2 + single playbook). | `PR-05`, `PR-06`, `PR-07`, `PR-08` |

### P3 — Structural Hygiene, Label Taxonomy & CI Automation Governance

| Order | Item | Repo Label | Importance | What It Unlocks (Live `11:28Z` Verified) | Trackers / Exact Targets |
|---:|---|---|---|---|---|
| **P3.1** | **Reparent `56` open issues off closed native parents + fix `#1184` 100-cap** | `priority/low` | Open work orphaned under closed epics (`58 → 56` live); **`#1184` remains at `100/100`** (`5` open / `95` closed, HTTP 422 blocking `#9060`). | Detaches `#1184`'s `95` closed sub-issues (preserving its `5` open children) to unblock `#9060`; cleans closed-parent rollups under Charter §2 and `#10389` Design Mill hierarchy. | `#1184`, `#9060`, `scripts/graph-hygiene/` `p3-hierarchy` subcommand |
| **P3.2** | **Normalize label taxonomy & queue/status state** | `priority/low` | Eliminates legacy/conflicting labels that confuse intake filters and dashboards. | Migrates **`135` legacy `status:*`** labels (`144 → 135` live), resolves **`47` multi-status `status/*` collisions** (`96 → 47` live), audits `queue/*` vs `status/*` contradictions (read-only — never mutates `queue/*`), and triages stale draft PRs (`#14826`, `#13371`). | `scripts/graph-hygiene/` `p3-hierarchy` subcommand |
| **P3.3** | **Automate live book validation, Mermaid DAGs & link checks in CI** | `priority/low` | At ~859 commits/27h, hand-maintained book issue maps decay within days. | Permanently prevents book drift via `scripts/docs-check/check_books.py` (`create-missing=false`, relative & cross-book URLs, tables, `H1==SUMMARY`, Mermaid syntax, live GraphQL generator) wired into all 7 `.github/workflows/*-docs.yml` (`PR-10`). | `PR-10` (`scripts/docs-check/`, `.github/workflows/*-docs.yml`) |

---

## 3. Programme Backlog Mapping: Code Book Tiers 0–6 → `P0–P3`

How the repository's **product & infrastructure roadmap** ([`pkgs/code-book/book/priorities/the-merged-list.md`](../../pkgs/code-book/book/priorities/the-merged-list.md), 30 items + 2 live critical overrides, Census B2 `2026-11-30T11:28Z`) maps onto `P0–P3` by **substrate-before-surfaces** dependency order:

| `P` Tier | Mapped Programmes / Code Book Tiers | Importance (Why This Tier) | Primary Unlocks | Key Live Open Trackers (`2026-11-30T11:28Z`) |
|---|---|---|---|---|
| **P0** *(Critical / Emergency)* | **Live Emergencies (Tier 0 Override):**<br>• `main-broken` mcpx CI<br>• Emergency Cloudflare-first Workers + D1 cutover | Active `main` breakage + live infrastructure pivot overturning prior PM-Stack Workers no-go. | Unblocks green `main` on MCPX (`PR-01`) and all Workers/D1 queue & PM cutover slices (`#14942–#14952`, `#17168`). | `#16561` (`priority/critical`), `#14866` (`priority/critical`) |
| **P1** *(Substrate & High-Leverage Foundations)* | **Tier 0 — Execution substrate (Fleet):** Items 1–3 (Queue correctness, Containerised build/compile, Transport & P2P auth)<br>**Tier 1 — Physical substrate (Lab):** Items 4–6 (Switches racked, Servers online, Talos + Cozystack)<br>**Tier 2 — Data substrate (Atlas/Backups):** Items 7–11 (Backup mesh, Ingest automation, Coverage, Provenance, Turso→D1 storage) | Substrate carries every downstream programme; defects here corrupt evidence, halt builds, or risk data loss. | Unlocks cluster builds, self-hosted ID worlds (`#1086 → #10697`), trustworthy Atlas corpus, and safe storage migration. | `#13272`, `#13765`, `#13752`, `#13926`, `#13920`, `#1086`, `#1817`, `#6077`, `#14017`, `#3125`, `#9093`, `#5670`, `#13105`, `#13844`, `#16050`, `#17168` |
| **P2** *(Core Product Platforms & Surfaces)* | **Tier 3 — Search intelligence (Atlas/ID):** Items 12–15 (Atlas↔ID, Rerank [`#10173 → #10189`], Multi-client service [`#17146 → #8625`], ID apps on one graph)<br>**Tier 4 — ID platform build-out:** Items 16–24 (Store, Dynamic hosting, Federation, Scale 10×/100×, Currencies v1, IndexedDB [`#10192`/`#17070`], Android, Service-worker offline, ESP32)<br>**Tier 5 — Gateway, PM & Fork surfaces:** Items 25–28 (mcpx completion [`#1950` open], PM stack completion [`#14048/#14059/#14084/#14107`, `#1184` cap], OpenCode/OpenChamber forks, Fleet secrets/CA/quota [Item 28 S3 deadline elapsed `02:30Z`]) | Core user-facing capabilities and developer surfaces that consume Tiers 0–2. | Unlocks end-user apps, multi-tenant search, hosted ID federation, and unified PM/fork workflows. | `#5755`, `#9109`, `#10173`, `#10189`, `#17146`, `#8625`, `#13880`, `#10192`, `#6276`, `#10697`, `#6281`, `#2292`, `#17070`, `#5783`, `#1950`, `#13264`, `#5007`, `#9060`, `#13504`, `#14048`, `#14059`, `#14084`, `#14107`, `#1184`, `#730`, `#9155`, `#13591`, `#13948`, `#17140–#17142`, `#11967` (Bedside & Away) |
| **P3** *(Record, Registers & Governance)* | **Tier 6 — The record itself:** Items 29–30 (Design-register burn-down, Books & Spaces) + repo-wide taxonomy/reparenting/CI-doc automation | Describes and gates the work rather than blocking execution; best automated so it scales with velocity. | Keeps human/agent situational awareness accurate without manual census churn (all 7 mdBooks now live; `#13900`, `#13905`, `#9443` closed). | `#8986`, `#9444`, `#13871`, `#13240`, `#13920`, `#13910`, `#14863` |

---

## 4. Standing Maintenance Rules
1. **Re-prioritisation is never silent:** Record why an item moved up/down (new hard blocker, landed deliverable, deadline change, strategic pivot) in an issue comment per [`how-priorities-work.md`](../../pkgs/code-book/book/priorities/how-priorities-work.md).
2. **Don't duplicate the priority contract:** If [`doc/agents/priority-model.md`](priority-model.md) or [`doc/agents/label-taxonomy.md`](label-taxonomy.md) changes band definitions or queue values, update Section 1 here to match.
3. **Refresh Section 2 & 3 on major shifts:** Re-verify live open counts via GraphQL before batch mutations — at ~859 commits/27h, root statuses change hourly (for example, `#9084`, `#9443`, `#9491`, `#8231`, `#17074`, and `#17143` all closed within hours of the initial `03:17Z` snapshot).

---

## 5. Graph Hygiene Automation & Class [C] Safety-Stop Escalation Ledger

### Automated Tooling (`PR-09` & `PR-10`)
- **Graph Hygiene Toolkit (`PR-09`):** `scripts/graph-hygiene/hygiene.py` (pure Python 3.12 stdlib, defaults to read-only `--dry-run`, enforces `--batch-size 1..25`, `--cooldown-minutes 15`, iterative Tarjan SCC 0-cycle gate, and dual-endpoint safety checks):
  ```bash
  # Read-only DAG verification & staged remediation previews (zero mutations):
  PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/graph-hygiene/hygiene.py verify-dag
  PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/graph-hygiene/hygiene.py p0-blockers --dry-run
  PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/graph-hygiene/hygiene.py p0-audit --dry-run
  PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/graph-hygiene/hygiene.py p1-edges --prune-closed --dry-run
  PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/graph-hygiene/hygiene.py p3-hierarchy --dry-run
  PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/graph-hygiene/hygiene.py class-c --dry-run
  # Explicit write-scoped operator apply (requires write token; never auto-runs):
  PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/graph-hygiene/hygiene.py p1-edges --prune-closed --batch-size 25 --apply --audit-log /tmp/hygiene_p1.json
  ```
- **Documentation & CI Validator (`PR-10`):** `scripts/docs-check/check_books.py` (validates `create-missing=false`, relative & cross-book Pages URLs, Markdown tables, `H1==SUMMARY`, Mermaid fences, and live GraphQL issue-map freshness across all 7 `.github/workflows/*-docs.yml`).

### Hard Safety-Stop Contract (Non-Negotiable)
1. **5 Hard Safety-Stop Labels:** Automation MUST NEVER mutate (close, edit labels, or rewire dependencies/parents on) any issue or co-mutated endpoint carrying:
   - `held`
   - `user/owned`
   - `do-not-merge`
   - `do-not-auto-edit`
   - `user/escalated`
   *(Items carrying `user/review` are likewise held for human decision unless explicitly overridden by the owner.)*
2. **Zero `queue/*` Mutations:** Never add or remove `queue/*` labels via GitHub scripts — `queue/*` is a read-only Supabase mirror reconciled exclusively by `fleet-queue`.
3. **Zero `ProjectsV2` Mutations:** Automated hygiene scripts strictly prohibit `ProjectsV2` GraphQL mutations.

### Class [C] Non-Mutating Escalation Ledger (**91** Entries)
Tracked machine-readably in `scripts/graph-hygiene/class_c_ledger.json` and `scripts/graph-hygiene/CLASS_C_LEDGER.md` (zero automatic mutations — human/owner or external-system action required):

| Class [C] Category | Count | Escalation Boundary & Required Action |
|---|---:|---|
| **D5-a Hardware / Human / Held Gates** | **58** | Physical Lab bring-up & electrician/power capacity (`#1080`, `#1083`, `#1095`–`#1097`, `#6070`), owner design/product decisions (`#194`, `#1054`, `#8807`, `#8809`, `#8810`, `#15008`), flag-held/stand-down gates (`#1093`, `#1377`, `#1658`, `#4904`, `#14718`), and `#1184`-capped hierarchy (`#9060`). |
| **Shipped Tracking Homes** | **20** | Long-lived tracking-home issues (e.g., `#8820`, `#8832`, `#8833`) retained intentionally as operational anchors — never auto-close. |
| **External Boundaries** | **3** | (1) **`#16050`** Cloudflare R2 secret/write-access sync blocking `#15539` → `#15515`/`#15501–#15503`/`#16207`; (2) private sister repo **`dezren39/hatch-personal`** (outside integration visibility); (3) **`ProjectsV2`** board/field mutations (strictly forbidden for automated tooling). |
| **Held / `DO NOT MERGE` Pull Requests** | **10** | Open PRs explicitly held by owner or carrying `do-not-merge` / draft gates — never auto-merge or auto-close. |
| **Total Class [C] Non-Mutating Entries** | **91** | **Audit & escalate only (`scripts/graph-hygiene/hygiene.py class-c --dry-run`).** |
