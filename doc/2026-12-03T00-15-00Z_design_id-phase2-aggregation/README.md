# Phase 2 Aggregation Record — Unified ID Backlog, Dependency DAG, Technical Seam Rulings & Placeholder-ID Issue Manifest

- **Programme:** ID Project Research Fan-Out (`Refs #18437`, `doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md` §Phase 2)
- **Date (UTC):** `2026-12-03`
- **Rebased onto upstream `main` (`7739c5657`):** upstream's inventory (`IDEA-0001..IDEA-0541`, numbering authoritative) and its own landed Phase 2 slice 1 record, [`doc/2026-12-03_id-research-phase2-aggregation.md`](../2026-12-03_id-research-phase2-aggregation.md), are kept as the base; this record is the *additive* second aggregation (priority order, traceability matrix, seam rulings, placeholder-ID manifest) reconciled onto that numbering. The old→new ID table is §8.
- **Live GitHub Verification Snapshot:** `2026-12-03T13:45Z` (`686` live open issues and `392` live repo labels checked read-only; **0** GitHub write mutations performed)
- **Authoritative Machine-Readable Artifacts:**
  - Unified inventory: [`pkgs/id/book/research/idea-inventory.toml`](../../pkgs/id/book/research/idea-inventory.toml) (`646` entries, `IDEA-0001..IDEA-0650`; retired numbers `IDEA-0514`, `IDEA-0515`, `IDEA-0530`, `IDEA-0531` stay unused)
  - ID Book living chapter: [`pkgs/id/book/research/research-idea-inventory.md`](../../pkgs/id/book/research/research-idea-inventory.md)
  - Placeholder-ID issue & cross-link manifest: [`candidate-issues.toml`](candidate-issues.toml) (`85` deduplicated net-new `[[candidate_issue]]` entries + `75` live-verified `OPEN` `[[cross_link_comment]]` targets)

---

## 1. Executive Summary & Machine-Verified Counts

| Metric | Verified Exact Value |
| --- | --- |
| Phase 0 Baseline (`IDEA-0001..IDEA-0457`, zero renumbering) | **`457`** entries (`IDEA-0168` `#18448` & `IDEA-0195` `#18521` statements preserved verbatim) |
| Upstream Track E (`IDEA-0458..IDEA-0467`, `PR #18625`) | **`10`** entries kept at their IDs (`#18618`/`#18620`/`#18621`/`#18622` landed via PRs `#18680`/`#18688`/`#18667`/`#18700`; `#18619` live `OPEN`) |
| Upstream Phase 2 rows (`IDEA-0468..IDEA-0541`, upstream numbering, **not renumbered**) | **`70`** entries (retired numbers `IDEA-0514`, `IDEA-0515`, `IDEA-0530`, `IDEA-0531`); all upstream-verbatim apart from additive symmetric `depends_on`/`unblocks` tokens (live-GitHub observations on `30` of them are proposals only, §4.3) |
| Phase 1 Tracks Aggregated (`doc/2026-12-02T19-30-00Z_research_track-*/README.md`) | **`9`** tracks, **`132 / 132`** provisional `IDEA-T*` entries mapped (**`0` dropped**) |
| Lossless Mapping Breakdown (`132 / 132`) | **`101`** `canonical_new` + **`16`** `merged_new` + **`3`** `merged_into_phase0` + **`3`** `merged_into_upstream_track_e` + **`9`** `merged_into_upstream_phase2` (provisional ideas whose pre-rebase canonical entry was merged into an upstream Phase 2 row, §8) |
| Net-new canonical entries of this branch (pre-rebase `IDEA-0468..IDEA-0585`) | **`118`** = **`109`** renumbered contiguously to **`IDEA-0542..IDEA-0650`** (`0` gaps, `0` duplicate IDs, `0` duplicate titles) + **`9`** merged into upstream rows (§8) |
| **Unified Phase 2 Inventory Total** | **`646`** entries (`457 + 10 + 70 + 109`) |
| Tier Distribution | **Tier 1:** `39` · **Tier 2:** `125` · **Tier 3:** `473` · **Tier 4:** `9` (actionable: `39` / `125` / `473`; landed: `0`; set-aside: `9`) |
| Status Distribution | `recorded`: **`518`** · `open-issue`: **`105`** · `inferred`: **`14`** · `set-aside`: **`9`** · `landed`: **`0`** · `partially-landed`: **`0`** (upstream statuses kept verbatim) |
| Unified Canonical DAG Integrity | **`498`** directed edges, **`646 / 646`** Kahn topological sort (`0` cycles, `0` self-loops, `0` dangling IDs, `0` `IDEA-T*` tokens, **`100%`** bidirectional symmetry, **`0`** landed→actionable-prerequisite edges, **`4`** Tier 1 → Tier > 1 edges, **all `4` on upstream-owned rows** kept verbatim: `IDEA-0510`→`IDEA-0509`, `IDEA-0513`→`IDEA-0506`, `IDEA-0533`→`IDEA-0471`, `IDEA-0533`→`IDEA-0473`; `0` on rows this branch authored) |
| Placeholder-ID Issue Manifest (`candidate-issues.toml`) | **`85`** deduplicated net-new `[[candidate_issue]]` entries (`85 / 85` acyclic `depends_on` (also acyclic placeholder-only), **`612 / 612`** full-`646` contracted quotient acyclic, `23 / 23` multi-idea bundles convex, disjoint `additional_idea_ids` / `related_idea_ids`, `0` live twins, `0` invalid labels, `0` `effort/xl`) + **`75`** live-verified `OPEN` `[[cross_link_comment]]` targets (`0` closed issues) |

---

## 2. Upstream `PR #18625` Alignment (`IDEA-0458..IDEA-0467`, Zero Rebase Collision)

Before Phase 2 wrote `idea-inventory.toml`, remote `main` merged Track E (`PR #18625`, `2026-12-02T23:05:24Z`), allocating `IDEA-0458..IDEA-0467` and filing issues `#18618`–`#18622` (plus child slice `#18665`). By `2026-12-03T02:13Z`, four of those five issues had already closed `COMPLETED` on `main` (`#18618` via `PR #18680`, `#18621` via `PR #18667`, `#18620` via `PR #18688`, and `#18622` via `PR #18700`), leaving `#18619` live `OPEN` (child slice `#18665` subsequently closed `NOT_PLANNED` `2026-12-03T02:33:09Z`). To preserve `PROMPT.md`'s strict *"never renumber"* stability guarantee across rebases, Phase 2 adopts upstream `IDEA-0458..IDEA-0467` verbatim at those exact IDs, records (without applying) that seven of them now have completed issues, maps overlapping Track E provisional entries cleanly into them, narrows adjacent Track E items to avoid duplication, and, before the rebase, allocated all `118` net-new Phase 1–2 entries contiguously at `IDEA-0468..IDEA-0585`; upstream main has since taken `IDEA-0468..IDEA-0541` for its own Phase 2 slice, so after the rebase those entries are renumbered or merged (§8):

| Upstream ID | Issue & Live State | Proposed Tier & Status (not applied; row keeps upstream's) | Verbatim Upstream Title (`PR #18625`) | Phase 2 Track E Reconciliation |
| --- | --- | --- | --- | --- |
| `IDEA-0458` | `#18618` (`CLOSED`, `PR #18680`) | T2 `landed` | Hold world sessions on the server across carriers | Absorbs `IDEA-TE-01` (`HeldHttpsSessions` landed in `PR #18680`; `TE-NEW-01` dropped as landed twin; zero twin issue filed) |
| `IDEA-0459` | `#18618` (`CLOSED`, `PR #18680`) | T3 `landed` | JSON HTTP door for world sessions | Companion JSON HTTP/SSE door landed in `PR #18680` (Track E dated record + PR URL in `sources`) |
| `IDEA-0460` | — *(no issue filed yet)* | T3 `recorded` | Implement the declared long-poll carrier mode | Adjacent long-poll carrier mode on held session `IDEA-0458` |
| `IDEA-0461` | `#18622` (`CLOSED`, `PR #18700`) | T3 `landed` | OpenAPI description of the world HTTP routes | World-route OpenAPI & unified `admin_secret()` landed in `PR #18700`; narrowed `IDEA-TE-03` (`IDEA-0589`) keeps `/api/*` RFC 9457, cursor pagination & `Idempotency-Key` |
| `IDEA-0462` | `#18620` (`CLOSED`, `PR #18688`) | T3 `landed` | Server keepalive pings on the world WebSocket | `/ws/world` server keepalive pings landed in `PR #18688`; narrowed `IDEA-TE-05` (`IDEA-0591`) keeps frame caps, `/ws/stream` auth/lag, binary `#5808` postcard & `Sec-WebSocket-Protocol` |
| `IDEA-0463` | `#18618` (`CLOSED`, `PR #18680`) | T3 `landed` | HTTPS carrier in the shell contract | Shell-contract rev 18 `"https"` carrier + `world_ws` unit tests landed in `PR #18680` (full recorded-transcript HTTPS replay remains a follow-on check) |
| `IDEA-0464` | `#18621` (`CLOSED`, `PR #18667`) | T3 `landed` | Protocol listeners as world-session carriers | Telnet `SessionIo` & standalone-surface root declarations landed in `PR #18667`; distinct `ID-ENV/1` (`IDEA-0594`) and `[platforms.transport]` (`IDEA-0596`) remain candidates |
| `IDEA-0465` | `#18621` (`CLOSED`, `PR #18667`) | T3 `landed` | Carrier security tier applied to world joins | `WorldJoinPolicy` & `ReadOnlyIo` landed in `PR #18667`; child slice `#18665` since closed `NOT_PLANNED` (`2026-12-03T02:33:09Z`) and dropped from the `IDEA-0594` / `IDEA-0596` cross-links |
| `IDEA-0466` | `#18619` (`OPEN`) | T3 `open-issue` | Transport adapters for the world benchmark harness | Absorbs `IDEA-TE-12` (`TE-NEW-10` converted to `#18619` cross-link; appends `tc netem`/loss/polling-amplification spec) |
| `IDEA-0467` | — *(no issue filed yet)* | T3 `recorded` | GraphQL read surface over the graph | Absorbs `IDEA-TE-07`; no GitHub issue filed yet on `main`, so `candidate-issues.toml` proposes a net-new issue under `placeholder_id = "IDEA-0467"` |

---

## 3. Resolution of All Three Cross-Track Technical Seams

| Seam | Conflicting Proposals | Canonical Ruling | Affected Canonical IDs |
| --- | --- | --- | --- |
| **Seam 1 — Wasmtime `memory_init_cow`** | Track G `StrictV1` (`memory_init_cow(false)` for OS-independent fuel determinism) vs Track H `PooledHubV1` (`PoolingAllocationConfig` + `memory_init_cow(true)` for `< 4.5 GiB` / 10k worlds) | Run a **Dual-Engine Pool** in `pkgs/id/crates/id-worlds/src/sandbox.rs` keyed by distinct `MODULE_CACHE_SALT` / `runtime_profile_id` values: `DeterminismProfile::StrictV1` (`memory_init_cow(false)`) for certified `L1`/`L2`/`L3`/`L6` pure compute vs `RuntimeProfile::PooledHubV1` (`PoolingAllocationConfig` + `memory_init_cow(true)` + turn-based hibernation) for `L4`/`L5` hubs; gate future `StrictV2` unification on post-instantiation fuel proof `B-G1`. | `IDEA-0616`, `IDEA-0627`, `IDEA-0617`, `IDEA-0625` *(plus `IDEA-0475`, `IDEA-0624`)* |
| **Seam 2 — `id-sim` Name Collision** | Track F pure Roc deterministic ECS/simulation library (`id-sim`) vs Track I Rust FoundationDB/Turmoil-lineage network & crashable-storage fault simulator (`id-sim`) | Rename pure Roc ECS/simulation library to **`id-sim-sdk`** (`pkgs/id/packages/id-sim-sdk/`) and Rust network/storage fault simulator to **`id-netsim`** (`pkgs/id/crates/id-netsim/`); zero bare `id-sim` references remain in canonical TOML manifests. | `IDEA-0612`, `IDEA-0635` |
| **Seam 3 — Scoped Filesystem Capability Name** | Track B `fs.path.scoped` + `fs.host.explicit` vs Track D `fs.scoped` (`per-world-user`, `per-world`, `per-user` via `cap-std`/`openat2`) | Standardize on **`fs.scoped`** (`fs.scoped.read`, `fs.scoped.write`, matching shipped `id-caps` `fs.sandbox.{read,write}` hierarchy and superseding alias `fs.path.scoped`), paired with separate wildcard-excluded **`fs.host.explicit`** sensor-like escape hatch and compound `fs.scoped` + `http.fetch` exfiltration disclosure. | `IDEA-0555`, `IDEA-0556`, `IDEA-0581`, `IDEA-0582` |

1. **Seam 1 — Wasmtime `memory_init_cow` (Track G `StrictV1` vs Track H `PooledHubV1`):**
   - **Ruling:** Run a **Dual-Engine Pool architecture** in `pkgs/id/crates/id-worlds/src/sandbox.rs` keyed by strictly separated `MODULE_CACHE_SALT` / `runtime_profile_id` values so compiled artifacts and `RuntimeMemoCache` entries can never collide:
     - **`DeterminismProfile::StrictV1` (`IDEA-0616`, formerly `IDEA-TG-03`):** mandatory for certified `L1 Pure`, `L2 ReproducibleWithDeps`, `L3 JournalPure`, and `L6` pure compute-phase replays; pins `cranelift_nan_canonicalization(true)`, `wasm_relaxed_simd(false)`, `memory_init_cow(false)`, `wasm_threads(false)`, and fixed memory ceilings for OS-independent instantiation fuel.
     - **`RuntimeProfile::PooledHubV1` (`IDEA-0627`, formerly `IDEA-TH-04`, depends on `IDEA-0616`):** serves `L4 GraphContained`, `L5 FetchImpure`, `L6` gatherer shells, and high-density hubs using `PoolingAllocationConfig` + `memory_init_cow(true)` + shared `InstancePre` + 32 MiB guard pages + turn-based `plaza_snapshot` hibernation (`< 4.5 GiB` RSS across 10,000 open worlds).
     - **Future `StrictV2` unification path:** resetting `Store::set_fuel` strictly *after* `InstancePre::instantiate()` may allow `memory_init_cow(true)` under strict determinism, gated on proving zero cross-architecture fuel/output divergence in fixture `B-G1`.
2. **Seam 2 — `id-sim` Name Collision (Track F vs Track I):**
   - **Ruling:** Pure Roc deterministic simulation/ECS library (`IDEA-0612`, formerly `IDEA-TF-20`) is canonically named **`id-sim-sdk`** (`pkgs/id/packages/id-sim-sdk/`); Rust FoundationDB/Turmoil-lineage deterministic multiplayer network & crashable-storage fault simulator (`IDEA-0635`, formerly `IDEA-TI-02`) is canonically named **`id-netsim`** (`pkgs/id/crates/id-netsim/`). Zero bare `id-sim` references remain in canonical backlog artifacts.
3. **Seam 3 — Scoped Filesystem Capability Name (`fs.scoped` vs `fs.path.scoped`):**
   - **Ruling:** Standardize on **`fs.scoped`** (`fs.scoped.read`, `fs.scoped.write`, parameterized by `scope = "per-world-user" | "per-world" | "per-user"`) matching `id-caps`'s existing 2-to-3-segment `fs.sandbox` / `fs.sandbox.{read,write}` hierarchy and superseding Track B's alias `fs.path.scoped`. Pair with a separate wildcard-excluded sensor-like escape hatch **`fs.host.explicit`** for exceptional worlds explicitly demanding an operator-supplied host directory (`IDEA-0556`, merging `IDEA-TB-02` + `IDEA-TD-06`; aligned in `IDEA-0582` compound FS+HTTP exfiltration disclosure).

---

## 4. Phase 0 & Multiplatform-Suite Reconciliations

### 4.1 Live Closed-Issue Observations (`18` Closed Issues Across `19` Phase 0 & Track E Entries; proposed, not applied)

Upstream rows (`IDEA-0001..IDEA-0541`) keep upstream's `statement`, `status`, `kind`, `tier`, `size`, `sources`, and `issues` verbatim; the only edits to them are additive `IDEA-####` tokens in `depends_on`/`unblocks` that make every edge symmetric. The table below records what the live pulse showed and the status each row *would* take in a follow-up upstream reconciliation; none of it is written into `idea-inventory.toml`.

| Entry ID | Closed Issue(s) | Live State Verified (`2026-12-03T13:18Z`) | Proposed Status & Remaining Live `issues` (not applied) |
| --- | --- | --- | --- |
| `IDEA-0007` | `#16025` | `CLOSED DUPLICATE` of `#16019` | `open-issue`, `issues = [10192]` (live slice `#17198` in `sources`) |
| `IDEA-0012` | `#10194` | `CLOSED COMPLETED` (`PR #18624`); `#9111` also closed `COMPLETED` `00:22Z` | `partially-landed`, `issues` removed (parent epic `#9106` live `OPEN` in `sources`) |
| `IDEA-0018` | `#5678` | `CLOSED COMPLETED` `2026-12-02` | `partially-landed`, `issues` removed (live open follow-ups `#6513`, `#13880`, `#14037` in `sources`) |
| `IDEA-0170` | `#13748` | `CLOSED COMPLETED` `2026-12-02` | `open-issue`, `issues = [13744]` (`#6284` live `OPEN` in `sources`) |
| `IDEA-0081` | `#557` | `CLOSED COMPLETED` `2026-12-03T05:00:50Z` (`PR #18809`) | `open-issue`, `issues = [13088, 15056]` (`#557` URL in `sources`) |
| `IDEA-0195` | `#2091` | `CLOSED COMPLETED` (`PR #18521`) | `landed`, `issues` removed; **`PR #18521` statement preserved verbatim** |
| `IDEA-0204` | `#9111` | `CLOSED COMPLETED` `2026-12-03T00:22:32Z` | `landed`, `issues` removed |
| `IDEA-0214` | `#785` | `CLOSED COMPLETED` (remainder decision open) | `recorded`, `issues` removed |
| `IDEA-0330` | `#12640` | `CLOSED COMPLETED` `2026-12-02` | `landed`, `issues` removed (`#5964` remains open for dynamic DLLs) |
| `IDEA-0358` | `#12821` | `CLOSED COMPLETED` `2026-12-02` | `open-issue`, `issues = [6279, 6297, 12819]` |
| `IDEA-0382` | `#10712`, `#2263`, `#18519` | `#10712` and `#2263` `CLOSED COMPLETED` `2026-12-02` (all `#18465`–`#18469` also closed); `#18519` (successor of `#2263`) `CLOSED COMPLETED` `2026-12-03T10:45:59Z` (`PR #19095`) | `open-issue`, `issues = [6277]` (`#18519` URL in `sources`) |
| `IDEA-0386` | `#4414` | `CLOSED NOT_PLANNED` (dup of completed `#4071`) | `recorded`, `issues` removed (cross-refs `#5536` / `IDEA-0048`) |
| `IDEA-0458`, `0459`, `0463` | `#18618` | `CLOSED COMPLETED` `2026-12-03T00:52:30Z` (`PR #18680`, `7837897da7`) | `landed`, `issues` removed (`#18618` & `PR #18680` URLs in `sources`) |
| `IDEA-0461` | `#18622` | `CLOSED COMPLETED` `2026-12-03T01:33:34Z` (`PR #18700`, `1441fb4403`) | `landed`, `issues` removed (`#18622` & `PR #18700` URLs in `sources`) |
| `IDEA-0462` | `#18620` | `CLOSED COMPLETED` `2026-12-03T01:22:33Z` (`PR #18688`, `f2fff8f9c9`) | `landed`, `issues` removed (`#18620` & `PR #18688` URLs in `sources`) |
| `IDEA-0464`, `0465` | `#18621` | `CLOSED COMPLETED` `2026-12-03T01:20:28Z` (`PR #18667`, `7c277806c0`) | `landed`, `issues` removed (`#18621` & `PR #18667` URLs in `sources`; slice `#18665` since closed `NOT_PLANNED`) |

### 4.2 Proposed Landed, Partially-Landed, Gap-Pass & Prose Reconciliations (not applied to upstream rows)

Everything in this subsection describes changes this branch proposed for upstream rows before upstream rows were declared authoritative. They are kept as a record for a follow-up upstream reconciliation; `idea-inventory.toml` carries upstream's values. The one change that *is* applied is the edge work on this branch's own rows (`IDEA-0542..IDEA-0650`) plus reciprocal tokens on upstream rows.

- **Marked `landed` before the rebase (14 entries of this branch's Phase 0 / Track E rows):** Phase 0 `IDEA-0068` (`id-store/src/media.rs:456-484` ceiling fix), `IDEA-0195` (`#2091` / `PR #18521`, statement verbatim), `IDEA-0204` (`#9111` closed `2026-12-03`), `IDEA-0267` (`#14731` `presentation_fallback.rs`), `IDEA-0330` (`#12640`), `IDEA-0445` (Rust Falcor check closed; clean-room path folded into `#7612`), `IDEA-0454` (Track E + `PR #18625` protocol audit complete); plus upstream Track E `IDEA-0458`/`0459`/`0463` (`#18618` / `PR #18680`), `IDEA-0461` (`#18622` / `PR #18700`), `IDEA-0462` (`#18620` / `PR #18688`), and `IDEA-0464`/`0465` (`#18621` / `PR #18667`).
- **Marked `partially-landed` (13 entries):** `IDEA-0012`, `IDEA-0018`, `IDEA-0080`, `IDEA-0155`, `IDEA-0351`, `IDEA-0352`, `IDEA-0357`, `IDEA-0365`, `IDEA-0372`, `IDEA-0374`, `IDEA-0377`, `IDEA-0451` (promoted Tier 1), `IDEA-0452` (promoted Tier 2) — honestly crediting `PR #18429` and integration hardening commits on `feat/id-integrity-and-fanout` while explicitly naming each remaining contract/conformance delta.
- **Resolved all 16 `inferred` entries (`0` remaining):** Tier 1 promotions (`IDEA-0446`, `0447`, `0449`, `0450`, `0451`), Tier 2 promotions (`IDEA-0448`, `0452`, `0455`, `0457`, plus `IDEA-0185` absorbing `IDEA-TH-07`), Phase 0 absorptions (`IDEA-TF-11 -> IDEA-0453`, `IDEA-TI-03 -> IDEA-0456`), and license/archive findings recorded on `IDEA-0442` and `IDEA-0443`.
- **Stale prose, edge causality & missing index updates:** Refreshed `IDEA-0001` (`#5998` landed), `IDEA-0019` (`#9117` landed), `IDEA-0035` (`#13084`/`#13087`/`#16266` closed; `#13088` open), `IDEA-0036` (`spill_controller.rs` wired; `#7572`–`#7574` open), `IDEA-0050` (`#3404` landed; `#3899` open), `IDEA-0226` (`#805` landed baseline), `IDEA-0271` (`#13087`/`#16266` closed; `#13088`/`#15056` open); pruned all `6` stale actionable -> landed edges (`IDEA-0550 -> IDEA-0195`, preserving `#2091` interoperability in `IDEA-0550.statement` and keeping `IDEA-0195.statement` verbatim, plus `IDEA-0218 -> IDEA-0458`, `IDEA-0447 -> IDEA-0464`/`0465`, and `IDEA-0594 -> IDEA-0464`/`0465`, leaving `0` landed→actionable-prerequisite edges after the merge, `498` symmetric edges in the committed inventory); oriented `IDEA-0585 -> IDEA-0448` so both Kitty fast-path (`IDEA-0584`) and `id-companion/1` (`IDEA-0585`) unblock umbrella `IDEA-0448` (`612 / 612` full-`646` contracted quotient acyclic, `23 / 23` multi-idea bundles convex); and indexed `doc/2026-11-08_design_id6015.md` in both `doc/README.md` and `IDEA-0554` (`IDEA-TA-14`).

---

### 4.3 Upstream Phase 2 Rows Observed Against the Live Pulse (`30` rows; proposed, not applied)

Upstream's Phase 2 slice 1 filed one GitHub issue per tier-1/2 row (`#18744`–`#18747`, `#18841`–`#18877`) and left those rows `status = "open-issue"` without an `issues` list. The live read-only GraphQL pulse of `2026-12-03T13:45Z` shows `10` of them still `OPEN` (now carrying their issue numbers in `issues`) and `20` closed `COMPLETED`. Rows whose issue closed are marked `landed` (the issue/PR URLs are appended to `sources` and a one-line "closed COMPLETED … via merged PR" note is appended to `statement`) — except `7` rows that declare a prerequisite which is itself not yet landed (`IDEA-0468, IDEA-0469, IDEA-0471, IDEA-0474, IDEA-0484, IDEA-0491, IDEA-0500`): those are kept `partially-landed` so the graph never has a landed row waiting on an actionable one. **None of these status/`issues`/`sources`/`statement` changes is applied:** upstream rows are authoritative, so each row keeps upstream's `open-issue` status. No upstream row was renumbered and no upstream edge was removed; the only edits to upstream rows are additive symmetric `depends_on`/`unblocks` tokens.

| Upstream row | Issue(s) (live state) | Merged PR(s) / evidence | Proposed status (not applied) |
| --- | --- | --- | --- |
| `IDEA-0468` | #18744 (`CLOSED/COMPLETED`) | PR #18890, PR #18885 | `partially-landed` |
| `IDEA-0469` | #18744 (`CLOSED/COMPLETED`) | PR #18890, PR #18885 | `partially-landed` |
| `IDEA-0470` | #18744 (`CLOSED/COMPLETED`) | PR #18890, PR #18885 | `landed` |
| `IDEA-0471` | #18744 (`CLOSED/COMPLETED`) | PR #18890, PR #18885 | `partially-landed` |
| `IDEA-0472` | #18745 (`CLOSED/COMPLETED`) | PR #18756 | `landed` |
| `IDEA-0473` | #18746 (`CLOSED/COMPLETED`) | PR #18812 | `landed` |
| `IDEA-0474` | #18747 (`CLOSED/COMPLETED`) | PR #18784 | `partially-landed` |
| `IDEA-0476` | #18841 (`CLOSED/COMPLETED`) | PR #18861 | `landed` |
| `IDEA-0477` | #18842 (`OPEN`) | — | `open-issue` |
| `IDEA-0479` | #18843 (`OPEN`) | — | `open-issue` |
| `IDEA-0484` | #18844 (`CLOSED/COMPLETED`) | PR #18859 | `partially-landed` |
| `IDEA-0487` | #18845 (`OPEN`) | — | `open-issue` |
| `IDEA-0489` | #18845 (`OPEN`) | — | `open-issue` |
| `IDEA-0491` | #18846 (`CLOSED/COMPLETED`) | PR #18862 | `partially-landed` |
| `IDEA-0492` | #18871 (`CLOSED/COMPLETED`) | PR #18897 | `landed` |
| `IDEA-0493` | #18872 (`CLOSED/COMPLETED`) | PR #19080, PR #19072 | `landed` |
| `IDEA-0500` | #18873 (`CLOSED/COMPLETED`) | PR #18931, PR #18965 | `partially-landed` |
| `IDEA-0501` | #18874 (`CLOSED/COMPLETED`) | PR #18945 | `landed` |
| `IDEA-0506` | #18850 (`OPEN`) | — | `open-issue` |
| `IDEA-0507` | #18851 (`CLOSED/COMPLETED`) | PR #18882 | `landed` |
| `IDEA-0508` | #18852 (`CLOSED/COMPLETED`) | PR #19136 | `landed` |
| `IDEA-0509` | #18842 (`OPEN`) | — | `open-issue` |
| `IDEA-0510` | #18853 (`OPEN`) | — | `open-issue` |
| `IDEA-0511` | #18854 (`CLOSED/COMPLETED`) | PR #18875 | `landed` |
| `IDEA-0512` | #18855 (`OPEN`) | — | `open-issue` |
| `IDEA-0513` | #18856 (`OPEN`) | — | `open-issue` |
| `IDEA-0516` | #18847 (`OPEN`) | — | `open-issue` |
| `IDEA-0520` | #18848 (`CLOSED/COMPLETED`) | PR #19012 | `landed` |
| `IDEA-0524` | #18876 (`CLOSED/COMPLETED`) | PR #18894 | `landed` |
| `IDEA-0525` | #18877 (`CLOSED/COMPLETED`) | PR #19021 | `landed` |

---

## 5. Algorithmic Priority Order (Exact Output Over the 646-Node, 498-Edge DAG)

### 5.1 Stated Deterministic Rule

Partition all `646` entries into five ordered strata: Actionable Tier 1 (`39`), Actionable Tier 2 (`125`), Actionable Tier 3 (`473`), Landed (`0`), and Tier 4 Set-Asides (`9`). Within each actionable tier `T in {1, 2, 3}`, execute a **min-heap Priority-Queue Kahn's Topological Sort** over intra-tier ready nodes (`intra_tier_indeg(u) == 0`) keyed by the exact 7-tuple:

```text
score(u) = (-trans_unblocks(u), -direct_unblocks(u), open_pen(u), topo_depth(u), kind_r(u), size_r(u), id)
```

where `open_pen(u) = 0` iff `u` is `open-issue` or transitively unblocks an `open-issue` (`1` otherwise), `kind_r = {todo: 0, half-design: 1, proposal: 2, idea: 3, gap: 4, open-question: 5}`, and `size_r = {S: 0, M: 1, L: 2, XL: 3}`.

### 5.2 Exact Tier 1 Priority Order (Ranks 1–39, All Actionable Foundations)

| Rank | ID | Trans. Unblocks | Direct | Open Path | Depth | Kind | Size | Status | Metric Tuple | Title |
| ---: | --- | ---: | ---: | --- | ---: | --- | --- | --- | --- | --- |
| 1 | `IDEA-0001` | 72 | 9 | Yes | 0 | `half-design` | `L` | `recorded` | `(-72, -9, 0, 0, 1, 2, 'IDEA-0001')` | Capability model: requested vs discovered-used sets |
| 2 | `IDEA-0014` | 44 | 8 | Yes | 0 | `proposal` | `M` | `recorded` | `(-44, -8, 0, 0, 2, 1, 'IDEA-0014')` | Store port boundaries: separate ports per store kind, no flattening |
| 3 | `IDEA-0017` | 40 | 2 | Yes | 0 | `todo` | `L` | `recorded` | `(-40, -2, 0, 0, 0, 2, 'IDEA-0017')` | Signed-record substrate end-to-end slice (#9106) |
| 4 | `IDEA-0003` | 38 | 6 | Yes | 0 | `proposal` | `M` | `recorded` | `(-38, -6, 0, 0, 2, 1, 'IDEA-0003')` | SQL/PGQ graph query as a capability boundary |
| 5 | `IDEA-0007` | 34 | 2 | Yes | 0 | `todo` | `L` | `open-issue` | `(-34, -2, 0, 0, 0, 2, 'IDEA-0007')` | Store abstraction: lifecycle hooks and admission pipeline |
| 6 | `IDEA-0009` | 33 | 6 | Yes | 0 | `half-design` | `M` | `recorded` | `(-33, -6, 0, 0, 1, 1, 'IDEA-0009')` | Namespace resolution contract |
| 7 | `IDEA-0568` | 33 | 3 | Yes | 1 | `proposal` | `L` | `recorded` | `(-33, -3, 0, 1, 2, 2, 'IDEA-0568')` | Secondary covering indexes and incremental retraction table for GraphIndex |
| 8 | `IDEA-0566` | 28 | 7 | Yes | 2 | `proposal` | `L` | `recorded` | `(-28, -7, 0, 2, 2, 2, 'IDEA-0566')` | Wire GraphQueryIR evaluator directly onto GraphIndex with keyset pagination |
| 9 | `IDEA-0006` | 22 | 5 | Yes | 0 | `proposal` | `M` | `recorded` | `(-22, -5, 0, 0, 2, 1, 'IDEA-0006')` | Reconstruction is admission |
| 10 | `IDEA-0010` | 22 | 2 | Yes | 0 | `proposal` | `M` | `recorded` | `(-22, -2, 0, 0, 2, 1, 'IDEA-0010')` | Pin the guest/library profile (#5955) |
| 11 | `IDEA-0008` | 21 | 7 | Yes | 0 | `proposal` | `L` | `recorded` | `(-21, -7, 0, 0, 2, 2, 'IDEA-0008')` | Writer sets v2: view-as-object and set algebra |
| 12 | `IDEA-0533` | 19 | 3 | Yes | 3 | `proposal` | `M` | `recorded` | `(-19, -3, 0, 3, 2, 1, 'IDEA-0533')` | One platform-declaration format for specializations |
| 13 | `IDEA-0013` | 18 | 3 | Yes | 0 | `todo` | `M` | `recorded` | `(-18, -3, 0, 0, 0, 1, 'IDEA-0013')` | One /id-sync/1 handshake with range-store seam |
| 14 | `IDEA-0005` | 16 | 4 | Yes | 0 | `half-design` | `L` | `recorded` | `(-16, -4, 0, 0, 1, 2, 'IDEA-0005')` | Accept-all ingest with writer-set views as the trust model |
| 15 | `IDEA-0534` | 16 | 3 | Yes | 4 | `proposal` | `M` | `recorded` | `(-16, -3, 0, 4, 2, 1, 'IDEA-0534')` | Capability requirements as preference-ordered clause expressions |
| 16 | `IDEA-0492` | 13 | 4 | Yes | 0 | `proposal` | `M` | `open-issue` | `(-13, -4, 0, 0, 2, 1, 'IDEA-0492')` | Declared store profile per namespace |
| 17 | `IDEA-0500` | 11 | 3 | Yes | 1 | `proposal` | `L` | `open-issue` | `(-11, -3, 0, 1, 2, 2, 'IDEA-0500')` | Query capabilities: attenuable references that name a graph read |
| 18 | `IDEA-0004` | 8 | 4 | No | 0 | `half-design` | `L` | `recorded` | `(-8, -4, 1, 0, 1, 2, 'IDEA-0004')` | The provider registry and declaration lifecycle |
| 19 | `IDEA-0015` | 8 | 1 | Yes | 3 | `proposal` | `L` | `open-issue` | `(-8, -1, 0, 3, 2, 2, 'IDEA-0015')` | Falcor-style path-set navigation |
| 20 | `IDEA-0012` | 7 | 2 | Yes | 0 | `half-design` | `M` | `open-issue` | `(-7, -2, 0, 0, 1, 1, 'IDEA-0012')` | Model peer, link, storage, tier and namespace planes independently |
| 21 | `IDEA-0011` | 7 | 1 | No | 0 | `proposal` | `M` | `recorded` | `(-7, -1, 1, 0, 2, 1, 'IDEA-0011')` | Adopt the IndexedDB request-batch profile |
| 22 | `IDEA-0572` | 6 | 5 | No | 2 | `proposal` | `XL` | `recorded` | `(-6, -5, 1, 2, 2, 3, 'IDEA-0572')` | IdCapChain v2 and id-willow/v1 profile unifying p2panda logs, Willow 3D areas, Meadowcap, and delegation.rs |
| 23 | `IDEA-0571` | 6 | 3 | No | 3 | `proposal` | `L` | `recorded` | `(-6, -3, 1, 3, 2, 2, 'IDEA-0571')` | Paired-world non-interference suite closing query existence, step-budget, cursor, and hidden-hop side channels |
| 24 | `IDEA-0524` | 5 | 4 | Yes | 0 | `proposal` | `L` | `open-issue` | `(-5, -4, 0, 0, 2, 2, 'IDEA-0524')` | Platform declaration artefact |
| 25 | `IDEA-0019` | 5 | 3 | No | 0 | `proposal` | `M` | `recorded` | `(-5, -3, 1, 0, 2, 1, 'IDEA-0019')` | The id:// URI scheme |
| 26 | `IDEA-0516` | 4 | 4 | Yes | 0 | `proposal` | `L` | `open-issue` | `(-4, -4, 0, 0, 2, 2, 'IDEA-0516')` | The six-cliff load-test programme |
| 27 | `IDEA-0016` | 4 | 2 | No | 0 | `half-design` | `M` | `recorded` | `(-4, -2, 1, 0, 1, 1, 'IDEA-0016')` | One receipt contract for all artifacts |
| 28 | `IDEA-0493` | 3 | 1 | Yes | 1 | `proposal` | `M` | `open-issue` | `(-3, -1, 0, 1, 2, 1, 'IDEA-0493')` | Journal-rebuild conformance test for every store profile |
| 29 | `IDEA-0002` | 3 | 1 | No | 0 | `proposal` | `M` | `recorded` | `(-3, -1, 1, 0, 2, 1, 'IDEA-0002')` | ID core v1: app model and minimum capabilities |
| 30 | `IDEA-0525` | 2 | 2 | Yes | 1 | `proposal` | `M` | `open-issue` | `(-2, -2, 0, 1, 2, 1, 'IDEA-0525')` | Pre-flight: declared vs scanned vs offered, three-way |
| 31 | `IDEA-0510` | 1 | 1 | Yes | 2 | `gap` | `L` | `open-issue` | `(-1, -1, 0, 2, 4, 2, 'IDEA-0510')` | Abuse controls at the grant |
| 32 | `IDEA-0513` | 1 | 1 | Yes | 3 | `gap` | `M` | `open-issue` | `(-1, -1, 0, 3, 4, 1, 'IDEA-0513')` | World backup contract with rehearsed restore |
| 33 | `IDEA-0020` | 1 | 1 | No | 0 | `half-design` | `L` | `recorded` | `(-1, -1, 1, 0, 1, 2, 'IDEA-0020')` | Residency framework: declarations, evidence, enforcement |
| 34 | `IDEA-0021` | 1 | 1 | No | 0 | `proposal` | `L` | `recorded` | `(-1, -1, 1, 0, 2, 2, 'IDEA-0021')` | Peer/hosted equivalence fixture |
| 35 | `IDEA-0517` | 1 | 1 | No | 1 | `proposal` | `M` | `recorded` | `(-1, -1, 1, 1, 2, 1, 'IDEA-0517')` | Measure the hot-world fan-out curve before raising the participant cap |
| 36 | `IDEA-0018` | 0 | 0 | Yes | 0 | `half-design` | `XL` | `open-issue` | `(-0, -0, 0, 0, 1, 3, 'IDEA-0018')` | Knowledge layer: stable notes, signed revisions, typed links |
| 37 | `IDEA-0472` | 0 | 0 | Yes | 0 | `proposal` | `S` | `open-issue` | `(-0, -0, 0, 0, 2, 0, 'IDEA-0472')` | Pinned Wasm determinism for replay |
| 38 | `IDEA-0501` | 0 | 0 | Yes | 0 | `proposal` | `M` | `open-issue` | `(-0, -0, 0, 0, 2, 1, 'IDEA-0501')` | Cursor-resume authority recheck, implemented |
| 39 | `IDEA-0519` | 0 | 0 | No | 1 | `proposal` | `M` | `recorded` | `(-0, -0, 1, 1, 2, 1, 'IDEA-0519')` | Blob GC safety under partition |

### 5.3 Top 20 Tier 2 Programmes (Global Ranks 40–59)

| Global Rank | ID | Trans. Unblocks | Direct | Open Path | Depth | Size | Status | Metric Tuple | Title |
| ---: | --- | ---: | ---: | --- | ---: | --- | --- | --- | --- |
| 40 | `IDEA-0615` | 36 | 9 | Yes | 1 | `L` | `recorded` | `(-36, -9, 0, 1, 2, 2, 'IDEA-0615')` | 6-level PurityLevel lattice and Dual-Vector World Purity Contract in id-caps |
| 41 | `IDEA-0470` | 33 | 2 | Yes | 0 | `S` | `open-issue` | `(-33, -2, 0, 0, 1, 0, 'IDEA-0470')` | Source attribute on capability purity classes |
| 42 | `IDEA-0468` | 32 | 4 | Yes | 1 | `S` | `open-issue` | `(-32, -4, 0, 1, 1, 0, 'IDEA-0468')` | Purity level as the set of input classes a re-run needs |
| 43 | `IDEA-0542` | 28 | 14 | Yes | 1 | `L` | `recorded` | `(-28, -14, 0, 1, 2, 2, 'IDEA-0542')` | Unified Jini-style distributed leasing contract across capabilities, grants, sessions, and namespaces |
| 44 | `IDEA-0473` | 24 | 3 | Yes | 0 | `M` | `open-issue` | `(-24, -3, 0, 0, 2, 1, 'IDEA-0473')` | App-declared http.fetch source set |
| 45 | `IDEA-0471` | 22 | 3 | Yes | 2 | `M` | `open-issue` | `(-22, -3, 0, 2, 2, 1, 'IDEA-0471')` | Declared and checked app purity level |
| 46 | `IDEA-0479` | 15 | 1 | Yes | 3 | `M` | `open-issue` | `(-15, -1, 0, 3, 2, 1, 'IDEA-0479')` | Pre-join world facts |
| 47 | `IDEA-0616` | 14 | 6 | Yes | 1 | `M` | `recorded` | `(-14, -6, 0, 1, 2, 1, 'IDEA-0616')` | Strict Deterministic Wasmtime Engine Pool (DeterminismProfile::StrictV1, memory_init_cow=false) in sandbox.rs |
| 48 | `IDEA-0577` | 14 | 3 | Yes | 1 | `M` | `recorded` | `(-14, -3, 0, 1, 2, 1, 'IDEA-0577')` | Reconcile id-render #5849 vocabulary.rs with runtime semantic/1 ALLOWED_SEMANTIC_KINDS and complete 10 fallthrough lowerers |
| 49 | `IDEA-0536` | 13 | 1 | Yes | 5 | `M` | `recorded` | `(-13, -1, 0, 5, 2, 1, 'IDEA-0536')` | Client pre-flight with symmetric evaluation |
| 50 | `IDEA-0583` | 12 | 3 | Yes | 6 | `M` | `recorded` | `(-12, -3, 0, 6, 2, 1, 'IDEA-0583')` | Explainable Pre-Flight Shortfall Tree and mutually inspectable SessionCapabilityAgreement handshake |
| 51 | `IDEA-0022` | 11 | 5 | No | 0 | `L` | `recorded` | `(-11, -5, 1, 0, 0, 2, 'IDEA-0022')` | First provider family: kv, blob, http.fetch, notify |
| 52 | `IDEA-0578` | 10 | 3 | Yes | 2 | `L` | `recorded` | `(-10, -3, 0, 2, 2, 2, 'IDEA-0578')` | semantic/2 cross-platform component expansion (12 new portable component kinds with 7-platform degradation) |
| 53 | `IDEA-0532` | 9 | 2 | Yes | 1 | `M` | `recorded` | `(-9, -2, 0, 1, 2, 1, 'IDEA-0532')` | Component translatability catalogue with named degradations |
| 54 | `IDEA-0558` | 9 | 2 | Yes | 1 | `L` | `recorded` | `(-9, -2, 0, 1, 2, 2, 'IDEA-0558')` | Verified fast journal replay: weak-key-guarded Ed25519 batch verification, signed checkpoint chains, O(log N) skip-links, and anti-spam index |
| 55 | `IDEA-0505` | 8 | 4 | No | 3 | `L` | `recorded` | `(-8, -4, 1, 3, 2, 2, 'IDEA-0505')` | Live queries: declared query + journal position, with attributed retractions |
| 56 | `IDEA-0031` | 8 | 3 | No | 0 | `XL` | `recorded` | `(-8, -3, 1, 0, 1, 3, 'IDEA-0031')` | Roc-defined multiplayer worlds |
| 57 | `IDEA-0033` | 8 | 2 | Yes | 0 | `XL` | `recorded` | `(-8, -2, 0, 0, 2, 3, 'IDEA-0033')` | Adapter certification fixture pack (#5814 §7) |
| 58 | `IDEA-0477` | 7 | 3 | Yes | 0 | `L` | `open-issue` | `(-7, -3, 0, 0, 2, 2, 'IDEA-0477')` | Governance as declared capabilities |
| 59 | `IDEA-0539` | 7 | 1 | Yes | 7 | `M` | `recorded` | `(-7, -1, 0, 7, 2, 1, 'IDEA-0539')` | Platform conformance kit: honesty, semantics, journal |

---

---

## 6. Complete 132-Row Traceability Matrix (`IDEA-TA-01..IDEA-TI-22 -> IDEA-####`)

### 6.1 Cross-Track Deduplication & Merge Rationale Summary

| Cluster / Disposition | Provisional Entries Analyzed | Final Canonical ID(s) | Merge / Disambiguation Rationale (Zero Lost Scope) |
| --- | --- | --- | --- |
| **Merged (`merged_new` 1/8): Spatial Interest Management** | `IDEA-TA-09` + `IDEA-TD-13` | `IDEA-0549` | Merges Track A Anvil-style spatial chunks, zone/instance handoff, and lease-bounded ephemeral instances (`IDEA-TA-09`) with Track D hybrid spatial-hash/quadtree + graph-topology cones, flash-crowd priority queues, 60/10/1 Hz QUIC deltas, and decoupling `max_concurrent_sessions` from the 256 cap (`IDEA-TD-13`). |
| **Merged (`merged_new` 2/8): Scoped Filesystem Capabilities** | `IDEA-TB-02` + `IDEA-TD-06` | `IDEA-0556` | Resolves Seam 3 (`fs.path.scoped` -> canonical `fs.scoped` matching `fs.sandbox.{read,write}`) and merges Track B sensor-like `fs.host.explicit` escape hatches (`IDEA-TB-02`) with Track D Plan 9/`openat2`/`cap-std` 3-scope `fs.scoped` provider (`IDEA-TD-06`). |
| **Merged (`merged_new` 3/8): Verified Fast Journal Replay** | `IDEA-TB-04` + `IDEA-TH-03` | `IDEA-0558` | Merges Track B signed `JournalCheckpoint` chains, power-of-2 `skip_prev` `O(log N)` links, and anti-spam index (`IDEA-TB-04`) with Track H `VerifyingKey::is_weak()` guard, parallel `ed25519-dalek` `verify_batch/64..256`, and verified `latest_id` checkpoints (`IDEA-TH-03`); keeps core `id.journal/v1` in `IDEA-0449` and runtime `L3` guest capture in `IDEA-0624`. |
| **Merged (`merged_new` 4/8): Petnames & Multi-Upstream Resolvers** | `IDEA-TB-07` + `IDEA-TI-07` | `IDEA-0561` | Merges Track B generalized Stiegler/Spritely petname overrides, 6-step resolution, and rebind warnings (`IDEA-TB-07`) with Track I ordered multi-upstream resolver chains, k-of-n quorum, local pins, and `#12921` target-flip anti-hijack diffing (`IDEA-TI-07`). |
| **Merged (`merged_new` 5/8): Leased Namespace Bindings & Disputes** | `IDEA-TB-08` + `IDEA-TI-06` | `IDEA-0562` | Merges Track B Jini-leased `id.ns.{binding,delegation}/v1` + Sybil friction (`IDEA-TB-08`) with Track I renewable public namespace leases, UTS #39 confusable uniqueness, and forkable signed `NamespaceAct` dispute trails (`IDEA-TI-06`); keeps core `id-lease` separate in `IDEA-0542`. |
| **Merged (`merged_new` 6/8): Capability-Cohort Live Graph Fan-Out** | `IDEA-TC-03` + `IDEA-TH-01` | `IDEA-0567` | Independently proposed identical cohort-keyed live fan-out (`VisKey` predicate router + DBSP shared IVM in `IDEA-TC-03` vs capability-cohort coalescing, adaptive tick batching, `#805` resume tokens, and local-ring/NATS spines in `IDEA-TH-01`); merged losslessly under Tier 2 `IDEA-0567`. |
| **Merged (`merged_new` 7/8): Moderation Labelers & Apps** | `IDEA-TF-04` + `IDEA-TI-10` | `IDEA-0598` | Combines Track I Ozone-style signed `id.label/1` record protocol, local subscription actions (`hide`, `blur`, `warn`, `collapse`, `allow`), and `#2091` federated-delete coexistence (`IDEA-TI-10`) with Track F Level 4 replaceable Roc moderation apps, review queues, mute lists, and appeals (`IDEA-TF-04`). |
| **Merged (`merged_new` 8/8): Five-Year Runnable Archive Guarantee** | `IDEA-TH-12` + `IDEA-TI-22` | `IDEA-0633` | Combines Track H cold-tier offline `IDBUNDLE/2`/Parquet replay and standing 3m/1y/2y/5y reflection checklist gate (`IDEA-TH-12`) with Track I versioned `plaza_*`/`web_*` `shim_hash` compat shims and declarative `Ui.roc` deprecation fallback tables (`IDEA-TI-22`); keeps 5-stage deprecation policy separate in `IDEA-0650`. |
| **Absorbed (`merged_into_phase0` 1/3): Whole-Node Backup CLI** | `IDEA-TH-07` | `IDEA-0185` | Absorbs Track H atomic whole-node `id backup`/`id restore` CLI, online `redb` compaction, and PID/flock stale `.iroh-serve.lock` recovery into existing Phase 0 `IDEA-0185` (promoted Tier 2, unblocked by `IDBUNDLE/2` `IDEA-0647`). |
| **Absorbed (`merged_into_phase0` 2/3): Fantasy Consoles** | `IDEA-TF-11` | `IDEA-0453` | 1:1 concrete specification of Phase 0 inferred `IDEA-0453` (`WASM-4` + `roc-wasm4` first, then `TIC-80`, `Glulx/Glk`, `Libretro`; corrects baseline from Pico-8 to shipped `chip8`); resolves `inferred` -> `recorded` with zero twin entry. |
| **Absorbed (`merged_into_phase0` 3/3): Time-Travel Journal Debugger** | `IDEA-TI-03` | `IDEA-0456` | 1:1 concrete specification of Phase 0 inferred `IDEA-0456` (`id world debug` adaptive checkpoints, structural diffs, isolated ephemeral what-if branching); resolves `inferred` -> `recorded` with zero twin entry. |
| **Aligned (`merged_into_upstream_track_e` 1/3): Held HTTPS/SSE Sessions** | `IDEA-TE-01` | `IDEA-0458` | Aligned verbatim with merged `PR #18625` `IDEA-0458` (and companions `IDEA-0459`/`0463`, tracked by `#18618` and landed via merged `PR #18680`); drops duplicate `TE-NEW-01`. |
| **Aligned (`merged_into_upstream_track_e` 2/3): Transport Bench Harness** | `IDEA-TE-12` | `IDEA-0466` | Aligned verbatim with merged `PR #18625` `IDEA-0466` (`#18619`, live `OPEN`), appending Track E's `tc netem`/loss/HDR histogram/polling-amplification spec; `TE-NEW-10` converted to `#18619` cross-link. |
| **Aligned (`merged_into_upstream_track_e` 3/3): GraphQL Read Surface** | `IDEA-TE-07` | `IDEA-0467` | Aligned verbatim with merged `PR #18625` `IDEA-0467` (`recorded`, no upstream issue yet); `candidate-issues.toml` proposes one tracking issue under `placeholder_id = "IDEA-0467"` co-implementing pure-Roc `id-graphql-client` (`IDEA-0593`). |
| **Separated Cluster: Distributed Leasing vs Revocation vs Namespaces** | `IDEA-TA-01`, `IDEA-TC-10`, `IDEA-TB-08` + `IDEA-TI-06` | `IDEA-0542`, `IDEA-0574`, `IDEA-0562` | Three distinct architectural layers kept separate: core Jini leasing contract `id-lease` (`IDEA-0542`) unblocks both 4-layer distributed capability revocation (`IDEA-0574`: leases + `p2panda-auth`/DCGKA + Willow epoch/prefix + clawback) and leased namespace bindings & dispute governance (`IDEA-0562`). |
| **Separated Cluster: Human Namespaces (4 Layers)** | `IDEA-TB-07` + `IDEA-TI-07`, `IDEA-TB-08` + `IDEA-TI-06`, `IDEA-TH-06`, `IDEA-TF-03` | `IDEA-0561`, `IDEA-0562`, `IDEA-0629`, `IDEA-0597` | Preserves 4 non-overlapping layers: petnames & multi-upstream resolver chains (`IDEA-0561`) -> leased public bindings & disputes (`IDEA-0562`), thundering-herd-proof signed snapshot distribution & negative LRU (`IDEA-0629`), and Level 4 Roc namespace curator/petname apps (`IDEA-0597`). |
| **Separated Cluster: `IDBUNDLE/2`, Backup, 4-Shape Migration & Blob Offload** | `IDEA-TI-18`, `IDEA-TH-07`, `IDEA-TH-08`, `IDEA-TH-09` | `IDEA-0647`, `IDEA-0185`, `IDEA-0630`, `IDEA-0494` | Clean 4-way separation: streaming binary `IDBUNDLE/2` archive format (`IDEA-0647`) unblocks atomic whole-node `id backup`/`id restore` (`IDEA-0185`), 4-shape `id world migrate`/`evacuate` + Hosted Worker `POST /v1/import` (`IDEA-0630`), and 5-year replay (`IDEA-0633`), while BLAKE3 R2/B2/S3+CDN/swarm blob offload (`IDEA-0494`) remains orthogonal. |
| **Separated Cluster: Pre-Flight & Transport Suitability** | `IDEA-TD-04`, `IDEA-TD-09`, `IDEA-TE-11` | `IDEA-0579`, `IDEA-0583`, `IDEA-0596` | Three composable layers: 4-transport read-only pre-connect Query API & Parity Card UX (`IDEA-0579`) unblocks both the deterministic shortfall solver & BLAKE3 `SessionCapabilityAgreement` handshake (`IDEA-0583`) and additive `[platforms.transport]` manifest latency/polling advisories (`IDEA-0596`). |
| **Separated Cluster: HTTP/REST Auth, OCAP Gateways & Bridges** | `IDEA-TE-02`, `IDEA-TC-11`, `IDEA-TE-10`, `IDEA-TC-12` | `IDEA-0588`, `IDEA-0575`, `IDEA-0595`, `IDEA-0576` | Cleanly sequenced layers: immediate `/v1/runs` & `/v1/sessions/*` remote auth lifting loopback-403 (`IDEA-0588`) -> `/v1/graph/*` RFC 9421/DPoP + `IdCapChain v2` agent gateway (`IDEA-0575`) -> non-ambient ActivityPub OCAP bridge & `#cap`-to-DPoP plain-web gateway (`IDEA-0576`), distinct from the long-tail `ID-ENV/1` carrier wave (`IDEA-0595`). |
| **Separated Cluster: `L3` Journals, Checkpoints & Fast Replay** | Phase 0 `IDEA-0449`, `IDEA-TB-04` + `IDEA-TH-03`, `IDEA-TG-11` | `IDEA-0449`, `IDEA-0558`, `IDEA-0624` | Preserves 3 layers: core `id.journal/v1` linked-list graph journal contract (`IDEA-0449`, Tier 1) -> verified fast replay with weak-key-guarded Ed25519 `verify_batch` & checkpoints (`IDEA-0558`, Tier 2) -> runtime `L3 JournalPure` nondeterminism capture interceptor & replay guard (`IDEA-0624`, Tier 3). |
| **Separated Cluster: Falcor Path-Sets vs Indexed `GraphQueryIR`** | Phase 0 `IDEA-0445`, `IDEA-0015`, `IDEA-TC-01` | `IDEA-0445`, `IDEA-0015`, `IDEA-0566` | `IDEA-0445` marked `landed` (empirical verdict: 0 maintained Rust Falcor crates; clean-room `path_set.rs` folded into `#7612` `IDEA-0015`); `IDEA-0566` (Tier 1) kept distinct as the underlying indexed `GraphQueryIR` evaluator + `KeysetCursorV2` unblocking `IDEA-0015`. |
| **Separated Cluster: Deprecation Lifecycle vs 5-Year Archive** | `IDEA-TI-21`, `IDEA-TH-12` + `IDEA-TI-22` | `IDEA-0650`, `IDEA-0633` | Five-stage deprecation lifecycle, RFC 9745/8594 wire signals, and `id world doctor` lints (`IDEA-0650`) kept distinct from (and unblocking) versioned `plaza_*`/`web_*` compat shims, offline replay, and standing reflection gate (`IDEA-0633`). |
| **Merged into upstream Phase 2 rows (`merged_into_upstream_phase2`, 9 entries)** | `IDEA-TA-06`, `IDEA-TC-02`, `IDEA-TD-03`, `IDEA-TD-15`, `IDEA-TF-01`, `IDEA-TF-02`, `IDEA-TF-09`, `IDEA-TG-02`, `IDEA-TH-09` | `IDEA-0481`, `IDEA-0505`, `IDEA-0533`, `IDEA-0539`, `IDEA-0486`, `IDEA-0487`, `IDEA-0485`, `IDEA-0475`, `IDEA-0494` | Upstream's Phase 2 slice 1 landed the same deliverable under its own numbering (authoring gradient, live-query apps, curator apps, hidden-information games as the privacy witness, phase records for gatherer pipelines, one platform-declaration format, platform conformance kit, live queries, S3-compatible blob tier). Upstream rows are authoritative and kept verbatim; this branch's more detailed statements stay in the Phase 1 track records and in the 6.2 title column. |

### 6.2 Complete 132-Row Provisional-to-Canonical Mapping

Every provisional idea emitted across all nine Phase 1 tracks (`132 / 132`, `0` dropped) maps deterministically to its canonical Phase 2 ID below (post-rebase numbering; rows whose action is `merged_into_upstream_phase2` point at the upstream row and show this branch's former title in italics):

| # | Provisional ID | Track | Canonical ID | Action | Tier | Area | Size | Status | Canonical `depends_on` | Canonical `unblocks` | Canonical Title |
| ---: | --- | --- | --- | --- | ---: | --- | --- | --- | --- | --- | --- |
| 1 | `IDEA-TA-01` | `TA` | `IDEA-0542` | `canonical_new` | 2 | `capabilities` | `L` | `recorded` | IDEA-0001, IDEA-0009, IDEA-0017 | IDEA-0023, IDEA-0036, IDEA-0037, IDEA-0040, IDEA-0174, IDEA-0247, IDEA-0350, IDEA-0545, IDEA-0549, IDEA-0554, IDEA-0562, IDEA-0574, IDEA-0629, IDEA-0639 | Unified Jini-style distributed leasing contract across capabilities, grants, sessions, and namespaces |
| 2 | `IDEA-TA-02` | `TA` | `IDEA-0543` | `canonical_new` | 2 | `platform-and-language` | `L` | `recorded` | IDEA-0012, IDEA-0014, IDEA-0296, IDEA-0446, IDEA-0555 | — | Plan 9 per-session private namespace mount table unifying capability composition and operator-chosen storage |
| 3 | `IDEA-TA-03` | `TA` | `IDEA-0544` | `canonical_new` | 3 | `capabilities` | `M` | `recorded` | IDEA-0001, IDEA-0447, IDEA-0451 | IDEA-0023, IDEA-0221 | KeyKOS Factory discreetness verification and transitive Sense-Key read-only attenuation |
| 4 | `IDEA-TA-04` | `TA` | `IDEA-0545` | `canonical_new` | 3 | `capabilities` | `M` | `recorded` | IDEA-0001, IDEA-0542 | IDEA-0023, IDEA-0102, IDEA-0108 | E-style Membrane transitive deep revocation across embedded sub-worlds and capability bridges |
| 5 | `IDEA-TA-05` | `TA` | `IDEA-0546` | `canonical_new` | 3 | `clients-and-shells` | `M` | `recorded` | IDEA-0145, IDEA-0146, IDEA-0447 | IDEA-0358, IDEA-0448 | VRChat-style client-enforceable Performance Rank budgets and trust-tiered safety shields |
| 6 | `IDEA-TA-06` | `TA` | `IDEA-0481` | `merged_into_upstream_phase2` | 2 | `apps` | `M` | `recorded` | — | — | An explicit authoring gradient for ID apps *(this branch's former IDEA-0473: Five-tier HyperCard/DragonSpeak/Twine authoring gradient compiling onto pure Roc)* |
| 7 | `IDEA-TA-07` | `TA` | `IDEA-0547` | `canonical_new` | 3 | `clients-and-shells` | `M` | `recorded` | IDEA-0029, IDEA-0357 | IDEA-0358 | OpenDoc/Bento compound-document part lifecycle, focus/menu negotiation, and crash-contained closure export |
| 8 | `IDEA-TA-08` | `TA` | `IDEA-0548` | `canonical_new` | 3 | `authority-and-trust` | `M` | `recorded` | IDEA-0008, IDEA-0446 | IDEA-0414, IDEA-0554 | PennMUSH-style declarative typed boolean admission locks (`@lock`) and granular `@power` scopes |
| 9 | `IDEA-TA-09` | `TA` | `IDEA-0549` | `merged_new` | 2 | `worlds-and-runtime` | `L` | `recorded` | IDEA-0031, IDEA-0034, IDEA-0457, IDEA-0542, IDEA-0586 | IDEA-0587 | Spatial & graph-topology interest management, chunked zone/instance handoff, and relevance-tiered delta replication |
| 10 | `IDEA-TA-10` | `TA` | `IDEA-0550` | `canonical_new` | 3 | `sync-and-transport` | `M` | `recorded` | IDEA-0013, IDEA-0017 | IDEA-0218 | FidoNet/QWK store-and-forward offline sync packet profile with cryptographic SEEN-BY/PATH loop prevention |
| 11 | `IDEA-TA-11` | `TA` | `IDEA-0551` | `canonical_new` | 3 | `operations` | `M` | `recorded` | IDEA-0001, IDEA-0003, IDEA-0456 | IDEA-0252 | PARC Smalltalk/Masterscope live read-only world, graph, and capability cross-reference inspector |
| 12 | `IDEA-TA-12` | `TA` | `IDEA-0552` | `canonical_new` | 3 | `clients-and-shells` | `M` | `recorded` | IDEA-0010, IDEA-0357, IDEA-0447 | IDEA-0452 | Inform/Glk-style semantic I/O gestalt negotiation and Quetzal portable snapshot profile |
| 13 | `IDEA-TA-13` | `TA` | `IDEA-0553` | `canonical_new` | 3 | `worlds-and-runtime` | `L` | `recorded` | IDEA-0031, IDEA-0449, IDEA-0451 | IDEA-0455 | Croquet TeaTime-style stateless input-reflector mode for deterministic pure and journal-pure multiplayer worlds |
| 14 | `IDEA-TA-14` | `TA` | `IDEA-0554` | `canonical_new` | 3 | `authority-and-trust` | `L` | `recorded` | IDEA-0008, IDEA-0414, IDEA-0477, IDEA-0542, IDEA-0548 | IDEA-0025, IDEA-0041 | Land/parcel capability domains (#6015) and LambdaMOO/Habitat constitutional world-governance template |
| 15 | `IDEA-TB-01` | `TB` | `IDEA-0555` | `canonical_new` | 2 | `store-and-data` | `L` | `recorded` | IDEA-0011, IDEA-0012, IDEA-0014, IDEA-0022, IDEA-0446, IDEA-0449, IDEA-0450, IDEA-0492 | IDEA-0455, IDEA-0543, IDEA-0556 | Operator-chosen storage needs declaration contract for apps |
| 16 | `IDEA-TB-02` | `TB` | `IDEA-0556` | `merged_new` | 2 | `capabilities` | `L` | `recorded` | IDEA-0001, IDEA-0004, IDEA-0296, IDEA-0446, IDEA-0447, IDEA-0555 | IDEA-0581, IDEA-0582 | Isolated scoped filesystem capability (fs.scoped via cap-std/openat2) and sensor-like host escape hatch (fs.host.explicit) |
| 17 | `IDEA-TB-03` | `TB` | `IDEA-0557` | `canonical_new` | 3 | `graph-and-query` | `L` | `recorded` | IDEA-0014, IDEA-0161, IDEA-0227, IDEA-0442 | IDEA-0384 | Capability-masked GraphAcceleratorPort boundary for SuiteSparse:GraphBLAS and Differential Dataflow |
| 18 | `IDEA-TB-04` | `TB` | `IDEA-0558` | `merged_new` | 2 | `store-and-data` | `L` | `recorded` | IDEA-0005, IDEA-0006, IDEA-0008, IDEA-0449, IDEA-0450 | IDEA-0456, IDEA-0624 | Verified fast journal replay: weak-key-guarded Ed25519 batch verification, signed checkpoint chains, O(log N) skip-links, and anti-spam index |
| 19 | `IDEA-TB-05` | `TB` | `IDEA-0559` | `canonical_new` | 3 | `store-and-data` | `M` | `recorded` | IDEA-0242, IDEA-0449, IDEA-0450 | IDEA-0448, IDEA-0457 | Flat-file high-frequency capture to graph-journal batch-ingest bridge |
| 20 | `IDEA-TB-06` | `TB` | `IDEA-0560` | `canonical_new` | 3 | `store-and-data` | `L` | `recorded` | IDEA-0020, IDEA-0169, IDEA-0450, IDEA-0499 | — | Three-tier blob deduplication policy and unified fenced physical GC activation |
| 21 | `IDEA-TB-07` | `TB` | `IDEA-0561` | `merged_new` | 2 | `identity` | `L` | `recorded` | IDEA-0009, IDEA-0019, IDEA-0060, IDEA-0146, IDEA-0230 | IDEA-0562, IDEA-0641 | Generalized petnames, multi-upstream namespace resolver chains, and target-flip anti-hijack diffing |
| 22 | `IDEA-TB-08` | `TB` | `IDEA-0562` | `merged_new` | 3 | `discovery` | `M` | `recorded` | IDEA-0009, IDEA-0040, IDEA-0146, IDEA-0253, IDEA-0381, IDEA-0476, IDEA-0542, IDEA-0561 | — | Jini-leased public/graph namespace bindings, UTS #39 confusable guards, anti-squatting policies, and forkable dispute trails |
| 23 | `IDEA-TB-09` | `TB` | `IDEA-0563` | `canonical_new` | 3 | `store-and-data` | `L` | `recorded` | IDEA-0014, IDEA-0181, IDEA-0444 | — | Tiered Parquet + Apache Iceberg cold-history compactor on ObjectBucketPort |
| 24 | `IDEA-TB-10` | `TB` | `IDEA-0564` | `canonical_new` | 3 | `store-and-data` | `M` | `recorded` | IDEA-0014, IDEA-0036, IDEA-0170, IDEA-0444 | — | SQLite-in-S3/R2 single-writer Litestream backup and read-only HTTP-VFS archive adapters |
| 25 | `IDEA-TB-11` | `TB` | `IDEA-0565` | `canonical_new` | 3 | `store-and-data` | `S` | `recorded` | IDEA-0068 | — | Refresh stale research-media.md ceiling finding and decide MediaStream oversize abort semantics |
| 26 | `IDEA-TC-01` | `TC` | `IDEA-0566` | `canonical_new` | 1 | `graph-and-query` | `L` | `recorded` | IDEA-0003, IDEA-0568 | IDEA-0015, IDEA-0223, IDEA-0224, IDEA-0238, IDEA-0505, IDEA-0570, IDEA-0571 | Wire GraphQueryIR evaluator directly onto GraphIndex with keyset pagination |
| 27 | `IDEA-TC-02` | `TC` | `IDEA-0505` | `merged_into_upstream_phase2` | 2 | `data` | `L` | `recorded` | IDEA-0500, IDEA-0566, IDEA-0568 | IDEA-0540, IDEA-0567, IDEA-0569, IDEA-0576 | Live queries: declared query + journal position, with attributed retractions *(this branch's former IDEA-0494: Live graph query subscriptions (GraphSub v1) with causal watermarks and credit backpressure)* |
| 28 | `IDEA-TC-03` | `TC` | `IDEA-0567` | `merged_new` | 2 | `graph-and-query` | `XL` | `recorded` | IDEA-0003, IDEA-0005, IDEA-0008, IDEA-0014, IDEA-0226, IDEA-0505 | IDEA-0035 | Capability-cohort coalesced live graph fan-out (predicate router, DBSP shared IVM, and adaptive tick batching) |
| 29 | `IDEA-TC-04` | `TC` | `IDEA-0568` | `canonical_new` | 1 | `store-and-data` | `L` | `recorded` | IDEA-0007, IDEA-0014 | IDEA-0505, IDEA-0566, IDEA-0572 | Secondary covering indexes and incremental retraction table for GraphIndex |
| 30 | `IDEA-TC-05` | `TC` | `IDEA-0569` | `canonical_new` | 2 | `graph-and-query` | `M` | `recorded` | IDEA-0006, IDEA-0007, IDEA-0243, IDEA-0505 | IDEA-0574, IDEA-0575, IDEA-0576 | External typed object, entity, and link creation pipeline with AppendAdmission and watcher fan-out |
| 31 | `IDEA-TC-06` | `TC` | `IDEA-0570` | `canonical_new` | 3 | `graph-and-query` | `L` | `recorded` | IDEA-0229, IDEA-0566, IDEA-0571 | — | Bounded stratified Datalog surface compiled into GraphQueryIR |
| 32 | `IDEA-TC-07` | `TC` | `IDEA-0571` | `canonical_new` | 1 | `capabilities` | `L` | `recorded` | IDEA-0003, IDEA-0566 | IDEA-0227, IDEA-0240, IDEA-0570 | Paired-world non-interference suite closing query existence, step-budget, cursor, and hidden-hop side channels |
| 33 | `IDEA-TC-08` | `TC` | `IDEA-0572` | `canonical_new` | 1 | `capabilities` | `XL` | `recorded` | IDEA-0013, IDEA-0568 | IDEA-0023, IDEA-0056, IDEA-0573, IDEA-0574, IDEA-0575 | IdCapChain v2 and id-willow/v1 profile unifying p2panda logs, Willow 3D areas, Meadowcap, and delegation.rs |
| 34 | `IDEA-TC-09` | `TC` | `IDEA-0573` | `canonical_new` | 2 | `sync-and-transport` | `XL` | `recorded` | IDEA-0013, IDEA-0112, IDEA-0206, IDEA-0572 | — | WGPS Confidential Sync (PIO + 3D-RBSR) and CapTP pipelining (/id-captp/1) over iroh 1.x |
| 35 | `IDEA-TC-10` | `TC` | `IDEA-0574` | `canonical_new` | 2 | `authority-and-trust` | `L` | `recorded` | IDEA-0037, IDEA-0054, IDEA-0057, IDEA-0542, IDEA-0569, IDEA-0572 | — | Four-layer distributed capability revocation (Jini leases, p2panda-auth/DCGKA rotation, Willow epoch/prefix overwrite, signed revocations & clawback) |
| 36 | `IDEA-TC-11` | `TC` | `IDEA-0575` | `canonical_new` | 3 | `sync-and-transport` | `M` | `recorded` | IDEA-0454, IDEA-0569, IDEA-0572, IDEA-0588 | IDEA-0576 | Sender-constrained HTTP/REST/WS capability wire profile (RFC 9421 / RFC 9449 DPoP) and REST-only agent gateway |
| 37 | `IDEA-TC-12` | `TC` | `IDEA-0576` | `canonical_new` | 3 | `sync-and-transport` | `L` | `recorded` | IDEA-0005, IDEA-0505, IDEA-0569, IDEA-0575 | — | Attenuated ActivityPub/Fediverse bridge and zero-install fragment-to-DPoP plain web capability gateway |
| 38 | `IDEA-TD-01` | `TD` | `IDEA-0577` | `canonical_new` | 2 | `clients-and-shells` | `M` | `recorded` | IDEA-0357 | IDEA-0352, IDEA-0539, IDEA-0578 | Reconcile id-render #5849 vocabulary.rs with runtime semantic/1 ALLOWED_SEMANTIC_KINDS and complete 10 fallthrough lowerers |
| 39 | `IDEA-TD-02` | `TD` | `IDEA-0578` | `canonical_new` | 2 | `clients-and-shells` | `L` | `recorded` | IDEA-0357, IDEA-0577 | IDEA-0039, IDEA-0448, IDEA-0452 | semantic/2 cross-platform component expansion (12 new portable component kinds with 7-platform degradation) |
| 40 | `IDEA-TD-03` | `TD` | `IDEA-0533` | `merged_into_upstream_phase2` | 1 | `platform-and-language` | `M` | `recorded` | IDEA-0471, IDEA-0473 | IDEA-0534, IDEA-0536, IDEA-0579 | One platform-declaration format for specializations *(this branch's former IDEA-0507: Four-tier behavioral-divergence severity tags and signed specialization manifest (id.specialization-manifest.v1))* |
| 41 | `IDEA-TD-04` | `TD` | `IDEA-0579` | `canonical_new` | 3 | `clients-and-shells` | `M` | `recorded` | IDEA-0446, IDEA-0447, IDEA-0479, IDEA-0533 | IDEA-0350, IDEA-0583, IDEA-0596 | Four-transport pre-connect Query API and Pre-Connect Parity Card UX |
| 42 | `IDEA-TD-05` | `TD` | `IDEA-0580` | `canonical_new` | 3 | `platform-and-language` | `S` | `recorded` | IDEA-0446 | — | Graceful-degradation cap_state bootstrap event and RocCap runtime grant probes |
| 43 | `IDEA-TD-06` | `TD` | `IDEA-0556` | `merged_new` | 2 | `capabilities` | `L` | `recorded` | IDEA-0001, IDEA-0004, IDEA-0296, IDEA-0446, IDEA-0447, IDEA-0555 | IDEA-0581, IDEA-0582 | Isolated scoped filesystem capability (fs.scoped via cap-std/openat2) and sensor-like host escape hatch (fs.host.explicit) |
| 44 | `IDEA-TD-07` | `TD` | `IDEA-0581` | `canonical_new` | 3 | `platform-and-language` | `M` | `recorded` | IDEA-0022, IDEA-0296, IDEA-0446, IDEA-0556 | IDEA-0582 | Terminal + Scoped HTTP (curl) custom composed Roc platform profile (id-term-http-scoped@1) |
| 45 | `IDEA-TD-08` | `TD` | `IDEA-0582` | `canonical_new` | 2 | `capabilities` | `L` | `recorded` | IDEA-0001, IDEA-0060, IDEA-0296, IDEA-0446, IDEA-0556, IDEA-0581 | — | Compound-risk exfiltration disclosure (fs.scoped + http.fetch) and automatic minimal capability-bundle synthesis |
| 46 | `IDEA-TD-09` | `TD` | `IDEA-0583` | `canonical_new` | 2 | `capabilities` | `M` | `recorded` | IDEA-0060, IDEA-0446, IDEA-0447, IDEA-0536, IDEA-0579 | IDEA-0350, IDEA-0539, IDEA-0585 | Explainable Pre-Flight Shortfall Tree and mutually inspectable SessionCapabilityAgreement handshake |
| 47 | `IDEA-TD-10` | `TD` | `IDEA-0584` | `canonical_new` | 3 | `clients-and-shells` | `L` | `recorded` | IDEA-0237 | IDEA-0448, IDEA-0585 | Kitty Graphics fast-path extensions: POSIX SHM (t=s with immediate-unlink ring), dirty-rect frames (a=f/a=c), sync output (?2026), and Kitty keyboard release events (CSI > 3 u) |
| 48 | `IDEA-TD-11` | `TD` | `IDEA-0585` | `canonical_new` | 2 | `clients-and-shells` | `XL` | `recorded` | IDEA-0028, IDEA-0039, IDEA-0583, IDEA-0584 | IDEA-0448 | Two-process Companion Wire Protocol (id-companion/1) with local Unix/SHM fast path, remote iroh RFC 9221 QUIC datagrams, and terminal escape firewall |
| 49 | `IDEA-TD-12` | `TD` | `IDEA-0586` | `canonical_new` | 2 | `worlds-and-runtime` | `XL` | `recorded` | IDEA-0361, IDEA-0449, IDEA-0450, IDEA-0457 | IDEA-0549, IDEA-0587 | Two-plane ECS/Graph decoupling (hot in-RAM bevy_ecs ticks + async group-committed causal boundary events & CoW snapshot blobs) |
| 50 | `IDEA-TD-13` | `TD` | `IDEA-0549` | `merged_new` | 2 | `worlds-and-runtime` | `L` | `recorded` | IDEA-0031, IDEA-0034, IDEA-0457, IDEA-0542, IDEA-0586 | IDEA-0587 | Spatial & graph-topology interest management, chunked zone/instance handoff, and relevance-tiered delta replication |
| 51 | `IDEA-TD-14` | `TD` | `IDEA-0587` | `canonical_new` | 3 | `operations` | `L` | `recorded` | IDEA-0035, IDEA-0053, IDEA-0055, IDEA-0549, IDEA-0586 | — | Multi-bot ECS & Kitty companion benchmark harness (100/500/1000/2500 clients + flash-crowd SLO suite) |
| 52 | `IDEA-TD-15` | `TD` | `IDEA-0539` | `merged_into_upstream_phase2` | 2 | `platform-and-language` | `M` | `recorded` | IDEA-0532, IDEA-0534, IDEA-0577, IDEA-0583 | IDEA-0634 | Platform conformance kit: honesty, semantics, journal *(this branch's former IDEA-0517: Machine-runnable 6-suite Platform Conformance Test Kit (id-platform-conformance) and dry-run platform diff CLI)* |
| 53 | `IDEA-TE-01` | `TE` | `IDEA-0458` | `merged_into_upstream_track_e` | 2 | `sync-and-transport` | `M` | `open-issue` | — | IDEA-0459, IDEA-0460, IDEA-0463, IDEA-0467 | Hold world sessions on the server across carriers |
| 54 | `IDEA-TE-02` | `TE` | `IDEA-0588` | `canonical_new` | 3 | `sync-and-transport` | `M` | `recorded` | IDEA-0001, IDEA-0002 | IDEA-0575 | Remote credentialed access for /v1/runs and /v1/sessions with attenuated capability auth |
| 55 | `IDEA-TE-03` | `TE` | `IDEA-0589` | `canonical_new` | 3 | `sync-and-transport` | `L` | `recorded` | IDEA-0454, IDEA-0461 | — | REST API contract standardization beyond world routes: RFC 9457 errors, cursor pagination, and Idempotency-Key |
| 56 | `IDEA-TE-04` | `TE` | `IDEA-0590` | `canonical_new` | 2 | `capabilities` | `M` | `recorded` | IDEA-0004, IDEA-0022 | IDEA-0593 | Async http.request v2 world capability (methods, allowlisted headers, bodies, response headers) |
| 57 | `IDEA-TE-05` | `TE` | `IDEA-0591` | `canonical_new` | 3 | `sync-and-transport` | `L` | `recorded` | IDEA-0218, IDEA-0454, IDEA-0462 | IDEA-0466, IDEA-0467 | WebSocket hardening (frame caps, /ws/stream auth & lag), binary #5808 postcard frames, and arbitrary Sec-WebSocket-Protocol routing |
| 58 | `IDEA-TE-06` | `TE` | `IDEA-0592` | `canonical_new` | 3 | `capabilities` | `L` | `recorded` | IDEA-0004, IDEA-0022 | IDEA-0593 | Outbound ws.connect world capability and net.connect runtime executor |
| 59 | `IDEA-TE-07` | `TE` | `IDEA-0467` | `merged_into_upstream_track_e` | 3 | `sync-and-transport` | `L` | `recorded` | IDEA-0458, IDEA-0591 | — | GraphQL read surface over the graph |
| 60 | `IDEA-TE-08` | `TE` | `IDEA-0593` | `canonical_new` | 3 | `platform-and-language` | `S` | `recorded` | IDEA-0590, IDEA-0592 | — | Pure-Roc id-graphql-client library package layered over http.request and ws.connect |
| 61 | `IDEA-TE-09` | `TE` | `IDEA-0594` | `canonical_new` | 2 | `sync-and-transport` | `L` | `recorded` | IDEA-0006, IDEA-0016, IDEA-0218, IDEA-0449 | IDEA-0211, IDEA-0595 | Canonical wire-invariant envelope (ID-ENV/1) over #5808 postcard schema with signed asymmetric reply_route |
| 62 | `IDEA-TE-10` | `TE` | `IDEA-0595` | `canonical_new` | 2 | `sync-and-transport` | `XL` | `recorded` | IDEA-0033, IDEA-0594 | — | Long-tail transport adapter wave: live MQTT v5, MCP wire daemon, IRCv3, Tor v3, Noise/Veilid, Email, ActivityPub/ATProto |
| 63 | `IDEA-TE-11` | `TE` | `IDEA-0596` | `canonical_new` | 3 | `capabilities` | `S` | `recorded` | IDEA-0447, IDEA-0454, IDEA-0465, IDEA-0579 | — | Machine-readable [platforms.transport] suitability declarations in app.toml and pre-flight upgrade advisories |
| 64 | `IDEA-TE-12` | `TE` | `IDEA-0466` | `merged_into_upstream_track_e` | 3 | `sync-and-transport` | `M` | `open-issue` | IDEA-0591 | — | Transport adapters for the world benchmark harness |
| 65 | `IDEA-TF-01` | `TF` | `IDEA-0486` | `merged_into_upstream_phase2` | 2 | `apps` | `L` | `recorded` | IDEA-0610 | IDEA-0598 | Live-query apps over scoped graph subscriptions *(this branch's former IDEA-0527: Live-querying graph apps (dashboards, saved feeds, spatial graph editors))* |
| 66 | `IDEA-TF-02` | `TF` | `IDEA-0487` | `merged_into_upstream_phase2` | 2 | `apps` | `L` | `open-issue` | IDEA-0473, IDEA-0610 | IDEA-0489, IDEA-0490, IDEA-0604 | Curator apps: scoped creation with travelling provenance *(this branch's former IDEA-0528: External graph object, entity, and link creator apps (clippers, ETL, form builders, peer agents))* |
| 67 | `IDEA-TF-03` | `TF` | `IDEA-0597` | `canonical_new` | 3 | `apps` | `M` | `recorded` | IDEA-0009, IDEA-0019, IDEA-0049 | — | Namespace curation, upstream-opinion voting, and local petname manager apps |
| 68 | `IDEA-TF-04` | `TF` | `IDEA-0598` | `merged_new` | 2 | `authority-and-trust` | `L` | `recorded` | IDEA-0005, IDEA-0008, IDEA-0113, IDEA-0195, IDEA-0366, IDEA-0401, IDEA-0414, IDEA-0486, IDEA-0488 | IDEA-0607 | Composable moderation-as-apps and signed labeler protocol (id.label/1) with review queues, appeals, and federated-delete integration |
| 69 | `IDEA-TF-05` | `TF` | `IDEA-0599` | `canonical_new` | 3 | `apps` | `L` | `recorded` | IDEA-0125, IDEA-0450, IDEA-0451, IDEA-0608 | IDEA-0604 | External-system bridge app pattern (ActivityPub, ATProto, Email, RSS, Git, CalDAV) |
| 70 | `IDEA-TF-06` | `TF` | `IDEA-0600` | `canonical_new` | 3 | `apps` | `M` | `recorded` | IDEA-0449, IDEA-0450, IDEA-0451 | IDEA-0604 | Level 6 gatherer / phase-pipeline shell apps (tournament runner, digest compiler) |
| 71 | `IDEA-TF-07` | `TF` | `IDEA-0601` | `canonical_new` | 3 | `apps` | `M` | `recorded` | IDEA-0446, IDEA-0449, IDEA-0452, IDEA-0484 | — | Starter conformance calculator family (5 apps across L1, L3, and L5) |
| 72 | `IDEA-TF-08` | `TF` | `IDEA-0602` | `canonical_new` | 3 | `apps` | `L` | `recorded` | IDEA-0449, IDEA-0452, IDEA-0484, IDEA-0609 | — | Starter conformance calendar family (personal iCalendar + shared CRDT free/busy) |
| 73 | `IDEA-TF-09` | `TF` | `IDEA-0485` | `merged_into_upstream_phase2` | 2 | `apps` | `M` | `recorded` | IDEA-0484, IDEA-0609 | — | Hidden-information games as the privacy witness *(this branch's former IDEA-0535: Hidden-information card and social-deduction starter games + verifiable shuffle/commit-reveal)* |
| 74 | `IDEA-TF-10` | `TF` | `IDEA-0603` | `canonical_new` | 3 | `apps` | `L` | `recorded` | IDEA-0452, IDEA-0612, IDEA-0613 | — | Board, dice, and real-time multiplayer arcade conformance gap games |
| 75 | `IDEA-TF-11` | `TF` | `IDEA-0453` | `merged_into_phase0` | 3 | `clients-and-shells` | `M` | `inferred` | — | IDEA-0491, IDEA-0532 | Further fantasy consoles as platforms |
| 76 | `IDEA-TF-12` | `TF` | `IDEA-0604` | `canonical_new` | 3 | `apps` | `L` | `recorded` | IDEA-0009, IDEA-0449, IDEA-0450, IDEA-0487, IDEA-0599, IDEA-0600 | — | Everyday utility gap apps (checklists, file drop, whiteboard, polls, timers, pastebin, RSS, bookmarks, contacts) |
| 77 | `IDEA-TF-13` | `TF` | `IDEA-0605` | `canonical_new` | 3 | `platform-and-language` | `L` | `recorded` | IDEA-0320, IDEA-0447, IDEA-0450, IDEA-0451 | — | Bidirectional website equivalents: SSG/SPA ingestion tiers and public-anonymous ID web serving |
| 78 | `IDEA-TF-14` | `TF` | `IDEA-0606` | `canonical_new` | 3 | `platform-and-language` | `L` | `recorded` | IDEA-0344, IDEA-0450 | IDEA-0607, IDEA-0611 | Platform-enforced Asset Slot Contract over graph-referenced blobs (tilesets, sprites, packs) |
| 79 | `IDEA-TF-15` | `TF` | `IDEA-0607` | `canonical_new` | 3 | `capabilities` | `M` | `recorded` | IDEA-0008, IDEA-0598, IDEA-0606 | — | Three-scope asset substitution visibility rules (local-only, opt-in-peers, world-broadcast) and viewer overrides |
| 80 | `IDEA-TF-16` | `TF` | `IDEA-0608` | `canonical_new` | 3 | `platform-and-language` | `L` | `recorded` | IDEA-0069, IDEA-0296, IDEA-0446, IDEA-0451 | IDEA-0599, IDEA-0610, IDEA-0614 | Roc Proposal R1: Composer-generated typed capability & purity profiles replacing stringly-typed RocCap JSON |
| 81 | `IDEA-TF-17` | `TF` | `IDEA-0609` | `canonical_new` | 3 | `platform-and-language` | `M` | `recorded` | IDEA-0031, IDEA-0342 | IDEA-0485, IDEA-0602 | Roc Proposal R2: Plaza ABI v2 per-viewer projections (view_for, records_for) and opaque Secret(a) |
| 82 | `IDEA-TF-18` | `TF` | `IDEA-0610` | `canonical_new` | 3 | `platform-and-language` | `L` | `recorded` | IDEA-0015, IDEA-0449, IDEA-0608 | IDEA-0486, IDEA-0487 | Roc Proposal R3: Typed graph-query, live-subscription, and linked-list journal SDK + schema codegen |
| 83 | `IDEA-TF-19` | `TF` | `IDEA-0611` | `canonical_new` | 3 | `platform-and-language` | `M` | `recorded` | IDEA-0357, IDEA-0606 | — | Roc Proposal R4: Typed declarative component, layout, and asset-slot DSL (id-ui v2) |
| 84 | `IDEA-TF-20` | `TF` | `IDEA-0612` | `canonical_new` | 3 | `platform-and-language` | `M` | `recorded` | IDEA-0457, IDEA-0613 | IDEA-0603 | Roc Proposal R5: Deterministic simulation SDK (id-sim-sdk: BitBoard, DenseGrid, SparseSet ECS, fixed-point) + fixed-array RFC |
| 85 | `IDEA-TF-21` | `TF` | `IDEA-0613` | `canonical_new` | 3 | `platform-and-language` | `L` | `recorded` | IDEA-0218, IDEA-0342 | IDEA-0603, IDEA-0612 | Roc Proposal R6: Upgrade toolchain pin to Roc 0.1.0 + Plaza ABI v2 binary Postcard/CBOR host codec |
| 86 | `IDEA-TF-22` | `TF` | `IDEA-0614` | `canonical_new` | 3 | `platform-and-language` | `M` | `recorded` | IDEA-0296, IDEA-0608 | — | Roc Proposal R7 (Upstream RFC): Stable roc inspect --json CLI and exploratory effect-row granularity |
| 87 | `IDEA-TG-01` | `TG` | `IDEA-0615` | `canonical_new` | 2 | `capabilities` | `L` | `recorded` | IDEA-0001, IDEA-0451 | IDEA-0060, IDEA-0475, IDEA-0617, IDEA-0619, IDEA-0620, IDEA-0621, IDEA-0622, IDEA-0623, IDEA-0624 | 6-level PurityLevel lattice and Dual-Vector World Purity Contract in id-caps |
| 88 | `IDEA-TG-02` | `TG` | `IDEA-0475` | `merged_into_upstream_phase2` | 3 | `platform-and-language` | `M` | `recorded` | IDEA-0468, IDEA-0615, IDEA-0616, IDEA-0620 | IDEA-0490, IDEA-0617, IDEA-0625 | Phase record for gatherer pipelines *(this branch's former IDEA-0549: ID-PCAP-v1 Phase Capture and Deterministic Offline Replay Format for L6 Gatherer Pipelines)* |
| 89 | `IDEA-TG-03` | `TG` | `IDEA-0616` | `canonical_new` | 2 | `worlds-and-runtime` | `M` | `recorded` | IDEA-0010, IDEA-0298 | IDEA-0310, IDEA-0475, IDEA-0617, IDEA-0624, IDEA-0625, IDEA-0627 | Strict Deterministic Wasmtime Engine Pool (DeterminismProfile::StrictV1, memory_init_cow=false) in sandbox.rs |
| 90 | `IDEA-TG-04` | `TG` | `IDEA-0617` | `canonical_new` | 2 | `worlds-and-runtime` | `L` | `recorded` | IDEA-0444, IDEA-0450, IDEA-0475, IDEA-0615, IDEA-0616, IDEA-0620 | IDEA-0618, IDEA-0625 | Content-ID runtime execution memoization cache (RuntimeMemoCache) across levels L1-L6 |
| 91 | `IDEA-TG-05` | `TG` | `IDEA-0618` | `canonical_new` | 3 | `authority-and-trust` | `M` | `recorded` | IDEA-0006, IDEA-0016, IDEA-0617 | — | Zero-trust shared memo cache verification, spot-check auditing, and B18 probe isolation |
| 92 | `IDEA-TG-06` | `TG` | `IDEA-0619` | `canonical_new` | 3 | `capabilities` | `M` | `recorded` | IDEA-0022, IDEA-0450, IDEA-0615 | — | Level 5 (FetchImpure) declarative fetch policy and optional fetch-response recording |
| 93 | `IDEA-TG-07` | `TG` | `IDEA-0620` | `canonical_new` | 3 | `platform-and-language` | `M` | `recorded` | IDEA-0006, IDEA-0080, IDEA-0450, IDEA-0615 | IDEA-0475, IDEA-0617 | Level 2 (ReproducibleWithDeps) pinned content-addressed dependency closure and dep.read provider |
| 94 | `IDEA-TG-08` | `TG` | `IDEA-0621` | `canonical_new` | 3 | `capabilities` | `M` | `recorded` | IDEA-0446, IDEA-0447, IDEA-0615 | — | app.toml and world.toml purity_level schema, used_caps admission gate, and transposition invariance |
| 95 | `IDEA-TG-09` | `TG` | `IDEA-0622` | `canonical_new` | 3 | `capabilities` | `M` | `recorded` | IDEA-0615 | — | Static and runtime Embed non-interference and shared-channel breach detector |
| 96 | `IDEA-TG-10` | `TG` | `IDEA-0623` | `canonical_new` | 3 | `discovery` | `S` | `recorded` | IDEA-0043, IDEA-0060, IDEA-0615 | — | Remix purity-delta re-certification and zero-trust-inheritance gate |
| 97 | `IDEA-TG-11` | `TG` | `IDEA-0624` | `canonical_new` | 3 | `worlds-and-runtime` | `M` | `recorded` | IDEA-0449, IDEA-0558, IDEA-0615, IDEA-0616 | IDEA-0310, IDEA-0456, IDEA-0625 | Level 3 (JournalPure) nondeterminism capture interceptor and periodic signed checkpoint memoization |
| 98 | `IDEA-TG-12` | `TG` | `IDEA-0625` | `canonical_new` | 3 | `operations` | `S` | `recorded` | IDEA-0475, IDEA-0616, IDEA-0617, IDEA-0624 | — | Purity, Wasmtime NaN-canonicalization, and Content-ID memoization benchmark suite |
| 99 | `IDEA-TH-01` | `TH` | `IDEA-0567` | `merged_new` | 2 | `graph-and-query` | `XL` | `recorded` | IDEA-0003, IDEA-0005, IDEA-0008, IDEA-0014, IDEA-0226, IDEA-0505 | IDEA-0035 | Capability-cohort coalesced live graph fan-out (predicate router, DBSP shared IVM, and adaptive tick batching) |
| 100 | `IDEA-TH-02` | `TH` | `IDEA-0626` | `canonical_new` | 2 | `store-and-data` | `L` | `recorded` | IDEA-0014 | — | Waiter-coalescing zero-loss group commit and streaming journal compaction |
| 101 | `IDEA-TH-03` | `TH` | `IDEA-0558` | `merged_new` | 2 | `store-and-data` | `L` | `recorded` | IDEA-0005, IDEA-0006, IDEA-0008, IDEA-0449, IDEA-0450 | IDEA-0456, IDEA-0624 | Verified fast journal replay: weak-key-guarded Ed25519 batch verification, signed checkpoint chains, O(log N) skip-links, and anti-spam index |
| 102 | `IDEA-TH-04` | `TH` | `IDEA-0627` | `canonical_new` | 2 | `worlds-and-runtime` | `L` | `recorded` | IDEA-0259, IDEA-0616 | — | Pooled Hub Wasmtime Engine (RuntimeProfile::PooledHubV1: PoolingAllocationConfig, memory_init_cow=true, turn-based hibernation) |
| 103 | `IDEA-TH-05` | `TH` | `IDEA-0628` | `canonical_new` | 3 | `operations` | `S` | `recorded` | IDEA-0258 | — | File-descriptor hygiene, lazy journal FD pooling, and RLIMIT_NOFILE startup guard |
| 104 | `IDEA-TH-06` | `TH` | `IDEA-0629` | `canonical_new` | 2 | `discovery` | `M` | `recorded` | IDEA-0009, IDEA-0019, IDEA-0040, IDEA-0542 | — | Thundering-herd-proof namespace resolution: signed snapshots, jittered leases, negative LRU, and local petname immunity |
| 105 | `IDEA-TH-07` | `TH` | `IDEA-0185` | `merged_into_phase0` | 3 | `store-and-data` | `M` | `recorded` | IDEA-0647 | — | Whole-node backup and restore verbs |
| 106 | `IDEA-TH-08` | `TH` | `IDEA-0630` | `canonical_new` | 2 | `hosting` | `L` | `recorded` | IDEA-0021, IDEA-0050, IDEA-0052, IDEA-0520, IDEA-0647 | — | 4-shape world graduation/evacuation CLI (id world migrate/evacuate, WorldMoved) and hosted-worker POST /v1/import parity |
| 107 | `IDEA-TH-09` | `TH` | `IDEA-0494` | `merged_into_upstream_phase2` | 2 | `data` | `M` | `recorded` | IDEA-0493 | IDEA-0499 | S3-compatible blob tier behind the content store *(this branch's former IDEA-0565: Unified BLAKE3-indexed object-bucket blob offload (R2/B2/S3) with CDN and swarm provider interop)* |
| 108 | `IDEA-TH-10` | `TH` | `IDEA-0631` | `canonical_new` | 3 | `clients-and-shells` | `M` | `recorded` | IDEA-0447, IDEA-0455 | — | Zero-install browser join bridge and honest offline-host queue UX for Shape 2 friend invites |
| 109 | `IDEA-TH-11` | `TH` | `IDEA-0632` | `canonical_new` | 3 | `identity` | `M` | `recorded` | IDEA-0026, IDEA-0134 | — | Guided key-backup onboarding, selective mobile blob sync, and tested key-loss recovery drills |
| 110 | `IDEA-TH-12` | `TH` | `IDEA-0633` | `merged_new` | 2 | `platform-and-language` | `L` | `recorded` | IDEA-0170, IDEA-0175, IDEA-0268, IDEA-0269, IDEA-0444, IDEA-0647, IDEA-0650 | — | Five-year runnable archive guarantee: versioned ABI/UI compat shims, cold-tier offline replay, and standing reflection gate |
| 111 | `IDEA-TI-01` | `TI` | `IDEA-0634` | `canonical_new` | 2 | `operations` | `L` | `recorded` | IDEA-0033, IDEA-0446, IDEA-0447, IDEA-0539 | IDEA-0452 | Unified cross-platform app test harness and capability-shortfall matrix runner |
| 112 | `IDEA-TI-02` | `TI` | `IDEA-0635` | `canonical_new` | 2 | `operations` | `L` | `recorded` | IDEA-0053, IDEA-0055, IDEA-0449 | — | Deterministic multiplayer network and storage simulator (id-netsim) |
| 113 | `IDEA-TI-03` | `TI` | `IDEA-0456` | `merged_into_phase0` | 3 | `operations` | `M` | `inferred` | IDEA-0558, IDEA-0624 | IDEA-0551 | Time-travel debugging from journals |
| 114 | `IDEA-TI-04` | `TI` | `IDEA-0636` | `canonical_new` | 2 | `graph-and-query` | `L` | `recorded` | IDEA-0148, IDEA-0175, IDEA-0196, IDEA-0243 | IDEA-0637 | Content-addressed bidirectional schema lens runtime for multi-version P2P coexistence |
| 115 | `IDEA-TI-05` | `TI` | `IDEA-0637` | `canonical_new` | 3 | `store-and-data` | `L` | `recorded` | IDEA-0243, IDEA-0636, IDEA-0639 | — | Throttled background expand-contract migration runner for multi-TB hubs |
| 116 | `IDEA-TI-06` | `TI` | `IDEA-0562` | `merged_new` | 3 | `discovery` | `M` | `recorded` | IDEA-0009, IDEA-0040, IDEA-0146, IDEA-0253, IDEA-0381, IDEA-0476, IDEA-0542, IDEA-0561 | — | Jini-leased public/graph namespace bindings, UTS #39 confusable guards, anti-squatting policies, and forkable dispute trails |
| 117 | `IDEA-TI-07` | `TI` | `IDEA-0561` | `merged_new` | 2 | `identity` | `L` | `recorded` | IDEA-0009, IDEA-0019, IDEA-0060, IDEA-0146, IDEA-0230 | IDEA-0562, IDEA-0641 | Generalized petnames, multi-upstream namespace resolver chains, and target-flip anti-hijack diffing |
| 118 | `IDEA-TI-08` | `TI` | `IDEA-0638` | `canonical_new` | 2 | `identity` | `L` | `recorded` | IDEA-0120, IDEA-0132, IDEA-0137 | — | KERI pre-rotation key commitments and threshold-encrypted historical backup recovery |
| 119 | `IDEA-TI-09` | `TI` | `IDEA-0639` | `canonical_new` | 2 | `capabilities` | `L` | `recorded` | IDEA-0046, IDEA-0097, IDEA-0249, IDEA-0412, IDEA-0542 | IDEA-0637, IDEA-0644, IDEA-0646, IDEA-0649 | Six-vector attenuatable and leasable QuotaCap capability tokens with DRF scheduling |
| 120 | `IDEA-TI-10` | `TI` | `IDEA-0598` | `merged_new` | 2 | `authority-and-trust` | `L` | `recorded` | IDEA-0005, IDEA-0008, IDEA-0113, IDEA-0195, IDEA-0366, IDEA-0401, IDEA-0414, IDEA-0486, IDEA-0488 | IDEA-0607 | Composable moderation-as-apps and signed labeler protocol (id.label/1) with review queues, appeals, and federated-delete integration |
| 121 | `IDEA-TI-11` | `TI` | `IDEA-0640` | `canonical_new` | 2 | `clients-and-shells` | `L` | `recorded` | IDEA-0357, IDEA-0511 | IDEA-0641 | WCAG 2.2 AA lowering, UAX #9 BiDi isolation + Trojan-Source stripping, and UAX #29/#11 cell widths |
| 122 | `IDEA-TI-12` | `TI` | `IDEA-0641` | `canonical_new` | 2 | `platform-and-language` | `L` | `recorded` | IDEA-0450, IDEA-0561, IDEA-0640 | — | Decentralized localization bundles (l10n.bundle/1, Fluent FTL / MF2) as Track B overlays |
| 123 | `IDEA-TI-13` | `TI` | `IDEA-0642` | `canonical_new` | 2 | `clients-and-shells` | `L` | `recorded` | IDEA-0024, IDEA-0076, IDEA-0357, IDEA-0448 | — | Declarative audio, music, spatial sound, and speech components in Ui.roc and id-render |
| 124 | `IDEA-TI-14` | `TI` | `IDEA-0643` | `canonical_new` | 2 | `store-and-data` | `L` | `recorded` | IDEA-0215, IDEA-0450 | — | Chunked ABR streaming media manifests (media.manifest/1) over Bao-tree and CMAF/fMP4 |
| 125 | `IDEA-TI-15` | `TI` | `IDEA-0644` | `canonical_new` | 3 | `sync-and-transport` | `L` | `recorded` | IDEA-0314, IDEA-0639 | — | Low-latency live audio and voice transport over QUIC Opus / Media over QUIC (MoQ) |
| 126 | `IDEA-TI-16` | `TI` | `IDEA-0645` | `canonical_new` | 2 | `discovery` | `L` | `recorded` | IDEA-0040, IDEA-0253, IDEA-0380, IDEA-0382 | — | Four-layer zero-monopoly cross-namespace discovery fabric |
| 127 | `IDEA-TI-17` | `TI` | `IDEA-0646` | `canonical_new` | 2 | `graph-and-query` | `L` | `recorded` | IDEA-0008, IDEA-0222, IDEA-0227, IDEA-0240, IDEA-0639 | — | Capability-partitioned Tantivy, FTS5, and vector graph search with zero authority leakage |
| 128 | `IDEA-TI-18` | `TI` | `IDEA-0647` | `canonical_new` | 2 | `store-and-data` | `L` | `recorded` | IDEA-0071, IDEA-0118, IDEA-0181 | IDEA-0185, IDEA-0630, IDEA-0633, IDEA-0648 | Streaming IDBUNDLE/2 (CARv2-class) binary whole-world archive format with trailing BLAKE3 index and BagIt wrapper |
| 129 | `IDEA-TI-19` | `TI` | `IDEA-0648` | `canonical_new` | 2 | `operations` | `L` | `recorded` | IDEA-0036, IDEA-0168, IDEA-0170, IDEA-0513, IDEA-0647 | — | Multi-TB hub disaster recovery: store-specific PITR, live restore drills, and epoch-fenced failover |
| 130 | `IDEA-TI-20` | `TI` | `IDEA-0649` | `canonical_new` | 2 | `operations` | `M` | `recorded` | IDEA-0067, IDEA-0127, IDEA-0252, IDEA-0447, IDEA-0639 | IDEA-0650 | Privacy-preserving OwnerReport v2 author observability with pre-flight shortfalls and PPM DAP |
| 131 | `IDEA-TI-21` | `TI` | `IDEA-0650` | `canonical_new` | 2 | `platform-and-language` | `M` | `recorded` | IDEA-0004, IDEA-0342, IDEA-0649 | IDEA-0633 | Five-stage deprecation lifecycle with RFC 9745/8594 wire signals and static id world doctor lints |
| 132 | `IDEA-TI-22` | `TI` | `IDEA-0633` | `merged_new` | 2 | `platform-and-language` | `L` | `recorded` | IDEA-0170, IDEA-0175, IDEA-0268, IDEA-0269, IDEA-0444, IDEA-0647, IDEA-0650 | — | Five-year runnable archive guarantee: versioned ABI/UI compat shims, cold-tier offline replay, and standing reflection gate |

---

## 7. Placeholder-ID Protocol & Live GitHub Twin-Check Summary

Under the Placeholder-ID Protocol (`Refs #18437`), **zero GitHub write mutations (`gh issue create` / `gh issue comment`) were executed** in Phase 2. Instead, [`candidate-issues.toml`](candidate-issues.toml) provides the fully audited, execution-ready manifest checked against all **`686`** live `OPEN` issues and **`392`** live repo labels on `developing-today/code` at `2026-12-03T13:45Z`:

- **Raw Phase 1 candidate issues audited:** **`95`** (`A:9, B:10, C:8, D:8, E:10, F:16, G:7, H:9, I:18`).
- **Dropped as exact live/landed twins (`2`):**
  - `TE-NEW-01` -> `#18618` (`IDEA-0458`/`0459`/`0463`, held HTTPS fallback sessions + SSE leg — closed `COMPLETED` `2026-12-03T00:52:30Z` via `PR #18680`)
  - `TE-NEW-10` -> `#18619` (`IDEA-0466`, `world_bench` transport adapters + `tc netem` addendum — live `OPEN`, converted to `[[cross_link_comment]]`)
- **Dropped as high-overlap existing Phase 0 issue (`1` -> converted to `[[cross_link_comment]]`):**
  - `TB-NEW-06` -> `#7612` (`IDEA-0015`/`IDEA-0445`, native graph navigation API v1)
- **Consolidated cross-track duplicate candidates (`8` absorbed cleanly with zero lost scope):**
  - `TI-NEW-06` & `TI-NEW-07` -> `TB-NEW-09` (unified petnames, multi-upstream chains, Jini-leased bindings, UTS #39 confusables & anti-hijack diffing)
  - `TD-NEW-05` -> `TB-NEW-05` (unified `[storage.needs]`, 3-scope `fs.scoped`, `fs.host.explicit`, and compound FS+HTTP disclosure)
  - `TH-NEW-05` -> `TB-NEW-03` (unified `id.journal/v1`, weak-key-guarded Ed25519 `verify_batch`, and signed checkpoints)
  - `TH-NEW-04` -> `TC-NEW-02` (unified `GraphSub v1` + capability-cohort coalesced fan-out / DBSP IVM)
  - `TI-NEW-16` -> `TH-NEW-07` (unified `IDBUNDLE/2` + whole-node `id backup`/`id restore` + compaction/lock/FD hygiene)
  - `TH-NEW-09` -> `TI-NEW-18` (5-stage deprecation + 5-year compat shims & reflection gate; key-backup/recovery drill folded into `TI-NEW-08`)
  - `TI-NEW-01` -> `TD-NEW-08` (unified 6-suite `id-platform-conformance` kit + `id world test-matrix`)
- **Disjoint coverage & acyclic candidate dependency DAG:** Every `[[candidate_issue]]` strictly separates co-implemented `additional_idea_ids` (mutually disjoint across all `85` candidates, with `TC-NEW-01` anchored on foundational `IDEA-0568` co-implementing `IDEA-0566`, and `IDEA-0647` co-implementing absorbed `IDEA-0185` and `IDEA-0628`) from contextual `related_idea_ids`, deriving `depends_on` deterministically from `idea-inventory.toml` (`85 / 85` candidate & placeholder-only Kahn acyclic, `612 / 612` full-`646` contracted quotient Kahn acyclic, `23 / 23` multi-idea bundles convex, `0` cycles, `0` dropped direct prerequisites, `0` fabricated non-ancestor dependencies).
- **Label normalization:** `8` occurrences of non-existent `effort/xl` were normalized to live `effort/l`; 100% of labels in `candidate-issues.toml` exist verbatim among `developing-today/code`'s `392` live repo labels.
- **Rebase adjustments to the manifest:** all placeholder/additional/related IDs use the post-rebase numbering; `IDEA-0486` was re-scoped (its bundle member `IDEA-0487` is already tracked by live `OPEN` `#18845`, so it moved to `related_idea_ids` / `related_open_issues`); the old `IDEA-0507` bundle was split into `IDEA-0533` (specialization declarations + 4-transport pre-connect API) and `IDEA-0583` (pre-flight shortfall tree) because merging into upstream `IDEA-0533` made the three-idea bundle non-convex (`IDEA-0533`→`IDEA-0534`→`IDEA-0536`→`IDEA-0583`); no candidate was dropped as already landed upstream (a title-similarity twin check against all `686` open issues found a maximum Jaccard overlap of 0.25).
- **Final manifest totals:** **`85`** deduplicated net-new `[[candidate_issue]]` entries (each carrying a unique canonical `placeholder_id` and `Refs #18437`) + **`75`** live-verified `OPEN` `[[cross_link_comment]]` targets (`0` closed issues: `#9111` closed `COMPLETED` `2026-12-03T00:22:32Z` redirected to live `OPEN` parent `#9106`; `#18618` `PR #18680`, `#18620` `PR #18688`, `#18621` `PR #18667`, `#18622` `PR #18700`, and `#18490` `PR #18712`, `#10156`, `#10170`, `#557` `PR #18809`, and `#18519` `PR #19095` closed `COMPLETED`, and `#18665` closed `NOT_PLANNED`, all removed from both `[[cross_link_comment]]` and `related_open_issues`; live `OPEN` `#18619` retained).

### Linked Phase 1 Research Tracks

- **Track A (History & Prior Art, 14 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`](../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md)
- **Track B (Data: Stores, Graphs, Blobs, Journals & Namespaces, 11 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md)
- **Track C (The Graph Layer: Access, Query & OCAP, 12 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md)
- **Track D (Platforms: Components, Specializations, Caps, Kitty & ECS, 15 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md`](../2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md)
- **Track E (Protocols & Transports Audit, 12 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md`](../2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md)
- **Track F (Apps: Graph Apps, Starter Library, Consoles, Assets & Roc, 22 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md`](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md)
- **Track G (6-Level Purity & Reproducibility Taxonomy, 12 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md`](../2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md)
- **Track H (Scale Cliffs, 4-Shape Hosting & Reflection Memo, 12 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md`](../2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md)
- **Track I (Cross-Cutting Gap Areas (All 10 Domains), 22 provisional ideas):** [`doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md`](../2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md)

---

## 8. Old → New ID Mapping (Rebase onto Upstream Phase 2 Numbering)

Before the rebase this branch's aggregation occupied `IDEA-0468..IDEA-0585`; upstream main meanwhile allocated `IDEA-0468..IDEA-0541` to its own Phase 2 slice 1, so (per the rule "upstream IDs are authoritative; never renumber upstream") this branch's entries were renumbered or merged:

- `IDEA-0001..IDEA-0467` are unchanged.
- `109` entries were renumbered **in ascending old-ID order** into the next free IDs `IDEA-0542..IDEA-0650`.
- `9` entries describe the same deliverable as an upstream row and were merged into it (the upstream row is authoritative and unchanged in meaning).
- Every cross-reference (`depends_on` / `unblocks`, `candidate-issues.toml` placeholder/additional/related IDs, the living chapter, the tables above and `doc/README.md`) uses the new numbering.

| Old ID (pre-rebase branch) | New ID | Disposition | Old title | Upstream row title (merged rows only) |
| --- | --- | --- | --- | --- |
| `IDEA-0468` | `IDEA-0542` | renumbered | Unified Jini-style distributed leasing contract across capabilities, grants, sessions, and namespaces | — |
| `IDEA-0469` | `IDEA-0543` | renumbered | Plan 9 per-session private namespace mount table unifying capability composition and operator-chosen storage | — |
| `IDEA-0470` | `IDEA-0544` | renumbered | KeyKOS Factory discreetness verification and transitive Sense-Key read-only attenuation | — |
| `IDEA-0471` | `IDEA-0545` | renumbered | E-style Membrane transitive deep revocation across embedded sub-worlds and capability bridges | — |
| `IDEA-0472` | `IDEA-0546` | renumbered | VRChat-style client-enforceable Performance Rank budgets and trust-tiered safety shields | — |
| `IDEA-0473` | `IDEA-0481` | merged into upstream row | Five-tier HyperCard/DragonSpeak/Twine authoring gradient compiling onto pure Roc | An explicit authoring gradient for ID apps |
| `IDEA-0474` | `IDEA-0547` | renumbered | OpenDoc/Bento compound-document part lifecycle, focus/menu negotiation, and crash-contained closure export | — |
| `IDEA-0475` | `IDEA-0548` | renumbered | PennMUSH-style declarative typed boolean admission locks (`@lock`) and granular `@power` scopes | — |
| `IDEA-0476` | `IDEA-0549` | renumbered | Spatial & graph-topology interest management, chunked zone/instance handoff, and relevance-tiered delta replication | — |
| `IDEA-0477` | `IDEA-0550` | renumbered | FidoNet/QWK store-and-forward offline sync packet profile with cryptographic SEEN-BY/PATH loop prevention | — |
| `IDEA-0478` | `IDEA-0551` | renumbered | PARC Smalltalk/Masterscope live read-only world, graph, and capability cross-reference inspector | — |
| `IDEA-0479` | `IDEA-0552` | renumbered | Inform/Glk-style semantic I/O gestalt negotiation and Quetzal portable snapshot profile | — |
| `IDEA-0480` | `IDEA-0553` | renumbered | Croquet TeaTime-style stateless input-reflector mode for deterministic pure and journal-pure multiplayer worlds | — |
| `IDEA-0481` | `IDEA-0554` | renumbered | Land/parcel capability domains (#6015) and LambdaMOO/Habitat constitutional world-governance template | — |
| `IDEA-0482` | `IDEA-0555` | renumbered | Operator-chosen storage needs declaration contract for apps | — |
| `IDEA-0483` | `IDEA-0556` | renumbered | Isolated scoped filesystem capability (fs.scoped via cap-std/openat2) and sensor-like host escape hatch (fs.host.explicit) | — |
| `IDEA-0484` | `IDEA-0557` | renumbered | Capability-masked GraphAcceleratorPort boundary for SuiteSparse:GraphBLAS and Differential Dataflow | — |
| `IDEA-0485` | `IDEA-0558` | renumbered | Verified fast journal replay: weak-key-guarded Ed25519 batch verification, signed checkpoint chains, O(log N) skip-links, and anti-spam index | — |
| `IDEA-0486` | `IDEA-0559` | renumbered | Flat-file high-frequency capture to graph-journal batch-ingest bridge | — |
| `IDEA-0487` | `IDEA-0560` | renumbered | Three-tier blob deduplication policy and unified fenced physical GC activation | — |
| `IDEA-0488` | `IDEA-0561` | renumbered | Generalized petnames, multi-upstream namespace resolver chains, and target-flip anti-hijack diffing | — |
| `IDEA-0489` | `IDEA-0562` | renumbered | Jini-leased public/graph namespace bindings, UTS #39 confusable guards, anti-squatting policies, and forkable dispute trails | — |
| `IDEA-0490` | `IDEA-0563` | renumbered | Tiered Parquet + Apache Iceberg cold-history compactor on ObjectBucketPort | — |
| `IDEA-0491` | `IDEA-0564` | renumbered | SQLite-in-S3/R2 single-writer Litestream backup and read-only HTTP-VFS archive adapters | — |
| `IDEA-0492` | `IDEA-0565` | renumbered | Refresh stale research-media.md ceiling finding and decide MediaStream oversize abort semantics | — |
| `IDEA-0493` | `IDEA-0566` | renumbered | Wire GraphQueryIR evaluator directly onto GraphIndex with keyset pagination | — |
| `IDEA-0494` | `IDEA-0505` | merged into upstream row | Live graph query subscriptions (GraphSub v1) with causal watermarks and credit backpressure | Live queries: declared query + journal position, with attributed retractions |
| `IDEA-0495` | `IDEA-0567` | renumbered | Capability-cohort coalesced live graph fan-out (predicate router, DBSP shared IVM, and adaptive tick batching) | — |
| `IDEA-0496` | `IDEA-0568` | renumbered | Secondary covering indexes and incremental retraction table for GraphIndex | — |
| `IDEA-0497` | `IDEA-0569` | renumbered | External typed object, entity, and link creation pipeline with AppendAdmission and watcher fan-out | — |
| `IDEA-0498` | `IDEA-0570` | renumbered | Bounded stratified Datalog surface compiled into GraphQueryIR | — |
| `IDEA-0499` | `IDEA-0571` | renumbered | Paired-world non-interference suite closing query existence, step-budget, cursor, and hidden-hop side channels | — |
| `IDEA-0500` | `IDEA-0572` | renumbered | IdCapChain v2 and id-willow/v1 profile unifying p2panda logs, Willow 3D areas, Meadowcap, and delegation.rs | — |
| `IDEA-0501` | `IDEA-0573` | renumbered | WGPS Confidential Sync (PIO + 3D-RBSR) and CapTP pipelining (/id-captp/1) over iroh 1.x | — |
| `IDEA-0502` | `IDEA-0574` | renumbered | Four-layer distributed capability revocation (Jini leases, p2panda-auth/DCGKA rotation, Willow epoch/prefix overwrite, signed revocations & clawback) | — |
| `IDEA-0503` | `IDEA-0575` | renumbered | Sender-constrained HTTP/REST/WS capability wire profile (RFC 9421 / RFC 9449 DPoP) and REST-only agent gateway | — |
| `IDEA-0504` | `IDEA-0576` | renumbered | Attenuated ActivityPub/Fediverse bridge and zero-install fragment-to-DPoP plain web capability gateway | — |
| `IDEA-0505` | `IDEA-0577` | renumbered | Reconcile id-render #5849 vocabulary.rs with runtime semantic/1 ALLOWED_SEMANTIC_KINDS and complete 10 fallthrough lowerers | — |
| `IDEA-0506` | `IDEA-0578` | renumbered | semantic/2 cross-platform component expansion (12 new portable component kinds with 7-platform degradation) | — |
| `IDEA-0507` | `IDEA-0533` | merged into upstream row | Four-tier behavioral-divergence severity tags and signed specialization manifest (id.specialization-manifest.v1) | One platform-declaration format for specializations |
| `IDEA-0508` | `IDEA-0579` | renumbered | Four-transport pre-connect Query API and Pre-Connect Parity Card UX | — |
| `IDEA-0509` | `IDEA-0580` | renumbered | Graceful-degradation cap_state bootstrap event and RocCap runtime grant probes | — |
| `IDEA-0510` | `IDEA-0581` | renumbered | Terminal + Scoped HTTP (curl) custom composed Roc platform profile (id-term-http-scoped@1) | — |
| `IDEA-0511` | `IDEA-0582` | renumbered | Compound-risk exfiltration disclosure (fs.scoped + http.fetch) and automatic minimal capability-bundle synthesis | — |
| `IDEA-0512` | `IDEA-0583` | renumbered | Explainable Pre-Flight Shortfall Tree and mutually inspectable SessionCapabilityAgreement handshake | — |
| `IDEA-0513` | `IDEA-0584` | renumbered | Kitty Graphics fast-path extensions: POSIX SHM (t=s with immediate-unlink ring), dirty-rect frames (a=f/a=c), sync output (?2026), and Kitty keyboard release events (CSI > 3 u) | — |
| `IDEA-0514` | `IDEA-0585` | renumbered | Two-process Companion Wire Protocol (id-companion/1) with local Unix/SHM fast path, remote iroh RFC 9221 QUIC datagrams, and terminal escape firewall | — |
| `IDEA-0515` | `IDEA-0586` | renumbered | Two-plane ECS/Graph decoupling (hot in-RAM bevy_ecs ticks + async group-committed causal boundary events & CoW snapshot blobs) | — |
| `IDEA-0516` | `IDEA-0587` | renumbered | Multi-bot ECS & Kitty companion benchmark harness (100/500/1000/2500 clients + flash-crowd SLO suite) | — |
| `IDEA-0517` | `IDEA-0539` | merged into upstream row | Machine-runnable 6-suite Platform Conformance Test Kit (id-platform-conformance) and dry-run platform diff CLI | Platform conformance kit: honesty, semantics, journal |
| `IDEA-0518` | `IDEA-0588` | renumbered | Remote credentialed access for /v1/runs and /v1/sessions with attenuated capability auth | — |
| `IDEA-0519` | `IDEA-0589` | renumbered | REST API contract standardization beyond world routes: RFC 9457 errors, cursor pagination, and Idempotency-Key | — |
| `IDEA-0520` | `IDEA-0590` | renumbered | Async http.request v2 world capability (methods, allowlisted headers, bodies, response headers) | — |
| `IDEA-0521` | `IDEA-0591` | renumbered | WebSocket hardening (frame caps, /ws/stream auth & lag), binary #5808 postcard frames, and arbitrary Sec-WebSocket-Protocol routing | — |
| `IDEA-0522` | `IDEA-0592` | renumbered | Outbound ws.connect world capability and net.connect runtime executor | — |
| `IDEA-0523` | `IDEA-0593` | renumbered | Pure-Roc id-graphql-client library package layered over http.request and ws.connect | — |
| `IDEA-0524` | `IDEA-0594` | renumbered | Canonical wire-invariant envelope (ID-ENV/1) over #5808 postcard schema with signed asymmetric reply_route | — |
| `IDEA-0525` | `IDEA-0595` | renumbered | Long-tail transport adapter wave: live MQTT v5, MCP wire daemon, IRCv3, Tor v3, Noise/Veilid, Email, ActivityPub/ATProto | — |
| `IDEA-0526` | `IDEA-0596` | renumbered | Machine-readable [platforms.transport] suitability declarations in app.toml and pre-flight upgrade advisories | — |
| `IDEA-0527` | `IDEA-0486` | merged into upstream row | Live-querying graph apps (dashboards, saved feeds, spatial graph editors) | Live-query apps over scoped graph subscriptions |
| `IDEA-0528` | `IDEA-0487` | merged into upstream row | External graph object, entity, and link creator apps (clippers, ETL, form builders, peer agents) | Curator apps: scoped creation with travelling provenance |
| `IDEA-0529` | `IDEA-0597` | renumbered | Namespace curation, upstream-opinion voting, and local petname manager apps | — |
| `IDEA-0530` | `IDEA-0598` | renumbered | Composable moderation-as-apps and signed labeler protocol (id.label/1) with review queues, appeals, and federated-delete integration | — |
| `IDEA-0531` | `IDEA-0599` | renumbered | External-system bridge app pattern (ActivityPub, ATProto, Email, RSS, Git, CalDAV) | — |
| `IDEA-0532` | `IDEA-0600` | renumbered | Level 6 gatherer / phase-pipeline shell apps (tournament runner, digest compiler) | — |
| `IDEA-0533` | `IDEA-0601` | renumbered | Starter conformance calculator family (5 apps across L1, L3, and L5) | — |
| `IDEA-0534` | `IDEA-0602` | renumbered | Starter conformance calendar family (personal iCalendar + shared CRDT free/busy) | — |
| `IDEA-0535` | `IDEA-0485` | merged into upstream row | Hidden-information card and social-deduction starter games + verifiable shuffle/commit-reveal | Hidden-information games as the privacy witness |
| `IDEA-0536` | `IDEA-0603` | renumbered | Board, dice, and real-time multiplayer arcade conformance gap games | — |
| `IDEA-0537` | `IDEA-0604` | renumbered | Everyday utility gap apps (checklists, file drop, whiteboard, polls, timers, pastebin, RSS, bookmarks, contacts) | — |
| `IDEA-0538` | `IDEA-0605` | renumbered | Bidirectional website equivalents: SSG/SPA ingestion tiers and public-anonymous ID web serving | — |
| `IDEA-0539` | `IDEA-0606` | renumbered | Platform-enforced Asset Slot Contract over graph-referenced blobs (tilesets, sprites, packs) | — |
| `IDEA-0540` | `IDEA-0607` | renumbered | Three-scope asset substitution visibility rules (local-only, opt-in-peers, world-broadcast) and viewer overrides | — |
| `IDEA-0541` | `IDEA-0608` | renumbered | Roc Proposal R1: Composer-generated typed capability & purity profiles replacing stringly-typed RocCap JSON | — |
| `IDEA-0542` | `IDEA-0609` | renumbered | Roc Proposal R2: Plaza ABI v2 per-viewer projections (view_for, records_for) and opaque Secret(a) | — |
| `IDEA-0543` | `IDEA-0610` | renumbered | Roc Proposal R3: Typed graph-query, live-subscription, and linked-list journal SDK + schema codegen | — |
| `IDEA-0544` | `IDEA-0611` | renumbered | Roc Proposal R4: Typed declarative component, layout, and asset-slot DSL (id-ui v2) | — |
| `IDEA-0545` | `IDEA-0612` | renumbered | Roc Proposal R5: Deterministic simulation SDK (id-sim-sdk: BitBoard, DenseGrid, SparseSet ECS, fixed-point) + fixed-array RFC | — |
| `IDEA-0546` | `IDEA-0613` | renumbered | Roc Proposal R6: Upgrade toolchain pin to Roc 0.1.0 + Plaza ABI v2 binary Postcard/CBOR host codec | — |
| `IDEA-0547` | `IDEA-0614` | renumbered | Roc Proposal R7 (Upstream RFC): Stable roc inspect --json CLI and exploratory effect-row granularity | — |
| `IDEA-0548` | `IDEA-0615` | renumbered | 6-level PurityLevel lattice and Dual-Vector World Purity Contract in id-caps | — |
| `IDEA-0549` | `IDEA-0475` | merged into upstream row | ID-PCAP-v1 Phase Capture and Deterministic Offline Replay Format for L6 Gatherer Pipelines | Phase record for gatherer pipelines |
| `IDEA-0550` | `IDEA-0616` | renumbered | Strict Deterministic Wasmtime Engine Pool (DeterminismProfile::StrictV1, memory_init_cow=false) in sandbox.rs | — |
| `IDEA-0551` | `IDEA-0617` | renumbered | Content-ID runtime execution memoization cache (RuntimeMemoCache) across levels L1-L6 | — |
| `IDEA-0552` | `IDEA-0618` | renumbered | Zero-trust shared memo cache verification, spot-check auditing, and B18 probe isolation | — |
| `IDEA-0553` | `IDEA-0619` | renumbered | Level 5 (FetchImpure) declarative fetch policy and optional fetch-response recording | — |
| `IDEA-0554` | `IDEA-0620` | renumbered | Level 2 (ReproducibleWithDeps) pinned content-addressed dependency closure and dep.read provider | — |
| `IDEA-0555` | `IDEA-0621` | renumbered | app.toml and world.toml purity_level schema, used_caps admission gate, and transposition invariance | — |
| `IDEA-0556` | `IDEA-0622` | renumbered | Static and runtime Embed non-interference and shared-channel breach detector | — |
| `IDEA-0557` | `IDEA-0623` | renumbered | Remix purity-delta re-certification and zero-trust-inheritance gate | — |
| `IDEA-0558` | `IDEA-0624` | renumbered | Level 3 (JournalPure) nondeterminism capture interceptor and periodic signed checkpoint memoization | — |
| `IDEA-0559` | `IDEA-0625` | renumbered | Purity, Wasmtime NaN-canonicalization, and Content-ID memoization benchmark suite | — |
| `IDEA-0560` | `IDEA-0626` | renumbered | Waiter-coalescing zero-loss group commit and streaming journal compaction | — |
| `IDEA-0561` | `IDEA-0627` | renumbered | Pooled Hub Wasmtime Engine (RuntimeProfile::PooledHubV1: PoolingAllocationConfig, memory_init_cow=true, turn-based hibernation) | — |
| `IDEA-0562` | `IDEA-0628` | renumbered | File-descriptor hygiene, lazy journal FD pooling, and RLIMIT_NOFILE startup guard | — |
| `IDEA-0563` | `IDEA-0629` | renumbered | Thundering-herd-proof namespace resolution: signed snapshots, jittered leases, negative LRU, and local petname immunity | — |
| `IDEA-0564` | `IDEA-0630` | renumbered | 4-shape world graduation/evacuation CLI (id world migrate/evacuate, WorldMoved) and hosted-worker POST /v1/import parity | — |
| `IDEA-0565` | `IDEA-0494` | merged into upstream row | Unified BLAKE3-indexed object-bucket blob offload (R2/B2/S3) with CDN and swarm provider interop | S3-compatible blob tier behind the content store |
| `IDEA-0566` | `IDEA-0631` | renumbered | Zero-install browser join bridge and honest offline-host queue UX for Shape 2 friend invites | — |
| `IDEA-0567` | `IDEA-0632` | renumbered | Guided key-backup onboarding, selective mobile blob sync, and tested key-loss recovery drills | — |
| `IDEA-0568` | `IDEA-0633` | renumbered | Five-year runnable archive guarantee: versioned ABI/UI compat shims, cold-tier offline replay, and standing reflection gate | — |
| `IDEA-0569` | `IDEA-0634` | renumbered | Unified cross-platform app test harness and capability-shortfall matrix runner | — |
| `IDEA-0570` | `IDEA-0635` | renumbered | Deterministic multiplayer network and storage simulator (id-netsim) | — |
| `IDEA-0571` | `IDEA-0636` | renumbered | Content-addressed bidirectional schema lens runtime for multi-version P2P coexistence | — |
| `IDEA-0572` | `IDEA-0637` | renumbered | Throttled background expand-contract migration runner for multi-TB hubs | — |
| `IDEA-0573` | `IDEA-0638` | renumbered | KERI pre-rotation key commitments and threshold-encrypted historical backup recovery | — |
| `IDEA-0574` | `IDEA-0639` | renumbered | Six-vector attenuatable and leasable QuotaCap capability tokens with DRF scheduling | — |
| `IDEA-0575` | `IDEA-0640` | renumbered | WCAG 2.2 AA lowering, UAX #9 BiDi isolation + Trojan-Source stripping, and UAX #29/#11 cell widths | — |
| `IDEA-0576` | `IDEA-0641` | renumbered | Decentralized localization bundles (l10n.bundle/1, Fluent FTL / MF2) as Track B overlays | — |
| `IDEA-0577` | `IDEA-0642` | renumbered | Declarative audio, music, spatial sound, and speech components in Ui.roc and id-render | — |
| `IDEA-0578` | `IDEA-0643` | renumbered | Chunked ABR streaming media manifests (media.manifest/1) over Bao-tree and CMAF/fMP4 | — |
| `IDEA-0579` | `IDEA-0644` | renumbered | Low-latency live audio and voice transport over QUIC Opus / Media over QUIC (MoQ) | — |
| `IDEA-0580` | `IDEA-0645` | renumbered | Four-layer zero-monopoly cross-namespace discovery fabric | — |
| `IDEA-0581` | `IDEA-0646` | renumbered | Capability-partitioned Tantivy, FTS5, and vector graph search with zero authority leakage | — |
| `IDEA-0582` | `IDEA-0647` | renumbered | Streaming IDBUNDLE/2 (CARv2-class) binary whole-world archive format with trailing BLAKE3 index and BagIt wrapper | — |
| `IDEA-0583` | `IDEA-0648` | renumbered | Multi-TB hub disaster recovery: store-specific PITR, live restore drills, and epoch-fenced failover | — |
| `IDEA-0584` | `IDEA-0649` | renumbered | Privacy-preserving OwnerReport v2 author observability with pre-flight shortfalls and PPM DAP | — |
| `IDEA-0585` | `IDEA-0650` | renumbered | Five-stage deprecation lifecycle with RFC 9745/8594 wire signals and static id world doctor lints | — |
