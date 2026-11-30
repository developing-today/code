# The merged priority list

This is the project's single ranked list of next work: **30 items in 7 tiers**
plus a **Live Critical / P0 Override** band, originally merged on 2026-11-23/24
(Census B) from Drew's seed list on the programme tracker
[#13905](https://github.com/developing-today/code/issues/13905) (closed
2026-11-26), the four programme investigations of 2026-11-23 (fleet #13272, Atlas
#13241, ID #13240, mcpx #13264), the ID-100 list, and the books' own roadmap
chapters, and **refreshed in Census B2 (`2026-11-30T11:28Z`)** against live
GitHub GraphQL state.

> **Census B2 Snapshot (`2026-11-30T11:28Z`):** **`744` open issues**
> (`2` `priority/critical`, `145` `priority/high` including `63` opened after
> 2026-11-23, `445` `priority/normal`, `152` `priority/low`), **`17` open PRs**,
> **`7,405` closed issues**, **`314` open→open native `blockedBy` edges**, and
> **`0` Tarjan SCC cycles**. All seven repository mdBooks are now built and
> deployed on GitHub Pages. Where the record has no timing, the census says so —
> no date in this chapter is invented.

**Ordering, stated once:** live P0 emergencies (`main-broken` and active
architecture cutover) override normal cadence immediately; below them,
execution substrate first (nothing else lands without a trustworthy queue,
build capacity and transport), then the physical substrate (the cluster every
heavy ambition assumes), then the data substrate (backups, ingest, storage
placement), then search intelligence, then the ID platform build-out, then the
gateway, PM and fork surfaces, then the record itself. Within a tier,
dependency order wins; ties break on leverage — how much other work the item
unblocks. [How priorities work](how-priorities-work.md) states the doctrine in
full.

**Types:** a _capability set_ is a capability set to reach; a _problem_ is a
problem to solve; a _milestone_ is a milestone; a _shift goal_ is a goal
that marks a shift. **Primary book** names the book whose high-level roadmap
chapter carries the item in full; every item appears under exactly one
primary book, and cross-linked items are repeated in the other books'
chapters as one-line pointers.

## Live Critical / P0 Emergencies (Tier 0 Override)

Census B (`2026-11-23/24`) predated two live `priority/critical` issues that
override normal tier sequencing as of Census B2 (`2026-11-30T11:28Z`):

| Issue | Priority | Live State (`11:28Z`) | Affected Tiers / Items | Summary & Unblocks |
|---|---|---|---|---|
| [#14866](https://github.com/developing-today/code/issues/14866) | `priority/critical` | OPEN (`status:in-review`, `app/fleet`, 12 sub-issues) | Tier 0 (Item 1), Tier 2 (Item 11), Tier 5 (Item 26) | **Cloudflare-first Workers + D1 emergency cutover.** Retires PM-Stack's earlier Workers no-go and shifts live queue, secrets, and PM surfaces onto Cloudflare Workers + D1 (`#14941`/`#14948` closed; `#14942`, `#14943`, `#14946`, `#14952`, `#17168` open). |
| [#16561](https://github.com/developing-today/code/issues/16561) | `priority/critical` | OPEN (`main-broken`, `status/in-progress`, `queue/claimed`, `app/mcpx`) | Tier 5 (Item 25) + repo-wide MCPX verification | **`main-broken` MCPX CI failure.** Restores green `main` on `pkgs/mcpx` (`#3016` closed `2026-11-30T07:31Z`; `#16797` closed `03:17Z`; e2e process leak and macOS supervisor grace timeout addressed in `PR-01`). |

**Post-Nov-23 `priority/high` & root-bottleneck signals (`2026-11-30T11:28Z`):**
63 of the 145 open `priority/high` issues were opened after Census B, notably
the `#14866` cutover chain (`#14942–#14946`, `#14952`, `#14987`, `#17168`),
PM-Stack execution & clearance items (`#14048`, `#14059`, `#14084`, `#14107`,
`#14134`, `#14166`, `#17145`), repo graph hygiene (`#14863`), R2 backup write
access (`#16050`, blocking `#15539` → `#15515`/`#15501–#15503`/`#16207`), the
multi-source secrets plane (`#17140–#17142`), and Atlas multi-client MCP
credentials (`#17146 → #8625`). Two top native-graph roots remain open —
`#9434` (`14` direct / `51` transitive dependents, PR `#13341` merged) and
`#8581` (`5` direct / `21` transitive, parked for owner decision) — while
former roots `#9443`, `#9491`, and `#9084` all closed on `2026-11-30`.

## Cross-program dependency graph (Census B2)

```mermaid
flowchart LR
    P0A["P0 #14866: Cloudflare-first Workers + D1"]
    P0B["P0 #16561: main-broken MCPX CI"]

    T0["Tier 0: Execution substrate (Items 1-3, Fleet)"]
    T1["Tier 1: Physical substrate (Items 4-6, Lab)"]
    T2["Tier 2: Data substrate (Items 7-11, Atlas & Backups)"]
    T3["Tier 3: Search intelligence (Items 12-15, Atlas & ID)"]
    T4["Tier 4: ID platform build-out (Items 16-24, ID & Lab)"]
    T5["Tier 5: Gateway, PM & Forks (Items 25-28)"]
    T6["Tier 6: The record itself (Items 29-30, Books & Audits)"]

    P0A --> T0
    P0A --> T2
    P0A --> T5
    P0B --> T5

    T0 --> T1
    T0 --> T2
    T1 --> T2
    T1 --> T4
    T2 --> T3
    T3 --> T4
    T4 --> T5
    T5 --> T6
```

## Tier 0 — Execution substrate (fleet)

### 1. Fleet queue, claim and placement correctness

- **Type:** problem · **Primary book:** [Fleet](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html) ([issue map](https://developing-today.github.io/code/fleet/operations/program-issue-map.html))
- The queue broker, claim and renewal fencing, packet repair and placement
  must be provably correct — every other programme's work is dispatched
  through them.
- **Status (`2026-11-30T11:28Z`):** in flight, substantially landed on the
  original broker line and now actively pivoting under critical emergency
  [#14866](https://github.com/developing-today/code/issues/14866) (Cloudflare
  Workers + D1 queue cutover). The repair verb shipped (PR #13218) with a
  production drain of 37 repairs on broker generation 6; `#13091`, `#13146`,
  `#13191`, `#12236` (closed 2026-11-29), and `#4986` (closed 2026-11-30) are
  all closed. Active execution now tracks D1 hosted queue cutover (`#14942`,
  `#14943`, `#14946`, `#14952`) and the D1 50 MB list-bounding follow-on
  (`#17168`).
- **Rationale:** the dependency root of the whole project — a queue that
  double-serves or loses packets silently corrupts every other item's
  evidence. Open trackers: `#13272`, `#14866`, `#14942`, `#17168`. Closed
  Census B trackers: `#13091`, `#13146`, `#13191`, `#4986`, `#12236`.

### 2. Containerised build and compile systems — in the cluster and in Actions

- **Type:** capability set · **Primary book:** [Fleet](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- Builds run in containers under a central coordinator — atomic slots, a
  true load view, global budgets — plus live short-lived exec sessions
  inside Actions runners, so no build depends on one laptop.
- **Status (`2026-11-30T11:28Z`):** designed and in flight. The compile
  coordinator (`#13765`) remains open; actions-exec (`#13774`) closed on
  2026-11-26. Sister-repo build placement tracking includes
  `dezren39/fleet#127`. The in-cluster half is not started — it waits on
  item 6.
- **Rationale:** build capacity is the second bottleneck after the queue;
  the Actions half proceeds now, the cluster half sequences behind the
  cluster itself. Open tracker: `#13765` (plus `dezren39/fleet#127`); closed:
  `#13774`.

### 3. Transport and P2P auth — one honest transport for agents and ID alike

- **Type:** shift goal · **Primary book:** [Fleet](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- Host selection without Tailscale, Iroh for non-Muse, a generic pool
  primitive, and capability auth over P2P transport (p2panda-first, honestly
  compared) — replacing today's accreted per-surface transports.
- **Status (`2026-11-30T11:28Z`):** designed and partially landed. `#13752`
  remains open; `#13779` closed on 2026-11-27. Laptop-agent transport
  fallback is partially landed, and the multi-transport programme is now
  explicitly tracked under `#13926` (epic) and `#13929` (transport adapter
  contract).
- **Long-term direction (Drew, recorded 2026-11-23):** multi-transport
  reach — the P2P/ID/fleet stack reachable over many alternate transports
  (Veilid-style relays, Tor, email, MQTT, MCP, IRC, chat bots,
  Gopher/Gemini, physical media), each adapter declaring its level (read,
  bidirectional, write, sync-equivalent), with asymmetric send and receive
  paths first-class. Tracked in `#13926` and `#13929` alongside `#13752`; it
  rides this item's line and is not a separate item.
- **Rationale:** every dynamic-server, federation and remote-exec ambition
  below assumes this answer; settling it early prevents three programmes
  building three transports. Open trackers: `#13752`, `#13926`, `#13929`;
  closed: `#13779`.

## Tier 1 — Physical substrate (lab)

### 4. Switches integrated and racked

- **Type:** milestone · **Primary book:** [Lab Book](https://developing-today.github.io/code/lab/roadmap/high-level-roadmap.html) ([issue map](https://developing-today.github.io/code/lab/roadmap/issue-map.html))
- The dedicated switches from the repo's switching research are installed,
  racked and integrated, so the basement machines share a real fabric
  instead of ad-hoc links.
- **Status (`2026-11-30T11:28Z`):** not started (planned). At Census B this
  item had no owning issue — `#13905` (closed 2026-11-26) was its first
  tracker before the programme filed
  [#13920 — Lab: switches — complete the inventory, then integrate and
  rack](https://github.com/developing-today/code/issues/13920) on 2026-11-23.
  The inventory gap stays: `doc/inventory/routing-and-switching.md` and
  `doc/hardware/` enrich 21 devices with make and model but still lack
  location and state per device (`#13920` slice 1). **Graph warning:** live
  native GitHub edges currently invert the physical build order
  (`#6073 → #6067 → #6068` and `#6077 ← #6073/#6074/#6075`) — do not wire
  reverse edges before flipping the inverted edges cleanly (tracked in Lab
  Book `roadmap/issue-map.html` and Playbook `P1.1`).
- **Rationale:** first physical dependency — racking and networking precede
  servers presenting (item 5) and the cluster boot (item 6). Open tracker:
  `#13920`; closed programme tracker: `#13905`.

### 5. All servers online, auto-connecting and presenting to the cluster on boot

- **Type:** capability set · **Primary book:** [Lab Book](https://developing-today.github.io/code/lab/roadmap/high-level-roadmap.html) ([issue map](https://developing-today.github.io/code/lab/roadmap/issue-map.html))
- Every server powers on, joins the network and presents itself to the
  cluster declaratively — no hand-built machine that just exists forever.
- **Status (`2026-11-30T11:28Z`):** not started. No operating system is
  installed on any basement machine (deliberate); every CPU boots and all RAM
  works, nothing load-tested; basement power capacity (`#1104`, `#1105`) is a
  named blocker; the build target is the 3–5 best, most identical machines
  first. `#1084` is closed; the mini-PC interconnect slice `#6077` is open.
- **Rationale:** the cluster (item 6) is defined over machines that present
  themselves. Open trackers: `#1086`, `#10697`, `#6077` (`#1084` closed).

### 6. Talos cluster booted live, accepting data on Cozystack

- **Type:** milestone · **Primary book:** [Lab Book](https://developing-today.github.io/code/lab/roadmap/high-level-roadmap.html) ([issue map](https://developing-today.github.io/code/lab/roadmap/issue-map.html))
- A Talos Linux cluster bootstrapped declaratively with TALM, running
  Cozystack with Postgres (CloudNativePG), RustFS, NATS and FluxCD, storage
  replicated with DRBD and LINSTOR — live and accepting data. Hard rule of
  record: no HashiCorp tooling.
- **Status (`2026-11-30T11:28Z`):** designed, not started. Design and
  per-node disk configuration exist (`infra/cluster/`; `#1812` closed
  2026-11-03 via PR `#5052`); nothing is running. The v1.9-era test cluster
  was torn down (confirmed by Drew 2026-10-26) — a recorded reset. Phase 2
  cluster networking (`#14017`) is open and blocked on `#1086`.
- **Rationale:** the physical keystone — in-cluster builds (item 2),
  self-hosted ID servers (item 17) and the local leg of the backup mesh
  (item 7) all presume it. Open trackers: `#1086`, `#1817`, `#10697`,
  `#14017`; closed: `#1812`.

## Tier 2 — Data substrate (backups, ingest, storage placement)

### 7. Backups and storage automated, minimal duplication, one coherent complete backup set

- **Type:** problem · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html) ([issue map](https://developing-today.github.io/code/atlas/design/roadmap-and-issue-map.html))
- Replace per-system backup timers and overlapping copies with one automated
  mesh: every store backed up, deduplicated by content, restorable as one
  coherent set.
- **Status (`2026-11-30T11:28Z`):** partially done, mesh in flight. What
  exists is the laptop's daily `atlas-backup` timer into the shared R2 bucket
  `supabase-backups`. The cross-system mesh (`#9093`) has active class-A
  execution slices (`#14247` → `#14250` → `#14251`), while hosted GitHub/R2
  backup publishing is blocked on external R2 write-access gate `#16050`
  (blocking `#15539` → `#15515`/`#15501–#15503`/`#16207`). Drew's rule of
  2026-10-31 stands over the estate: keep all data, clean only byte-identical
  duplicates, keep backups (`#3125`).
- **Rationale:** safety precedes scale — ingest automation (item 8) and
  storage migration (item 11) both mutate the corpus and should not run
  ahead of a coherent restore story. Open trackers: `#9093`, `#3125`,
  `#14247`, `#14250`, `#14251`, `#16050`.

### 8. Atlas ingestion fully automated

- **Type:** capability set · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Continuous ingestion — event hooks where the source supports them,
  scheduled sweeps otherwise, delta-only where possible — replacing manual,
  script-driven imports, with a recount procedure so corpus counts never
  freeze silently again.
- **Status (`2026-11-30T11:28Z`):** designed, acceptance unmet — still the
  single biggest ingest gap in Atlas. Today all ingestion is manual;
  canonical counts remain frozen at the 2026-10-31 publish (18,325 sessions,
  122,124 messages, 107,639 chunks). The staging tier's aggregator, embedder
  and session-close hook are not built. Two Census B trackers have since
  closed (`#6028` on 2026-11-14; `#7969` on 2026-11-30).
- **Rationale:** everything in Tier 3 is only as fresh as this pipeline; it
  outranks coverage expansion (item 9) because automating the pipe precedes
  widening what flows through it. Open trackers: `#9097`, `#6018`, `#5670`;
  closed: `#7969`, `#6028`.

### 9. All repos and all ID objects into Atlas ingestion — full source coverage

- **Type:** capability set · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Every source on Drew's list actually flowing: Turso queue and PM data; all
  GitHub issues, PRs, commits and files for all in-scope organisations; all
  Muse conversations and data; all OpenCode sessions (with the
  thinking-traces investigation answered); all ID objects; plus the
  sources-inventory pass that hunts for missed sources.
- **Status (`2026-11-30T11:28Z`):** in flight, advancing. Ingested on record:
  AI conversation sessions, the ChatGPT export and the sandbox-agents corpus
  (interned into the content-addressed store 2026-11-23). Three Census B
  connector/coverage trackers closed (`#8622` 2026-11-24, `#8626` 2026-11-25,
  `#8623` 2026-11-26); ID objects and the queue/PM corpora still lack a live
  connector.
- **Rationale:** coverage is the multiplier on items 8, 12 and 13, sequenced
  after automation so new sources land in a pipeline. Open trackers: `#9097`,
  `#6025`, `#6024`, `#6052`; closed: `#8622`, `#8626`, `#8623`.

### 10. Atlas provenance complete — CAS, occurrences, catalog and shards

- **Type:** milestone · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Finish the provenance-first rebuild (`#3125` phases 3–4): the historical
  chunk-occurrence backfill (about 127K occurrences dropped at first ingest;
  6,344 sessions owning zero chunks), the catalog database, the
  collection-by-month shard layout, and resolve/fetch-span as MCP tools.
- **Status (`2026-11-30T11:28Z`):** in flight. Phase 1 and phase 2 slices
  landed (12,092 files interned into the content-addressed store with verify
  proof on 2026-11-23), and cold-shard compaction (`#8231`) closed on
  2026-11-30T10:54Z via PR `#17160`. Phases 3–4 remain open under `#3125`.
- **Rationale:** provenance is the trust layer under deduplication, deletion
  propagation and the ID-graph publication (item 12). Open tracker: `#3125`
  (`#8231` closed 2026-11-30).

### 11. Storage placement settled — Turso-to-D1 programme and Atlas D1 hot cache

- **Type:** shift goal · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Decide and execute where each store lives (Turso, Cloudflare D1, R2, or
  local) on measured economics, and land the per-tenant D1 hot cache in
  front of Turso for the multi-tenant serving shape.
- **Status (`2026-11-30T11:28Z`):** in flight and accelerated by critical
  emergency [#14866](https://github.com/developing-today/code/issues/14866)
  (Cloudflare-first Workers + D1 cutover). The audit (`#13844`, still open
  for programme tracking) merged via PR `#13845` against the live-verified
  50-database estate. Hot-cache schema (`#13100`), invalidation (`#13106`,
  closed 2026-11-23), freshness (`#13101`, closed 2026-11-24), and admission
  (`#13103`, closed 2026-11-24) are all closed; the read path (`#13105`)
  remains open. Related cutover inventory/migration work tracks under
  `#17050` and `#17051` (`#17049` closed 2026-11-30).
- **Rationale:** placement is a near one-way-door decision that items 12,
  17 and 25 build on, and `#14866` makes executing it cleanly urgent. Open
  trackers: `#14866`, `#13844`, `#13105`, `#17050`, `#17051`; closed:
  `#13100`, `#13101`, `#13103`, `#13106`, `#17049`.

## Tier 3 — Search intelligence (Atlas and ID)

### 12. Atlas↔ID integration — search runs across the core system

- **Type:** shift goal · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- End the split where ID has no live query path into Atlas: Atlas objects
  and provenance become ID-graph objects, ID content is vectorised into
  Atlas, and one retrieval core serves CLI, REST, MCP and ID.
- **Status (`2026-11-30T11:28Z`):** designed, implementation not started. The
  shared ground in code today is still the content-hash v1 test vectors.
  Drew's "Atlas baked into ID" framing is recorded as a direction to explore,
  not a decision of record; the recorded design decisions `#6062`, `#11182`,
  and `#11186` are closed, while `#9109` and `#5755` remain open.
- **Rationale:** the highest-leverage shift in the census — it converts two
  half-systems into one core, and items 13 and 15 both presume it. Open
  trackers: `#9109`, `#5755`; closed: `#6062`, `#11182`, `#11186`.

### 13. Rerank and recommender systems in Atlas

- **Type:** capability set · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- A learned reranking stage in the serving path, gated on the golden set,
  and a recommender built from real retrieval behaviour — session
  co-occurrence neighbours, feedback signals, recommendation objects with
  per-class retention.
- **Status (`2026-11-30T11:28Z`):** designed; serving does not exist.
  Production fusion is reciprocal-rank fusion over full-text and vector
  branches only; no learned reranker exists in the serving path; feedback is
  captured (`atlas-feedback/v1`) with no ranking consumer; recommendation
  generation does not exist. **Census B2 tracker reconciliation:** both
  Census B trackers closed on 2026-11-23 (`#8627` golden-set gate and
  `#10158` snapshot-paging state machine via PR `#12873`). Active open
  Atlas retrieval/feedback follow-on work is tracked on
  [#10173](https://github.com/developing-today/code/issues/10173) (open,
  unblocked after `#9084` closed `2026-11-30T05:13Z`), which blocks
  [#10189](https://github.com/developing-today/code/issues/10189) (open,
  `status/blocked`).
- **Rationale:** deliberately after items 8–10 — a reranker evaluated on a
  frozen, provenance-poor corpus would bake in today's gaps. Open trackers:
  `#10173` → `#10189`; closed: `#8627`, `#10158`.

### 14. Atlas as a multi-client search service — the product decision and its build

- **Type:** milestone · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Answer the open product question — Atlas as a multi-client service
  (OpenChamber and fork sessions, ID, agents as first-class consumers) or
  Drew's personal CLI — and build the service shape the answer implies,
  with per-agent identity instead of today's shared hosted identity.
- **Status (`2026-11-30T11:28Z`):** in flight. A service shape exists de
  facto (the fleet search service, the Worker, and the mcpx `atlas` server
  are all live). `#12900` closed on 2026-11-26 (superseded by `#5350`),
  `#6805` closed on 2026-11-24, and `#16880` closed on 2026-11-30T06:02Z.
  Per-caller MCP identity (`#8625`) is actively blocked by
  [#17146](https://github.com/developing-today/code/issues/17146) (open,
  `priority/high`, multi-client MCP credentials).
- **Rationale:** the decision and per-caller credentials gate real investment
  in identity, caching and ceilings; it sits after item 12 because
  ID-as-consumer is the strongest evidence for the multi-client answer. Open
  trackers: `#5350`, `#17146` → `#8625`; closed: `#12900`, `#6805`, `#16880`.

### 15. ID apps on one graph — URIs, transclusion, typed links, graph display

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html) ([issue map](https://developing-today.github.io/code/id/research/current-issue-map.html))
- The ID graph programme: apps (notes, boards, worlds) sharing one graph
  with stable URIs, transclusion, typed links, sneakernet bundles and a
  graph display.
- **Status (`2026-11-30T11:28Z`):** designed and partially in flight under
  the unifying epic `#13880`. Seven Census B trackers have closed: `#10237`,
  `#10252`, `#10269`, `#2056` (closed 2026-11-26), `#9129`, `#5525`, and
  `#3790`.
- **Rationale:** first ID-platform item because it is the user-visible
  surface the store, hosting and federation work exists to serve — its
  requirements should steer them. Open tracker: `#13880`; closed: `#10237`,
  `#10252`, `#10269`, `#2056`, `#9129`, `#5525`, `#3790`.

## Tier 4 — ID platform build-out

### 16. ID store abstraction — one interface over redb, Turso, D1 and IndexedDB

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- One store interface with pluggable backends and a shared conformance
  suite, so an ID object behaves identically on a local redb, a Turso or D1
  hosted store, or a browser IndexedDB.
- **Status (`2026-11-30T11:28Z`):** in flight. Six Census B trackers are now
  closed (`#10191` via PR `#13194`, `#9082` adopting the IndexedDB
  request-batch profile, `#9110` on 2026-11-25, `#5805`, `#5814`, `#5681`).
  Production store-abstraction wiring remains open under `#10192`, which is
  the sole remaining open blocker of `#10267` (all 26 stale closed blockers on
  `#10267` were pruned live by `11:28Z`).
- **Rationale:** every dynamic-hosting and offline item below is written
  against this interface — the ID tier's dependency root. Open tracker:
  `#10192` (blocking `#10267`); closed: `#10191`, `#9082`, `#9110`, `#5805`,
  `#5814`, `#5681`.

### 17. Tunnels to spin up ID servers dynamically — hosted worlds and hosted editions

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- Spin up an ID server on demand — through a tunnel, against a local store,
  a Turso store, or Cloudflare R2/D1 — with the same behaviour hosted or
  local, plus the Cloudflare hosted edition (per-user Durable Objects,
  SSO-to-ID binding, the signed-object bridge, export and import). The
  principle of record: local-first always; the hosted instance is the
  public backstop, never a requirement.
- **Status (`2026-11-30T11:28Z`):** in flight, with earlier head-of-chain
  blocks cleared. `#10693` (closed 2026-11-25), `#10698` (closed 2026-11-26),
  `#13036`, `#3818`, `#2852`, and `#3810` (export/import PRs `#13201`,
  `#13212`) are all closed. `#10697`, `#9078`, and `#6276` (now unblocked)
  remain open.
- **Rationale:** the seed that turns ID from a binary into a platform; it
  depends on items 3, 6 and 16. Open trackers: `#10697`, `#9078`, `#6276`;
  closed: `#10693`, `#10698`, `#13036`, `#3818`, `#2852`, `#3810`.

### 18. Discovery, registry and federation at scale

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- Worlds findable and joinable across servers: publish-to-pkarr
  announcements, a discovery resolver (invite link, pkarr, registries, in
  that order), a public registry endpoint, and federation with boundary
  gates, jurisdiction routing and delete propagation.
- **Status (`2026-11-30T11:28Z`):** designed and advancing. Both previously
  blocked head slices `#10706` and `#10708` closed on 2026-11-25, alongside
  `#6289` (closed 2026-11-28), `#8281`, and `#7787`. Open work continues on
  `#6277`, `#10712`, and `#2091`.
- **Rationale:** federation before scale (item 19) — little value hardening
  a single-server world while joining across servers is still incomplete.
  Open trackers: `#6277`, `#10712`, `#2091`; closed: `#10706`, `#10708`,
  `#6289`, `#8281`, `#7787`.

### 19. ID scale and performance hardening — measured limits at 10× and 100×

- **Type:** problem · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- A generator and harness producing worlds at 10× and 100× current sizes,
  measuring join time, replay, frame cost and memory, ending in a measured
  limits table — with Drew's doctrine as the bar: a multiplier is proven by
  benchmark, never asserted.
- **Status (`2026-11-30T11:28Z`):** in flight, measurement series nearly
  complete. Five slices are now closed: the 10× generator (`#13083`, 11,001
  worlds, 200,000 events in 35.7 s), join-time benches (`#13084`, PR `#13424`),
  flat frame cost to 1,000,000 events (`#13085`), memory profile (`#13086`),
  and `#13087` (closed 2026-11-26). `#13088`, `#6281`, `#6304`, and `#5685`
  remain open. The codified wall stands: `WorldLimits` caps participants at
  256 against tier targets of 320 at 10× and 3,200 at 100×.
- **Rationale:** measurement before optimisation, and before currency and
  federation load arrives. Open trackers: `#13088`, `#6281`, `#6304`, `#5685`;
  closed: `#13083–#13087`.

### 20. Production currencies v1, then the scaling path

- **Type:** milestone · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- Ship production currencies v1 (graph-to-ledger reconciliation, the grant
  service, RateAuthorisation), then the designed scaling path: Redis, then
  multi-Turso, then TigerBeetle.
- **Status (`2026-11-30T11:28Z`):** in flight, the v1 remainder parked
  (task 21343). Scaling is design-only, sequenced behind v1 by standing triage
  verdicts — a recorded reprioritisation: v1 first. `#2320`, `#2290`, and
  `#5676` are closed; `#10070`, `#2294`, and `#2292` remain open.
- **Rationale:** correctness for money outranks breadth, and v1 is close
  and parked, so finishing it is cheap. Open trackers: `#10070`, `#2294`,
  `#2292`; closed: `#2320`, `#2290`, `#5676`.

### 21. IndexedDB local caching in web apps

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- Browser ID clients cache and work against a local IndexedDB store behind
  the same store interface (item 16), with conformance proven in a real
  browser engine.
- **Status (`2026-11-30T11:28Z`):** prototype and adoption complete;
  production wiring open. **Census B2 tracker reconciliation:** all four
  Census B trackers closed — prototype `#10213` (PR `#13219`, headless
  Chromium conformance: per-batch whole-database atomic scope, ~10.7 GB
  quota, `persisted: false`), conformance fixtures `#10191`, adoption
  decision `#9082` (2026-11-23), and `#6377` (2026-11-24). Production wiring
  and end-to-end browser-offline verification are tracked on active open
  issues [#10192](https://github.com/developing-today/code/issues/10192)
  (ID store abstraction) and
  [#17070](https://github.com/developing-today/code/issues/17070) (offline
  web app follow-on).
- **Rationale:** the prototype de-risked the seed; it is the prerequisite
  half of the offline seed (item 23). Open trackers: `#10192`, `#17070`;
  closed: `#10213`, `#9082`, `#10191`, `#6377`.

### 22. Dynamic Android platform — many apps, push, touch, GPS, driver scope

- **Type:** shift goal · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- One dynamic Android platform hosting many ID apps, with push
  notifications, touchscreen, GPS and driver scope exposed to the hosted
  apps — and the same shape for the Bevy native shell and the web app: one
  shell contract, many surfaces.
- **Status (`2026-11-30T11:28Z`):** in flight, advancing. Six Census B
  trackers are closed (`#13403` Android v1 slice 1 via PR `#13445`, `#5781`
  Bevy design adoption, `#10931` on 2026-11-26, `#10930` on 2026-11-27,
  `#12817`, `#12657`); rich presentation surfaces step 2a landed (PR
  `#13214`). Open work continues on `#1831`, `#7938`, `#6297`, and `#1071`.
- **Rationale:** the shell programme is where ID becomes tangible on the
  devices Drew carries; it follows the store and hosting items because
  every shell is a client of them. Open trackers: `#1831`, `#7938`, `#6297`,
  `#1071`; closed: `#13403`, `#5781`, `#10930`, `#10931`, `#12817`, `#12657`.

### 23. Service-worker offline and local-first web apps

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- Web apps that keep working offline: a service-worker shell plus the
  IndexedDB cache (item 21), syncing when the network returns — the web
  expression of ID's local-first principle.
- **Status (`2026-11-30T11:28Z`):** in flight, initial slices landed. The
  design and first slice (`#13918`, filed 2026-11-23 under `#13240`) closed
  on 2026-11-25, and its follow-on `#14774` closed on `2026-11-30T06:32Z`.
  Remaining end-to-end offline work is tracked under open issue
  [#17070](https://github.com/developing-today/code/issues/17070) and ID
  programme tracker `#13240`.
- **Rationale:** last in the ID tier by dependency (it composes items 16,
  17 and 21), not by value. Open trackers: `#13240`, `#17070`; closed:
  `#13918`, `#14774`.

### 24. ESP32 hardware platform line — ID on microcontrollers

- **Type:** capability set · **Primary book:** [Lab Book](https://developing-today.github.io/code/lab/roadmap/high-level-roadmap.html)
- ESP32-family boards as an ID hardware shell — sensors and LoRa connected
  to the ID project — a lab chapter today, its own line long-term.
- **Status (`2026-11-30T11:28Z`):** designed; a side line. The hardware
  census records it as a side project of a side project for now — noted, not
  scheduled. Per-device verification lives in the sibling
  `developing-today/hardware-doc` repository. Open tracker: `#5783`.
- **Rationale:** genuinely long-term — it inherits the shell contract (item
  22) and the lab's physical readiness (items 4–6), and blocks nothing.

## Tier 5 — Gateway, PM and forks surfaces

### 25. mcpx completion — supervisor, session resume, config tail, embedding surface

- **Type:** problem · **Primary book:** [mcpx](https://developing-today.github.io/code/program/high-level-roadmap.html) ([issue map](https://developing-today.github.io/code/program/issue-map.html))
- Finish the MCP gateway: restore green `main` CI, burn down remaining
  gateway/embedding surfaces (Go API, C ABI, WASM, mcpx as its own upstream),
  and complete remote OAuth follow-on work.
- **Status (`2026-11-30T11:28Z`):** **P0 override active on
  [#16561](https://github.com/developing-today/code/issues/16561)
  (`priority/critical`, `main-broken` mcpx CI)** (`#3016` closed `07:31Z`;
  `#16797` closed `03:17Z`). On the core completion milestones, major Census
  B trackers have closed: supervisor (`#1384`, closed 2026-11-30), supervised
  stdio (`#9963`, closed 2026-11-30), session resume (`#1414`, closed
  2026-11-25), the held settings exemptions (`#8473` closed 2026-11-23;
  `#8472` closed 2026-11-26), and `#1940`. OAuth for remote servers
  (`#1950`) remains **OPEN** for follow-on completion alongside `#13264`,
  `#1900`, and `#1877`.
- **Rationale:** mcpx is the tool gateway every agent uses daily, so restoring
  green `main` (`#16561`) overrides normal Tier 5 cadence; expansion items
  remain in Tier 5 because Tiers 0–4 are mcpx's dependencies, not its
  dependents. Open trackers: `#16561`, `#13264`, `#1950`, `#1900`, `#1877`;
  closed: `#1384`, `#9963`, `#1414`, `#8472`, `#8473`, `#1940`.

### 26. PM stack completion — backlog as derived state, hosted PM, push end-to-end

- **Type:** capability set · **Primary book:** [PM book](https://developing-today.github.io/code/pm/development/high-level-roadmap.html) ([issue map](https://developing-today.github.io/code/pm/development/issue-map.html))
- The PM stack finishes its own roadmap: Cloudflare-first Workers + D1
  cutover, backlog state derived from database plus GitHub with markdown as a
  view, the hosted-editions PM service, and the push path (aggregator, Web
  Push, phone, answer) deployed end-to-end.
- **Status (`2026-11-30T11:28Z`):** in flight and reshaped by critical
  emergency [#14866](https://github.com/developing-today/code/issues/14866),
  which retires the old Workers no-go. The PM book itself shipped (`#13900`
  closed 2026-11-24; live at `/code/pm/`), and decision sets v2 (`#9335`)
  closed on 2026-11-24. Backlog derivation (`#5007`) remains correctly gated
  on phase ordering. Active high-priority PM-Stack tracks include `#14048`,
  `#14059`, `#14084`, and `#14107`. Hierarchy note: `#1184` remains at
  GitHub's hard `100/100` sub-issue cap (`5` open / `95` closed), blocking
  sub-issue attachment under `#9060` until closed children are detached.
- **Rationale:** PM coordinates Tiers 0–4 rather than blocking them, while
  `#14866` elevates the Workers + D1 platform cutover to P0. Open trackers:
  `#14866`, `#5007`, `#13504`, `#9060`, `#9078`, `#14048`, `#14059`,
  `#14084`, `#14107`, `#1184`; closed: `#13900`, `#9335`.

### 27. OpenCode and OpenChamber forks programme — one shared routing implementation

- **Type:** problem · **Primary book:** [PM book](https://developing-today.github.io/code/pm/development/high-level-roadmap.html) ([dependency map](https://developing-today.github.io/code/pm/opencode-openchamber/dependency-map.html))
- Converge the forks' duplicated machinery — AUDIT-7 Lane 7's top
  convergence candidate, with quota and routing fixes recurring in both
  forks (249 and 201 titles) — and finish the OpenCode 2 configuration and
  plugin migration.
- **Status (`2026-11-30T11:28Z`):** in flight. `#3286` closed on 2026-11-25
  and `#13900` closed on 2026-11-24; `#730`, `#1858`, `#2841`, `#13874`, and
  `#1334` remain open. Live sister-repo open counts at `11:28Z`:
  `developing-today-forks/opencode` has `19` open issues (with native edge
  `#2290 ← #2875`), and `developing-today-forks/openchamber` has `10` open
  issues (including `#2802`).
- **Rationale:** real leverage (one implementation instead of two fix
  streams), but no other census item is blocked on it. Open trackers: `#730`,
  `#1858`, `#2841`, `#13874`, `#1334`; closed: `#13900`, `#3286`. Detail:
  [The OpenCode and OpenChamber forks](../systems/forks.md).

### 28. Fleet secrets, CA and quota plane — the trust and capacity layer

- **Type:** capability set · **Primary book:** [Fleet](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- The fleet CA and credentials design completed, the secrets broker hardened
  (no silent eviction on partial refresh, multi-source secrets plane), and
  the quota plane's staged acceptance (observation history, single-pool
  trial, recurring activation) finished.
- **Status (`2026-11-30T11:28Z`):** in flight, **hard date elapsed**. The
  seven-day observation interval (`2026-11-23T02:30Z` → **`2026-11-30 at
  02:30:06.420 UTC`**) **has now elapsed** (~9 hours before Census B2) and
  awaits weekly-review execution on `#13591` alongside `#12694` and `#9155`.
  `#5504` and `#13081` closed on 2026-11-24. On the secrets plane, dual-write
  `put` (`#17143`) closed on `2026-11-30T11:20Z` (PR `#17167`), while design
  `#13948` and multi-source/1Password/Cloudflare tiers `#17140–#17142` are
  open.
- **Rationale:** placed late deliberately — the quota doctrine (burn to
  100 percent at reset; a failed read never idles a pool) means today's
  manual stewardship works; this item makes it systematic. Open trackers:
  `#13591`, `#9155`, `#12694`, `#13948`, `#17140–#17142`; closed: `#5504`,
  `#13081`, `#17143`.

## Tier 6 — The record itself

### 29. Design-register burn-down — AUDIT-7 lanes 5 and 6

- **Type:** problem · **Primary book:** [PM book](https://developing-today.github.io/code/pm/development/high-level-roadmap.html)
- Close the design gap the audit measured: 312 issues demanding design, of
  which 111 had a design missing or very simple and 121 more deficient or
  partial — designed as families where the audit flagged convergence (the
  Supabase-to-Turso family, the Atlas/ID hosted cluster, and `#9085` before
  `#9081`).
- **Status (`2026-11-30T11:28Z`):** in flight, substantial burn-down landed.
  Nine cited trackers are now closed: `#13900`, `#9085`, `#9081`, `#9478`,
  `#9479`, `#9443` (closed `2026-11-30T09:12Z`), `#9481`, `#9484`, and
  `#13873`. Open tracking continues on `#9444`, `#13871`, and `#8986`.
- **Rationale:** designs gate implementation everywhere, but the audit
  already sequenced this work into packets; the merged list keeps it
  visible as one item rather than re-ranking its interior. Open trackers:
  `#9444`, `#13871`, `#8986`; closed: `#13900`, `#9085`, `#9081`, `#9478`,
  `#9479`, `#9443`, `#9481`, `#9484`, `#13873`.

### 30. The books and Spaces themselves — Code Book programme completion

- **Type:** milestone · **Primary book:** [PM book](https://developing-today.github.io/code/pm/development/high-level-roadmap.html) ([issue map](https://developing-today.github.io/code/pm/development/issue-map.html))
- This programme's own deliverables: all seven repository mdBooks (mcpx,
  Fleet, Atlas, ID, Code Book, Lab Book, PM book), per-book high-level
  roadmaps and canonical issue maps, the Code Space and the Lab Space, and
  the AliExpress hardware-inventory issue (`#13910`).
- **Status (`2026-11-30T11:28Z`):** **all 7 mdBooks are built and deployed**
  on GitHub Pages (`#13900` closed 2026-11-24; `#13905` closed 2026-11-26;
  `#13918` closed 2026-11-25), including the new
  [Lab issue map](https://developing-today.github.io/code/lab/roadmap/issue-map.html)
  and [PM high-level roadmap](https://developing-today.github.io/code/pm/development/high-level-roadmap.html).
  Remaining open items are ongoing programme sync (`#13240`, `#13920`) and
  the AliExpress hardware inventory (`#13910`), which awaits Drew's access
  step (no login attempted by the programme).
- **Rationale:** last by construction — the record describes the work; it
  does not precede it. Its per-book sections are nevertheless the delivery
  vehicle for this whole list. Open trackers: `#13240`, `#13920`, `#13910`;
  closed: `#13900`, `#13905`, `#13918`.

## Census gaps carried forward

Census B closed with gaps it refused to paper over; Census B2
(`2026-11-30T11:28Z`) records their current resolution:

1. **Item 23 (service-worker offline):** `#13918` (filed 2026-11-23) closed
   on 2026-11-25 and follow-on `#14774` closed on `2026-11-30T06:32Z`; open
   end-to-end work is now tracked on `#17070` under `#13240`.
2. **Item 4 (switches):** `#13920` remains the owning issue; the physical
   location/state inventory gap stays open on `#13920` slice 1, and the live
   native graph inversion (`#6073 ↔ #6067/#6068`) must be flipped before
   reverse edges are wired.
3. **Item 18 (discovery blockers):** `#10706` and `#10708` both closed on
   2026-11-25; open federation work continues under `#6277`, `#10712`, and
   `#2091`.
4. **Book roadmap paths:** all 7 books now publish their high-level roadmaps
   and canonical issue maps under their per-book subpaths (`/code/`,
   `/code/fleet/`, `/code/atlas/`, `/code/id/`, `/code/code/`, `/code/lab/`,
   `/code/pm/`). mcpx deploys at the site root `/code/` (with roadmap and
   issue map under `/code/program/`, not under a separate `mcpx` subpath).
5. **Platform flag holds:** all five Census B holds (`#13106`, `#13084`,
   `#13036`, the `#10237 → #10252 → #10269` chain, and the mcpx exemption
   issues `#8472`/`#8473`) have since closed.
6. **Non-book / cross-cutting visibility:** Census B only tracked items
   assigned to per-system books; Census B2 closes that blind spot directly in
   the appendix below.

## Appendix: Open Cross-Cutting / Non-Book Issues (`109` Live Open as of `2026-11-30T11:28Z`, Reconciling R1's `113` Figure)

Every open issue in `developing-today/code` outside the 7 per-system book
scopes (and Bedside & Away) is accounted for here so the Code Book maintains
100% repo-wide open-issue visibility.

**Reconciliation against R1 (`2026-11-30T03:17Z`):** R1 recorded **`113`**
non-book / cross-cutting open issues. By Census B2 (`2026-11-30T11:28Z`):
- **−7 closed** (`#12357`, `#12358`, `#14295`, `#8872`, `#8043`, `#16606`,
  `#15492`) → `106` surviving.
- **+3 newly opened** cross-cutting Secrets Plane issues (`#17140`, `#17141`,
  `#17142`, Category 7 alongside `#13948`) → **`109` live open cross-cutting
  issues**. *(The other 7 post-`03:17Z` open issues belong to per-system
  books: `#17070` ID, `#17146` Atlas, `#17168` Fleet, and
  `#17077`/`#17079`/`#17145`/`#17163` PM-Stack.)*

### 1. GitHub Org, Rulesets, Backup Publisher & Dynamic Compute (29 open)

| Issue | Priority | Status / Queue | Native Blocking State | Title |
|---|---|---|---|---|
| `#1480` | `priority/normal` | `queue/blocked`, `status/blocked` | — | feat(orchestrator): GitHub intake triage — every new issue + issue comment assessed, labeled, horizon-set, answered |
| `#8985` | `priority/normal` | `status/needs-triage` | — | epic: GitHub and dynamic compute — rulesets, CI capacity, and elastic compute across the orgs |
| `#12291` | `priority/low` | `status/needs-triage` | — | rulesets: verify protection for developing-today/.github-private |
| `#12295` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for developing-today/cla |
| `#12296` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for developing-today/cluster-api-provider-xapi |
| `#12298` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for developing-today/demo-repository |
| `#12303` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for developing-today/documents |
| `#12309` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for developing-today/finance |
| `#12313` | `priority/low` | — | — | ruleset: verify protection for developing-today/forum |
| `#12317` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for developing-today/internal |
| `#12318` | `priority/low` | `queue/parked`, `status/parked` | — | ruleset: verify protection for developing-today/mail-list |
| `#12322` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for developing-today/org |
| `#12323` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for developing-today/proprietary |
| `#12325` | `priority/low` | `queue/queued`, `status/triaged` | — | ruleset: verify protection for developing-today/pub |
| `#12331` | `priority/low` | `queue/queued`, `status/triaged` | — | ruleset: verify protection for developing-today/secret |
| `#12336` | `priority/low` | `status/triaged` | — | ruleset: verify protection for developing-today/slip |
| `#12338` | `priority/low` | `status/triaged` | — | ruleset: verify protection for developing-today/wiki |
| `#12341` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for dezren39/AvgPricingAndFileMerging |
| `#12345` | `priority/low` | `status/needs-triage`, `status/triaged` | — | ruleset: verify protection for dezren39/DB_CodeChallenge_VBNET |
| `#12346` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for dezren39/EmployeeApplication_Inheritance_Java |
| `#12347` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for dezren39/FightGame |
| `#12354` | `priority/low` | `queue/parked`, `status/parked` | — | ruleset: verify protection for dezren39/Final_ImageGallery_Js |
| `#12355` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for dezren39/Final_dpope3_JAVA |
| `#12356` | `priority/low` | `status/needs-triage` | — | ruleset: verify protection for dezren39/FitnessCalc_VB.NET |
| `#12359` | `priority/low` | `queue/queued`, `status/needs-triage` | — | ruleset: verify protection for dezren39/HB-DRM-free-bulk-downloader-helper |
| `#14565` | `priority/normal` | `status/blocked` | — | cold-store-rehydrator: private staging workflow + prod environment for Actions upload/promotion (remainder of #5767, PR #12569) |
| `#15000` | `priority/high` | `queue/queued`, `status/in-progress` | — | feature: publish GitHub mirrors, R2 bundles, and rehost from hosted runners |
| `#15515` | `priority/high` | `queue/blocked`, `status/blocked` | blockedBy: #15539,#16050 | main CI failure: github-backup hosted freshness (run 45794883171) |
| `#15539` | `priority/high` | `queue/queued`, `status/blocked` | blockedBy: #16050; blocks: #16207,#15515,#15502,#15501,#15503 | main CI failure: github-backup hosted publisher (run 45804369724) |

### 2. Cloud Infrastructure (Cloudflare, Turso, D1, Supabase, DNS) (16 open)

| Issue | Priority | Status / Queue | Native Blocking State | Title |
|---|---|---|---|---|
| `#3860` | `priority/normal` | `status/ready` | — | supabase backups: staging uploads leak incomplete multipart uploads; staging never reconciled |
| `#5690` | `priority/normal` | `status/blocked` | — | design: move agent append streams (agent.events, agent.quota_records) from Supabase to Turso staging |
| `#5692` | `priority/normal` | `queue/blocked`, `status/blocked` | blockedBy: #6581 | design: move sheet-derived domain staging + curated rows (19 tables) from Supabase to Turso |
| `#6581` | `priority/high` | `status:in-review` | blocks: #5692 | Supabase → Turso migration — merged wave plan (executes #5690–#5693) |
| `#6827` | `priority/low` | `status/needs-triage` | — | turso CLI: no rename and no libsql->TursoDB mode conversion — every fix is a full export/import data move |
| `#8807` | `priority/normal` | `status/blocked`, `user/review` | — | Grounded search plane: AI Gateway billing decision — load ~$10 credits vs BYOK vs hold |
| `#8808` | `priority/normal` | `status/needs-triage`, `user/review` | — | Registrar/DNS: per-domain classification for Drew's transfer/DNS picks (Porkbun stays the default layer) |
| `#8820` | `priority/low` | `status/needs-triage` | — | Cloudflare credential architecture — scoped tokens + Bitwarden backup (shipped — tracking home) |
| `#8832` | `priority/low` | `status/needs-triage` | — | Turso + Cloudflare idea engine — the standing idea cron (shipped — tracking home) |
| `#8870` | `priority/normal` | `status:in-review` | — | design(P6): Turso + Cloudflare integration — DRAFT for Drew's ratification |
| `#8987` | `priority/normal` | `status/needs-triage` | — | epic: Turso + Cloudflare integration — databases, edge, gateway, and DNS |
| `#13844` | `priority/normal` | `status:in-review`, `user/review` | — | Turso-to-D1 migration audit + programme |
| `#14250` | `priority/normal` | `status/blocked` | blockedBy: #14247; blocks: #14251,#13457 | impl(backups): mesh class-A live first light — init restic-turso-mesh, first snapshots + delta measurement (#13455 slice 3) |
| `#15503` | `priority/normal` | `queue/blocked`, `status/blocked` | blockedBy: #15539 | [backup-freshness] cloudflare_rehost for developing-today/code is missing (#15001) |
| `#16822` | `priority/normal` | `status/needs-triage` | — | Dead Supabase pointers, owner's-call remainder from #13245: hatch-source supabase-exec tools + bws.yaml muse-dev2 entries |
| `#16852` | `priority/normal` | `status/needs-triage` | — | small live Turso stores to D1: voice-line-ledger and notes-submissions (#14866) |

### 3. Backups, Cold-Store, Mesh & Storage Program (5 open)

| Issue | Priority | Status / Queue | Native Blocking State | Title |
|---|---|---|---|---|
| `#5451` | `priority/normal` | `status/triaged` | — | bws.yaml mirror freshness check: periodic bws-to-sops dry-run diff |
| `#8833` | `priority/low` | `status/triaged` | — | Cold-store backup design + nightly run (shipped — tracking home) |
| `#8988` | `priority/normal` | `status/triaged` | — | epic: storage program — backups, cold store, and disk headroom |
| `#14251` | `priority/normal` | `status/blocked` | blockedBy: #14250 | impl(backups): mesh class-A first restore verification — per-DB restore vs manifest (#13455 slice 4) |
| `#16304` | `priority/high` | `queue/claimed`, `status/in-progress` | — | Sandbox backup watchdog FAILED on all three legs: state-backup sparse capture (58 vs 4260 files), home-backup cycle stalled, home-mirror 3.4 days stale |

### 4. Daily Maintenance, Scheduled Tasks & Hygiene Sweeps (14 open)

| Issue | Priority | Status / Queue | Native Blocking State | Title |
|---|---|---|---|---|
| `#24` | `priority/low` | `status:in-review`, `user/review` | — | Dependency Dashboard |
| `#3205` | `priority/low` | `status/triaged` | — | Standard task: per-repo hygiene census + cleanup documentation (low priority) |
| `#4604` | `priority/normal` | `status/in-progress` | — | Standing sweep: git-hygiene-sweep job — publish reconciliation + idle build-artifact cleanup (tracking) |
| `#5648` | `priority/low` | `user/review` | — | Scheduled Suggestions — developing-today/code |
| `#8052` | `priority/low` | `status/needs-triage` | — | Scheduled Suggestions — developing-today/code |
| `#8324` | `priority/low` | `status/needs-triage` | — | Scheduled Suggestions — developing-today/code |
| `#8926` | `priority/low` | `status/needs-triage` | — | Daily flake sync & config optimization |
| `#8978` | `priority/low` | `status/needs-triage` | — | epic: daily maintenance — recurring daily innovation & flake-sync reports |
| `#8979` | `priority/low` | `status/needs-triage` | — | epic: scheduled tasks — recurring Scheduled Bolt / Palette / Suggestions reports |
| `#10538` | `priority/low` | `status/triaged`, `user/review` | — | Scheduled Suggestions — developing-today/code |
| `#10880` | `priority/normal` | `user/review` | — | Daily codebase innovation & maintenance |
| `#11321` | `priority/normal` | `user/review` | — | Daily codebase innovation & maintenance |
| `#13872` | `priority/normal` | `status/in-progress` | — | AUDIT-7 Lane 1 — PR-SWEEP tracking (open PRs, 4 repos) |
| `#13919` | `priority/normal` | `status:in-review` | — | Repo sweep 2026-11-23: leftovers holding unlanded or unjudged state |

### 5. Repo Audits, PR Clearance & Cross-Cutting Governance (15 open)

| Issue | Priority | Status / Queue | Native Blocking State | Title |
|---|---|---|---|---|
| `#7297` | `priority/low` | `status/needs-triage` | — | Unowned PR batch from branch disposition (2026-11-07) |
| `#12238` | `priority/normal` | — | — | plan: results first — priorities and order of work (2026-11-21) |
| `#13507` | `priority/normal` | `status/in-progress` | — | Code rename: replace identifier-bound person-name identifiers with role terms |
| `#13871` | `priority/normal` | `status/in-progress` | — | Audit programme: seven-lane review of PRs, issues and designs (2026-11-23) |
| `#13874` | `priority/low` | `status:in-review` | — | Stray work audit: PRs and issues not tied to a design or roadmap item |
| `#13879` | `priority/low` | `queue/queued`, `status:in-review` | — | AUDIT-7 Lane 4 — MERGED-PR-AUDIT: merged PRs since 2026-10-23 vs their spawning issues |
| `#13938` | `priority/high` | `status/in-progress` | — | [audit7] #3805 Phase 3 remainder: lease-handoff acceptance items not in PR #10641 |
| `#13962` | `priority/normal` | — | — | LLM plans disagreement register (PM book programme #13900) |
| `#14166` | `priority/high` | `status/in-progress`, `user/review` | — | Open-PR clearance programme 2026-11-24: every open PR merged, fixed+merged, or tasked |
| `#14199` | `priority/normal` | `status/blocked` | — | Complete PR #12510: bridge deployment gates |
| `#14200` | `priority/normal` | `status/blocked` | — | Complete PR #12547: pin image digests and pass parity |
| `#14201` | `priority/normal` | `queue/queued`, `status/blocked` | — | Complete PR #12553: resolve the branch-policy evidence gap |
| `#14202` | `priority/normal` | `status/blocked` | — | Complete PR #12576: resolve the image metadata/attestation blocker |
| `#14863` | `priority/high` | `queue/parked`, `status/parked` | — | audit: open-issue graph hygiene — blockers, children, labels, splits |
| `#16842` | `priority/high` | — | — | Owner asks: what's most important work that was started but dropped never finished |

### 6. Nix, Laptop & Local Host Operations (9 open)

| Issue | Priority | Status / Queue | Native Blocking State | Title |
|---|---|---|---|---|
| `#1687` | `priority/high` | `queue/queued`, `user/escalated` | — | power-guard: gate UPower's critical-power hybrid-sleep behind a sustained-reading confirmation (laptop slept 2h40m on a glitched battery reading, 2026-10-28) |
| `#4167` | `priority/low` | `queue/parked`, `status/parked` | — | chore(deps): remove the awscli botocore/s3transfer pins once nixpkgs' awscli pairing is consistent again |
| `#5447` | `priority/low` | `queue/parked`, `status/parked`, `status/waiting-dependency` | — | chore(deps): remove the nixpkgs-25 regex-pcre pkg-config/pcre override once stock regex-pcre builds at the channel rev |
| `#9521` | `priority/normal` | `status/in-progress`, `user/review` | — | Nix cache as the content store: derivations + flakes per item (design program) |
| `#10503` | `priority/normal` | `queue/parked`, `status/parked` | — | Daily flake sync & config optimization |
| `#10724` | `priority/normal` | `queue/parked`, `status/parked` | — | laptop keyring stays locked after daemon restart — Secret Service consumers (agy) blocked until manual unlock |
| `#12448` | `priority/normal` | — | — | [dezren39/darwin-nix#2047] main-broken: dezren39/darwin-nix flake packages build @f196d33 — nix build (aarch64-darwin) cai-claude-apim-proxy |
| `#13404` | `priority/low` | `queue/queued`, `status:in-review` | — | Self-hosted Desktop Commander MCP endpoint (OAuth 2.1 front door, laptop bridge) |
| `#16568` | `priority/normal` | `status/in-progress` | — | Daily flake sync & config optimization |

### 7. Secrets Plane, Broker TLS & Cross-Cutting Design Register (8 open)

| Issue | Priority | Status / Queue | Native Blocking State | Title |
|---|---|---|---|---|
| `#13948` | `priority/high` | `status:in-review` | blocks: #13950 | design: secrets plane — delta refresh, broker peer sync, dual-store puts |
| `#14403` | `priority/normal` | `status/blocked` | blockedBy: #9155,#13685; staleClosed: #14400; blocks: #14404 | broker-tls BT-5: secrets broker Phase 1 — TLS server auth on the off-host leg, self-independent renewal (M4) |
| `#14404` | `priority/normal` | `queue/blocked`, `status/blocked` | blockedBy: #14403; blocks: #14405 | broker-tls BT-6: Phase 2 across brokers — optional client certs, identity logging, cert-token pairing census |
| `#14405` | `priority/normal` | `queue/blocked`, `status/blocked` | blockedBy: #14404 | broker-tls BT-7: Phase 3 across brokers — required client certs on TCP legs, failure-matrix tests, rollback drill |
| `#16958` | `priority/high` | `status/needs-triage` | blockedBy: #16762 | dispatch probe: dispatch.security.cab public path DOWN |
| `#17140` | `priority/high` | — | — | Secrets plane: wire 1Password in as a backup resolution path + provision it on every seat from the beginning |
| `#17141` | `priority/high` | — | — | Secrets plane: build the Cloudflare secrets tier and order both chains local → Cloudflare → laptop |
| `#17142` | `priority/high` | — | — | Secrets plane: multi-source check-and-sync — reconcile runs from multiple seats/sources, not only the laptop |

### 8. Platform Transports, Providers, Quota & General Infra (13 open)

| Issue | Priority | Status / Queue | Native Blocking State | Title |
|---|---|---|---|---|
| `#3150` | `priority/normal` | `status/parked` | — | investigate(routing): uncensored fallback lane (Sable) for content-policy rejections — long-term topic |
| `#7011` | `priority/normal` | `queue/parked`, `status/parked` | — | investigate: CPU/memory load over time + parallelism sweet spot on the sandbox VM |
| `#8976` | `priority/high` | `status/needs-triage` | — | epic: main-broken — main-branch CI failure reports |
| `#11020` | `priority/normal` | `queue/blocked`, `status/blocked` | — | quota-recorder: units still vanish mid-boot — #6148 restore block only heals at init, switch activations wipe the /etc copies with no mid-boot restore |
| `#13677` | `priority/normal` | `status:in-review` | — | Wire the untapped free providers: commandcode flip, SambaNova, Kilo, LongCat, NVIDIA completion, OpenAI data-sharing, EXAONE rotation, free-first pass |
| `#13910` | `priority/low` | `status/needs-info` | — | Lab: aggregate AliExpress purchase history into a hardware inventory |
| `#13920` | `priority/normal` | `status/blocked` | — | Lab: switches — complete the inventory, then integrate and rack |
| `#13926` | `priority/normal` | — | — | epic: Multi-transport reach — any protocol as a carrier |
| `#13929` | `priority/normal` | `status/triaged` | — | design: transport adapter contract — declarations, levels, asymmetric routing (multi-transport head) |
| `#13984` | `priority/normal` | `status/needs-review` | — | OpenClaw: Slack + WhatsApp channels and heartbeat delivery still unverified (remainder of #1029, bot-closed by #9423) |
| `#14524` | `priority/low` | `queue/parked` | — | 9378 after-measure (2026-12-10): before/after burn-by-hour for the time-of-day window switch |
| `#16762` | `priority/high` | `status/needs-triage` | blocks: #16904,#14060,#16958 | Queue transport incident: repo-queue broker unreachable since 2026-11-29T12:15:42Z |
| `#16913` | `priority/high` | `status/needs-triage` | — | Antigravity ACP door: upstream refuses generation — AI credits balance too low |
