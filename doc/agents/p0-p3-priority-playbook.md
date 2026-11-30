> **Home:** This playbook lives at `doc/agents/p0-p3-priority-playbook.md`; its tracking issue is [#17071](https://github.com/developing-today/code/issues/17071). Canonical siblings: [`priority-model.md`](priority-model.md) · [`label-taxonomy.md`](label-taxonomy.md) · [How Priorities Work](../../pkgs/code-book/book/priorities/how-priorities-work.md) · [The Merged Priority List](../../pkgs/code-book/book/priorities/the-merged-list.md).
>
> Refs #17071.

# P0–P3 Priority Playbook: Execution Order, Importance, Unlocks & New-Issue Triage Guide

> **Purpose:** Single reference combining (1) **rough guidelines for which `P0–P3` tier to assign every new issue going forward**, (2) the **ordered P0 → P3 execution & graph-remediation sequence** with importance and exact live unlock counts, and (3) how the **Code Book's 30-item programme backlog (Tiers 0–6)** maps onto `P0–P3`.
>
> **Canonical Siblings:** [The Priority Model (`doc/agents/priority-model.md`)](priority-model.md) · [Label Taxonomy (`doc/agents/label-taxonomy.md`)](label-taxonomy.md) · [How Priorities Work (`pkgs/code-book/book/priorities/how-priorities-work.md`)](../../pkgs/code-book/book/priorities/how-priorities-work.md) · [The Merged Priority List (`pkgs/code-book/book/priorities/the-merged-list.md`)](../../pkgs/code-book/book/priorities/the-merged-list.md)
>
> **Live Baseline:** Verified against `developing-today/code@main` (`HEAD = 957850c8b1ece7fa7ee07f092cf2881ae7d5b795`, full 768-issue GraphQL DAG snapshot `2026-11-30T03:16Z–03:17Z`, re-checked for key root status at `2026-11-30T05:44Z`, 756 open issues).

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
   - **Never** inflate a ticket's `priority/*` just because it blocks a higher-priority issue or because you want immediate dispatch — wire a **native GitHub `blockedBy` link** for hard blockers (so pressure inherits cleanly) and use `effort/*` for sizing (`xs <30m`, `s <2h`, `m <1d`, `l multi-day`).
   - Within the same P-tier, execute in **dependency order first**, breaking ties by **downstream unlock count (leverage)**, then **smaller `effort/*`**, then **oldest first**.

---

## 2. Master Execution Order: Graph, Issue Hygiene & Book Remediation (`P0 → P3`)

Ordered strictly by **risk → transitive unlock leverage → dependency hygiene → documentation → governance**.

### P0 — Immediate Unblocks, Critical Issues & Stale-State Clearances (Do First)

| Order | Item | Repo Label | Importance | What It Unlocks (Live Verified) | Trackers / Exact Targets |
|---:|---|---|---|---|---|
| **P0.1** | **Fix `main-broken` mcpx CI failure** | `priority/critical` | `main` CI red blocks clean verification & merges across MCPX. | Clears the sole remaining open blocker of `#3016` (after PR `#17060` closed `#16797`) and restores green `main` on `mcpx`. | `#16561` *(open)* |
| **P0.2** | **Unblock & clean `#14866` Workers + D1 emergency cutover** | `priority/critical` | Active Cloudflare-first architecture emergency reshaping Tiers 0, 2, and 5 (overturning PM-Stack's old Workers no-go). | Unblocks CF-2..CF-12 queue & PM migration chain (`#14942–#14952`) and aligns live execution across Fleet, PM-Stack, and Code Book. | `#14866`, `#14943`, `#14946`, `#14952` *(open)* |
| **P0.3** | **Audit & close/re-scope the top 3 already-landed root bottlenecks** | `priority/high` *(P0 leverage)* | All 3 roots already have landed deliverables on `main` yet remain open, choking the repo's deepest 65-node `pm-orchestration` / Fleet DAG (depths 14–16). | **Massive unlock:** `#9434` blocks **51 transitive** (14 direct; PR `#13341` merged), `#9443` blocks **48 transitive** (3 direct; PR `#14705` merged, Xaltha close-ready), `#9491` blocks **32 transitive** (3 direct; `selection.rs` PR `#15186` on `main`). Unlocks more work than merging all 24 open PRs combined. | `#9434`, `#9443`, `#9491` *(all open as of `05:44Z`)* |
| **P0.4** | **Decide parked high-fan-out root `#8581`** | `priority/high` | Parked root choking the lower half of the 65-node Fleet/PM component (depth 10). | Unblocks or cleanly decouples **21 transitive** (5 direct) downstream issues (`#9506 → #9447 → … → #9489`). *(Note: former #5 root `#9084` closed between `03:17Z` and `05:44Z` — verify its 7 Atlas/ID dependents `#10155`, `#10156`, `#10170`, `#10171`, `#10173`, `#10194`, `#10253`.)* | `#8581` *(open)*; verify `#9084` *(closed)* dependents |
| **P0.5** | **Clear all 5 silently unblocked issues + 9 stale blocked labels** | `priority/high` / `normal` | Ready work sitting invisible to the queue because all native blockers already closed. | Immediately returns **5 ready issues** to actionable intake (`#6276`, `#8231`, `#9091` [unblocks `#9576`/`#12304`], `#10279`, `#14403`) + **9 D5-(c) stale blocked issues** (including `#12448` / `#1241`). | `#6276`, `#8231`, `#9091`, `#10279`, `#14403` *(all open as of `05:44Z`)* |
| **P0.6** | **Fix all 7 `status/in-progress` issues with open native blockers** | `priority/high` | Prevents wasted agent claims and false progress reporting on blocked work. | Eliminates 7 active workflow violations across PM-Stack, Fleet, Lab, and Backup mesh. | `#5203`, `#9448`, `#9517`, `#14251`, `#14943`, `#14946` (flip to `status/blocked`); `#1400` (narrow edge to blocked sub-slice) |
| **P0.7** | **Close remaining Xaltha close-ready issues & advance unblocking PRs** | `priority/high` / `normal` | Removes backlog drag and lands already-built unblocks. | Clears **23 open close-ready `code` issues** + **10 personal-repo ruleset records**; advancing draft PR **`#16943`** unblocks **3 SAML issues** (`#13794–#13796`); **`#16050`** unblocks R2 backup chain (`#15539`, `#16207`, `#15501–#15503`). | PR `#16943`, `#16050`, `#17053`, `#17056`, Xaltha 23-issue list |

### P1 — Native Dependency Graph Hygiene & Cycle-Safe Wiring

| Order | Item | Repo Label | Importance | What It Unlocks | Trackers / Exact Targets |
|---:|---|---|---|---|---|
| **P1.1** | **Fix the `#6073 ↔ #6067/#6068` Lab switch cycle-inversion trap BEFORE wiring** | `priority/high` | Live native edges (`#6073 → #6067 → #6068`) invert Drew's `2026-11-12` physical sequence (switches after router/mesh). Naive wiring creates a **cycle**. | Keeps the repo DAG 100% acyclic (0 SCC cycles) and fixes Lab Tier 1 hardware build-out order. | `#6073`, `#6067`, `#6068`, `#6074`, `#6075` |
| **P1.2** | **Prune all 125 stale closed `blockedBy` edges across 61 open issues** | `priority/high` | Stale closed edges distort readiness, queue pressure, and human triage (`#10267` alone has **26 closed blockers**). | Restores accurate blocker counts across 61 open issues; completes Felix `0640-JF` `#14863` tranche R1. | `#14863`, `#10267` + 60 issues (Repo-Wide Audit Appendix A) |
| **P1.3** | **Wire all 50 cycle-safe prose-only native edges + 4 book-level gates** | `priority/high` / `normal` | Prose-only blockers are invisible to Fleet scheduling and pressure inheritance (Charter §12 violation). | Prevents premature claims on **50+ hidden dependencies** (`#13105 → #13107`, `#11757 ← #11754`, `#1086 → #10697`, `#15397 → #9963`, etc.) and establishes a tracking rule for **7 cross-repo dependencies** (`opencode`, `openchamber`, `darwin-nix`, `dezren39/fleet`). | Repo-Wide Audit Appendix E.1 & E.2 |
| **P1.4** | **Add `status/blocked` to all 46 open-blocked issues missing blocked labels** | `priority/normal` | Stops queue/intake ladders from surfacing issues that already have open native blockers. | Protects **46 open-blocked issues** (including 5 Bedside & Away workstreams `#9366/#9368/#9370–#9372`, `#8625`, `#6304`, `#14952`, `#17050/#17051`, `#14017`). | Repo-Wide Audit Appendix C |

### P2 — Book Consolidation, Missing Chapters & Broken Link Repairs

| Order | Item | Repo Label | Importance | What It Unlocks | Trackers / Exact Targets |
|---:|---|---|---|---|---|
| **P2.1** | **Repair all 5 broken published/relative links + 1 broken Markdown table** | `priority/normal` | Published GitHub Pages docs ship 404 cross-book links (because MCPX deploys at `/code/`, not `/code/mcpx/`). | Restores working navigation across Atlas (`L90`), ID (`L102`), Fleet (`L54`, `L60`), Code Book (`systems/bedside-and-away.md:147`), and fixes `pkgs/id/book/research/issue-map.md:47`. | `pkgs/atlas-search/book/`, `pkgs/id/book/`, `pkgs/fleet/book/`, `pkgs/code-book/book/` |
| **P2.2** | **Consolidate contradictory duplicate book maps (ID & Fleet)** | `priority/normal` | ID has 4+ conflicting maps (67.1% closed) and Fleet has two 190-row maps contradicting on 36 blocker sets & 86 labels. | Single source of truth per book; removes `#9084` misattribution in ID, separates `pm-orchestration` in Fleet, adds `dezren39/fleet#127/#128/#133`. | `#13240` (ID), `#13272` (Fleet) |
| **P2.3** | **Create missing chapters & run Code Book Census B2** | `priority/normal` | PM-Stack omits 95% of live PM issues and lacks `high-level-roadmap.md`; Lab has no issue-map chapter; Code Book is frozen at `2026-11-23` (misses `#14866`, `#16561`, elapsed Item 28 deadline). | Brings all 7 mdBooks + Bedside & Away back in sync with live GitHub (closes the 48.3% repo-wide book-coverage gap). | New `pm-stack/book/development/high-level-roadmap.md`, `pkgs/lab/book/roadmap/issue-map.md`, Code Book Census B2 |

### P3 — Structural Hygiene, Label Taxonomy & CI Automation Governance

| Order | Item | Repo Label | Importance | What It Unlocks | Trackers / Exact Targets |
|---:|---|---|---|---|---|
| **P3.1** | **Reparent 58 open issues off 26 closed native parents + fix `#1184` API cap** | `priority/low` | Open work orphaned under closed epics (`#9207`, `#9203`, `#9110`, `#9200`, `#2056`); `#1184` hit GitHub's hard 100-sub-issue cap (HTTP 422 blocking `#9060`). | Clean epic rollups under Charter §2; unblocks `#9060` sub-issue linking and unifies `#10389–#10405` Design Mill hierarchy. | `#1184`, `#9060`, Repo-Wide Audit Appendix F |
| **P3.2** | **Normalize label taxonomy & queue/status state** | `priority/low` | Eliminates legacy/conflicting labels that confuse intake filters and dashboards. | Migrates **144 legacy `status:*`** (`status:in-review` 87, `status:to-do` 57), resolves **25 `queue/*` vs `status/*` contradictions** (Appendix G.1) & **96 multi-status collisions**, triages stale draft PRs (`#14826`, `#13371`). | Repo-Wide Audit Appendix G.1 |
| **P3.3** | **Automate live book issue maps, Mermaid DAGs & link checks in CI** | `priority/low` | At ~859 commits/27h, hand-maintained book issue maps decay 26%–97% within a week. | Permanently prevents book drift by generating live issue-map tables, Mermaid DAG blocks (currently 0 across 538 `.md` files), and broken-link checks inside `*-docs.yml`. | `.github/workflows/*-docs.yml` |

---

## 3. Programme Backlog Mapping: Code Book Tiers 0–6 → `P0–P3`

How the repository's **product & infrastructure roadmap** (`pkgs/code-book/book/priorities/the-merged-list.md`, 30 items + 2 live critical additions) maps onto `P0–P3` by **substrate-before-surfaces** dependency order:

| `P` Tier | Mapped Programmes / Code Book Tiers | Importance (Why This Tier) | Primary Unlocks | Key Live Trackers (`2026-11-30`) |
|---|---|---|---|---|
| **P0** *(Critical / Emergency)* | **Live Emergencies (missing from Census B):**<br>• `main-broken` mcpx CI<br>• Emergency Cloudflare-first Workers + D1 cutover | Active `main` breakage + live infrastructure pivot overturning prior PM-Stack Workers no-go. | Unblocks MCPX merges (`#3016`) and all Workers/D1 queue & PM cutover slices (`#14942–#14952`). | `#16561` (`priority/critical`), `#14866` (`priority/critical`) |
| **P1** *(Substrate & High-Leverage Foundations)* | **Tier 0 — Execution substrate (Fleet):** Items 1–3 (Queue correctness, Containerised build/compile, Transport & P2P auth)<br>**Tier 1 — Physical substrate (Lab):** Items 4–6 (Switches racked, Servers online, Talos + Cozystack)<br>**Tier 2 — Data substrate (Atlas/Backups):** Items 7–11 (Backup mesh, Ingest automation, Coverage, Provenance, Turso→D1 storage) | Substrate carries every downstream programme; defects here corrupt evidence, halt builds, or risk data loss. | Unlocks cluster builds, self-hosted ID worlds (`#1086 → #10697`), trustworthy Atlas corpus, and safe storage migration. | `#13272`, `#13765`, `#13752`, `#13920`, `#1080`, `#1083`, `#1086`, `#14017`, `#3125`, `#9093`, `#5670`, `#13105`, `#13844`, `#16050` |
| **P2** *(Core Product Platforms & Surfaces)* | **Tier 3 — Search intelligence (Atlas/ID):** Items 12–15 (Atlas↔ID, Rerank [0 open trackers—refresh], Multi-client service, ID apps on one graph)<br>**Tier 4 — ID platform build-out:** Items 16–24 (Store, Dynamic hosting, Federation, Scale 10×/100×, Currencies v1, IndexedDB [0 open trackers—refresh], Android, Service-worker offline, ESP32)<br>**Tier 5 — Gateway, PM & Fork surfaces:** Items 25–28 (mcpx completion, PM stack completion, OpenCode/OpenChamber forks, Fleet secrets/CA/quota [Item 28 S3 deadline elapsed]) | Core user-facing capabilities and developer surfaces that consume Tiers 0–2. | Unlocks end-user apps, multi-tenant search, hosted ID federation, and unified PM/fork workflows. | `#5755`, `#8625`, `#16880`, `#13880`, `#10192`, `#6276`, `#10697`, `#6281`, `#2292`, `#14774`, `#5783`, `#1384`, `#9963`, `#5007`, `#9060`, `#13504`, `#730`, `#9155`, `#11967` (Bedside & Away) |
| **P3** *(Record, Registers & Governance)* | **Tier 6 — The record itself:** Items 29–30 (Design-register burn-down, Books & Spaces) + repo-wide taxonomy/reparenting/CI-doc automation | Describes and gates the work rather than blocking execution; best automated so it scales with velocity. | Keeps human/agent situational awareness accurate without manual census churn. | `#8986`, `#9443` *(close-ready)*, `#13871`, `#13240`, `#13920` *(note: `#13900` & `#13905` already closed)* |

---

## 4. Standing Maintenance Rules
1. **Re-prioritisation is never silent:** Record why an item moved up/down (new hard blocker, landed deliverable, deadline change, strategic pivot) in an issue comment per `how-priorities-work.md`.
2. **Don't duplicate the priority contract:** If `doc/agents/priority-model.md` or `doc/agents/label-taxonomy.md` changes band definitions or queue values, update Section 1 here to match.
3. **Refresh Section 2 & 3 on major shifts:** Re-verify live open counts via GraphQL before batch mutations — at ~859 commits/27h, root statuses change hourly (for example, `#9084` closed within 2.5 hours of the initial `03:17Z` snapshot).

