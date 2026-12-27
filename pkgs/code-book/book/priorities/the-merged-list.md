# The merged priority list

This is the project's single ranked list of next work: 30 items in 7 tiers,
merged on 2026-11-23/24 (Census B) from Drew's seed list on the programme
tracker [#13905](https://github.com/developing-today/code/issues/13905), the
four programme investigations of 2026-11-23 (fleet #13272, Atlas #13241, ID
#13240, mcpx #13264), the ID-100 list, and the books' own roadmap chapters.
Statuses are as of that census unless a later read is named. Where the
record has no timing, the census says so — no date in this chapter is
invented.

**Census B2 (2026-11-30):** every tracker named in this chapter was
re-read live and the statuses refreshed in place; where a B2 read
supersedes the census text, the item carries a B2 note rather than a
silent rewrite. The ranking itself is unchanged — no dependency fact
moved an item between tiers or within one. Two trackers the frozen
<<<<<<< HEAD
census missed are folded in: #16561 (the mcpx main-broken chain, item
25) and #14866 (the Cloudflare-first programme, item 26). The [PM book's roadmap chapter](https://developing-today.github.io/code/pm/development/high-level-roadmap.html) and the [Lab book's issue-map chapter](https://developing-today.github.io/code/lab/roadmap/issue-map.html), both missing at
=======
census missed are folded in: #16561 (the mcpx main-broken chain, item 25) and #14866 (the Cloudflare-first programme, item 26). The [PM book's roadmap chapter](https://developing-today.github.io/code/pm/development/high-level-roadmap.html) and the [Lab book's issue-map chapter](https://developing-today.github.io/code/lab/roadmap/issue-map.html), both missing at
>>>>>>> origin/main
census, have landed (2026-11-30), so every primary-book link below now
resolves to a real chapter.

**Ordering, stated once:** execution substrate first (nothing else lands
without a trustworthy queue, build capacity and transport), then the
physical substrate (the cluster every heavy ambition assumes), then the data
substrate (backups, ingest, storage placement), then search intelligence,
then the ID platform build-out, then the gateway, PM and fork surfaces, then
the record itself. Within a tier, dependency order wins; ties break on
leverage — how much other work the item unblocks. [How priorities
work](how-priorities-work.md) states the doctrine in full.

**Types:** a _capability set_ is a capability set to reach; a _problem_ is a
problem to solve; a _milestone_ is a milestone; a _shift goal_ is a goal
that marks a shift. **Primary book** names the book whose high-level roadmap
chapter carries the item in full; every item appears under exactly one
primary book, and cross-linked items are repeated in the other books'
chapters as one-line pointers.

## Live Critical / P0 Emergencies (Tier 0 Override)

Census B (`2026-11-23/24`) predated two live `priority/critical` issues that
override normal tier sequencing as of Census B2 (`2026-11-30T11:28Z`):

| Issue                                                           | Priority            | Live State (`11:28Z`)                                                   | Affected Tiers / Items                              | Summary & Unblocks                                                                                                                                                                                                                                            |
| --------------------------------------------------------------- | ------------------- | ----------------------------------------------------------------------- | --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [#14866](https://github.com/developing-today/code/issues/14866) | `priority/critical` | OPEN (`status:in-review`, `app/fleet`, 12 sub-issues)                   | Tier 0 (Item 1), Tier 2 (Item 11), Tier 5 (Item 26) | **Cloudflare-first Workers + D1 emergency cutover.** Retires PM-Stack's earlier Workers no-go and shifts live queue, secrets, and PM surfaces onto Cloudflare Workers + D1 (`#14941`/`#14948` closed; `#14942`, `#14943`, `#14946`, `#14952`, `#17168` open). |
| [#16561](https://github.com/developing-today/code/issues/16561) | `priority/critical` | OPEN (`main-broken`, `status/in-progress`, `queue/claimed`, `app/mcpx`) | Tier 5 (Item 25) + repo-wide MCPX verification      | **`main-broken` MCPX CI failure.** Restores green `main` on `pkgs/mcpx` (`#3016` closed `2026-11-30T07:31Z`; `#16797` closed `03:17Z`; e2e process leak and macOS supervisor grace timeout addressed in `PR-01`).                                             |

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

- **Type:** problem · **Primary book:** [Fleet](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- The queue broker, claim and renewal fencing, packet repair and placement
  must be provably correct — every other programme's work is dispatched
  through them.
- **Status:** in flight, substantially landed. The repair verb shipped (PR
  #13218) with a production drain of 37 repairs on broker generation 6; the
  double-serve defect (#13091) is fixed; placement criterion 1 was proven
  cross-seat (#13146, closed). B2 (2026-11-30): the placement framework v1
  landed — #4986 closed 2026-11-30 — and the intake-ladder follow-ups
  (#12236) closed 2026-11-29; the programme tracker #13272 stays open.
- **Rationale:** the dependency root of the whole project — a queue that
  double-serves or loses packets silently corrupts every other item's
  evidence. Trackers: #13272, #13191, #4986, #12236.

### 2. Containerised build and compile systems — in the cluster and in Actions

- **Type:** capability set · **Primary book:** [Fleet](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- Builds run in containers under a central coordinator — atomic slots, a
  true load view, global budgets — plus live short-lived exec sessions
  inside Actions runners, so no build depends on one laptop.
- **Status:** designed and in flight. The compile coordinator (#13765) is
  designed, its first packet parked on the platform-flag route; actions-exec
  (#13774) was building on 2026-11-23. The in-cluster half is not started —
  it waits on item 6. B2 (2026-11-30): the Actions half has landed —
  #13774 closed 2026-11-26 with the interactive runner access proven live;
  the compile coordinator (#13765) remains designed and open.
- **Rationale:** build capacity is the second bottleneck after the queue;
  the Actions half proceeds now, the cluster half sequences behind the
  cluster itself.

### 3. Transport and P2P auth — one honest transport for agents and ID alike

- **Type:** shift goal · **Primary book:** [Fleet](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- Host selection without Tailscale, Iroh for non-Muse, a generic pool
  primitive, and capability auth over P2P transport (p2panda-first, honestly
  compared) — replacing today's accreted per-surface transports.
- **Status:** designed; both programme issues (#13752, #13779) filed
  2026-11-23 and open. Laptop-agent transport fallback is partially landed.
  B2 (2026-11-30): the capability-auth investigation (#13779) closed
  2026-11-27; the transport design itself (#13752) remains open.
- **Long-term direction (Drew, recorded 2026-11-23):** multi-transport
  reach — the P2P/ID/fleet stack reachable over many alternate transports
  (Veilid-style relays, Tor, email, MQTT, MCP, IRC, chat bots,
  Gopher/Gemini, physical media), each adapter declaring its level (read,
  bidirectional, write, sync-equivalent), with asymmetric send and receive
  paths first-class. Its programme is being filed against #13752; it rides
  this item's line and is not a separate item.
- **Rationale:** every dynamic-server, federation and remote-exec ambition
  below assumes this answer; settling it early prevents three programmes
  building three transports.

## Tier 1 — Physical substrate (lab)

### 4. Switches integrated and racked

- **Type:** milestone · **Primary book:** [Lab Book](https://developing-today.github.io/code/lab/)
- The dedicated switches from the repo's switching research are installed,
  racked and integrated, so the basement machines share a real fabric
  instead of ad-hoc links.
- **Status:** not started (planned). At census this item had no owning
  issue — #13905 was its first tracker. History note (2026-11-23): the
  census found this item ownerless and the programme filed the owning
  issue that day —
  [#13920 — Lab: switches — complete the inventory, then integrate and
  rack](https://github.com/developing-today/code/issues/13920) — which
  now owns it. The inventory gap is real and stays: the inventory of
  record (`doc/inventory/routing-and-switching.md`, `doc/hardware/`)
  enriches 21 devices with make and model, but the record still lacks
  location and state per device; #13920's first slice owns completing
  it, and Census C's findings are recorded on #13920.
- **Rationale:** first physical dependency — racking and networking precede
  servers presenting (item 5) and the cluster boot (item 6).

### 5. All servers online, auto-connecting and presenting to the cluster on boot

- **Type:** capability set · **Primary book:** [Lab Book](https://developing-today.github.io/code/lab/)
- Every server powers on, joins the network and presents itself to the
  cluster declaratively — no hand-built machine that just exists forever.
- **Status:** not started. No operating system is installed on any basement
  machine (deliberate); every CPU boots and all RAM works, nothing
  load-tested; basement power capacity is a named blocker; the build target
  is the 3–5 best, most identical machines first.
- **Rationale:** the cluster (item 6) is defined over machines that present
  themselves. Trackers: #1086, #10697.

### 6. Talos cluster booted live, accepting data on Cozystack

- **Type:** milestone · **Primary book:** [Lab Book](https://developing-today.github.io/code/lab/)
- A Talos Linux cluster bootstrapped declaratively with TALM, running
  Cozystack with Postgres (CloudNativePG), RustFS, NATS and FluxCD, storage
  replicated with DRBD and LINSTOR — live and accepting data. Hard rule of
  record: no HashiCorp tooling.
- **Status:** designed, not started. Design and per-node disk configuration
  exist (`infra/cluster/`; the disk answer is proven as design and local
  flow, #1812 closed via PR #5052); nothing is running. The v1.9-era test
  cluster was torn down (confirmed by Drew 2026-10-26) — a recorded reset.
- **Rationale:** the physical keystone — in-cluster builds (item 2),
  self-hosted ID servers (item 17) and the local leg of the backup mesh
  (item 7) all presume it. Trackers: #1086, #1817, #10697.

## Tier 2 — Data substrate (backups, ingest, storage placement)

### 7. Backups and storage automated, minimal duplication, one coherent complete backup set

- **Type:** problem · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Replace per-system backup timers and overlapping copies with one automated
  mesh: every store backed up, deduplicated by content, restorable as one
  coherent set.
- **Status:** partially done, mesh not started. What exists is the laptop's
  daily `atlas-backup` timer — one system's backup, automated, into the
  shared R2 bucket `supabase-backups`. The cross-system mesh (#9093) is
  designed only. The estate it must cover: 50 Turso databases (PM census,
  2026-11-23). Drew's rule of 2026-10-31 stands over it: keep all data,
  clean only byte-identical duplicates, keep backups (#3125).
- **Rationale:** safety precedes scale — ingest automation (item 8) and
  storage migration (item 11) both mutate the corpus and should not run
  ahead of a coherent restore story.

### 8. Atlas ingestion fully automated

- **Type:** capability set · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Continuous ingestion — event hooks where the source supports them,
  scheduled sweeps otherwise, delta-only where possible — replacing manual,
  script-driven imports, with a recount procedure so corpus counts never
  freeze silently again.
- **Status:** designed, acceptance unmet — the single biggest ingest gap in
  the Atlas census. Today all ingestion is manual; canonical counts are
  frozen at the 2026-10-31 publish (18,325 sessions, 122,124 messages,
  107,639 chunks). The staging tier's aggregator, embedder and
  session-close hook are explicitly not built. B2 (2026-11-30): the
  recurring ingestion sweep runner landed — #7969 closed 2026-11-30 — a
  real first step off manual imports; the acceptance bar (continuous,
  fully automated ingestion) is still unmet and #9097 stays open.
- **Rationale:** everything in Tier 3 is only as fresh as this pipeline; it
  outranks coverage expansion (item 9) because automating the pipe precedes
  widening what flows through it. Trackers: #9097, #7969, #6018, #6028,
  #5670.

### 9. All repos and all ID objects into Atlas ingestion — full source coverage

- **Type:** capability set · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Every source on Drew's list actually flowing: Turso queue and PM data; all
  GitHub issues, PRs, commits and files for all in-scope organisations; all
  Muse conversations and data; all OpenCode sessions (with the
  thinking-traces investigation answered); all ID objects; plus the
  sources-inventory pass that hunts for missed sources.
- **Status:** in flight, early. Ingested on record: AI conversation
  sessions, the ChatGPT export and the sandbox-agents corpus (both interned
  into the content-addressed store 2026-11-23). GitHub comments have a
  dedicated extractor in code; ID objects and the queue/PM corpora have no
  live connector yet. B2 (2026-11-30): the memory-corpus connector slices
  1, 2 and 4 closed (#8622, #8623, #8626); the external-content ingestion
  questions (#6024, #6052) remain open with no ruling recorded.
- **Rationale:** coverage is the multiplier on items 8, 12 and 13, sequenced
  after automation so new sources land in a pipeline. Trackers: #9097,
  #8622, #8626, #8623, #6025, #6024, #6052.

### 10. Atlas provenance complete — CAS, occurrences, catalog and shards

- **Type:** milestone · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Finish the provenance-first rebuild (#3125 phases 3–4): the historical
  chunk-occurrence backfill (about 127K occurrences dropped at first ingest;
  6,344 sessions owning zero chunks), the catalog database, the
  collection-by-month shard layout, and resolve/fetch-span as MCP tools.
- **Status:** in flight. Phase 1 and phase 2 slices landed — 12,092 files
  interned into the content-addressed store with verify proof on
  2026-11-23. Phases 3–4 are open.
- **Rationale:** provenance is the trust layer under deduplication, deletion
  propagation and the ID-graph publication (item 12).

### 11. Storage placement settled — Turso-to-D1 programme and Atlas D1 hot cache

- **Type:** shift goal · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Decide and execute where each store lives (Turso, Cloudflare D1, R2, or
  local) on measured economics, and land the per-tenant D1 hot cache in
  front of Turso for the multi-tenant serving shape.
- **Status:** in flight. The audit (#13844) merged via PR #13845 against the
  live-verified 50-database estate. The hot-cache schema and store landed
  (#13100, closed) with the master flag off — production search does not
  touch D1 today; freshness (#13101) and admission (#13103) are open, the
  read path (#13105) is gated on #13101, and invalidation (#13106) was
  held under a platform flag at census. Correction (2026-11-23,
  re-verified against live state): #13106 was flag-held at census and
  has since closed as completed on 2026-11-23. B2 (2026-11-30): freshness
  (#13101) and admission (#13103) have also closed (2026-11-24), so the
  read path's gate has cleared; #13105 itself remains open.
- **Rationale:** placement is a near one-way-door decision that items 12,
  17 and 25 build on, and the audit existing makes this the cheapest moment
  to settle it.

## Tier 3 — Search intelligence (Atlas and ID)

### 12. Atlas↔ID integration — search runs across the core system

- **Type:** shift goal · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- End the split where ID has no live query path into Atlas: Atlas objects
  and provenance become ID-graph objects, ID content is vectorised into
  Atlas, and one retrieval core serves CLI, REST, MCP and ID.
- **Status:** designed, implementation not started. The shared ground in
  code today is only the content-hash v1 test vectors. Drew's "Atlas baked
  into ID" framing is recorded as a direction to explore, not a decision of
  record; the recorded decisions are #6062 (publication format) and #9109
  Part C. B2 (2026-11-30): implementation has started — the publication
  format decision (#6062) closed 2026-11-27 and its first build slices
  landed with it: the projector (#11182, closed 2026-11-26) and the
  publication conformance audit (#11186, closed 2026-11-27). The epic
  (#9109) and the consumer wiring (#5755) remain open.
- **Rationale:** the highest-leverage shift in the census — it converts two
  half-systems into one core, and items 13 and 15 both presume it.
  Trackers: #6062, #11182–#11186, #9109, #5755.

### 13. Rerank and recommender systems in Atlas

- **Type:** capability set · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- A learned reranking stage in the serving path, gated on the golden set,
  and a recommender built from real retrieval behaviour — session
  co-occurrence neighbours, feedback signals, recommendation objects with
  per-class retention.
- **Status:** designed; serving does not exist. Production fusion is
  reciprocal-rank fusion over full-text and vector branches only; no learned
  reranker exists in the serving path; feedback is captured
  (`atlas-feedback/v1`) with no ranking consumer; recommendation generation
  does not exist — only the snapshot-paging state machine was in flight
  at census (#10158, PR #12873 open at census). Correction (2026-11-23,
  re-verified against live state): PR #12873 has since merged and
  #10158 closed as completed on 2026-11-23; recommendation generation
  itself still does not exist. The gate: a 311-query golden set (v3) plus 54
  held out (#8627).
- **Rationale:** deliberately after items 8–10 — a reranker evaluated on a
  frozen, provenance-poor corpus would bake in today's gaps.

### 14. Atlas as a multi-client search service — the product decision and its build

- **Type:** milestone · **Primary book:** [Atlas](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- Answer the open product question — Atlas as a multi-client service
  (OpenChamber and fork sessions, ID, agents as first-class consumers) or
  Drew's personal CLI — and build the service shape the answer implies,
  with per-agent identity instead of today's shared hosted identity.
- **Status:** in flight, decision open. A service shape exists de facto
  (the fleet search service, the Worker, and the mcpx `atlas` server are
  all live), but the thread-2 commitment on #12900 is unanswered, and all
  hosted MCP callers still share one identity (`hosted-per-user`, personal
  ceiling). B2 (2026-11-30): the item's named trackers have closed
  (#12900 on 2026-11-26, #6805 on 2026-11-24) without a product answer
  recorded on either — B2 notes the fact and does not invent the decision;
  the multi-client epic (#5350) remains open.
- **Rationale:** the decision gates real investment in identity, caching and
  ceilings; it sits after item 12 because ID-as-consumer is the strongest
  evidence for the multi-client answer. Trackers: #12900, #5350, #8625,
  #6805.

### 15. ID apps on one graph — URIs, transclusion, typed links, graph display

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- The ID graph programme: apps (notes, boards, worlds) sharing one graph
  with stable URIs, transclusion, typed links, sneakernet bundles and a
  graph display.
- **Status:** designed and partially in flight. Boards and feeds landed in
  slices (for example #10237's code via PR #12932) but the chain sat open
  on stale labels with its close flag-held at census; the unifying
  epic #13880 was filed 2026-11-24 during the census window. Correction
  (2026-11-23, re-verified against live state): all three chain issues
  — #10237, #10252 and #10269 — have since closed as completed on
  2026-11-23. B2 (2026-11-30): the parent expansion epic (#2056) closed
  2026-11-26; the unifying epic #13880 remains open.
- **Rationale:** first ID-platform item because it is the user-visible
  surface the store, hosting and federation work exists to serve — its
  requirements should steer them. Trackers: #13880, #2056, #9129, #5525,
  #3790.

## Tier 4 — ID platform build-out

### 16. ID store abstraction — one interface over redb, Turso, D1 and IndexedDB

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- One store interface with pluggable backends and a shared conformance
  suite, so an ID object behaves identically on a local redb, a Turso or D1
  hosted store, or a browser IndexedDB.
- **Status:** in flight. Conformance fixtures landed (#10191, closed, PR
  #13194); lifecycle hooks' first slice landed (PR #13156). The chain's
  only remaining foundational step at census was #9082's
  adopt/defer/reject act on the IndexedDB profile. Correction
  (2026-11-23, re-verified against live state): #9082 has since closed
  as completed on 2026-11-23 — the IndexedDB request-batch profile was
  adopted (see item 21).
- **Rationale:** every dynamic-hosting and offline item below is written
  against this interface — the ID tier's dependency root. Trackers: #9082,
  #9110, #10192, #5805, #5814, #5681.

### 17. Tunnels to spin up ID servers dynamically — hosted worlds and hosted editions

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- Spin up an ID server on demand — through a tunnel, against a local store,
  a Turso store, or Cloudflare R2/D1 — with the same behaviour hosted or
  local, plus the Cloudflare hosted edition (per-user Durable Objects,
  SSO-to-ID binding, the signed-object bridge, export and import). The
  principle of record: local-first always; the hosted instance is the
  public backstop, never a requirement.
- **Status:** in flight, chain blocked at the head. #10693 to #10697 were
  all verified open with a blocked status at census, their queue tasks
  recorded as blocked until 2026-11-26; #10693 was enqueued (task 21463)
  with its ownership ruled. Both export/import code halves landed
  2026-11-23 (PRs #13201, #13212). Correction (2026-11-23, re-verified
  against live state): the hosted signed-object bridge remainder
  (#13036, the remainder of #3818) was flag-held at census and has
  since closed as completed on 2026-11-23. B2 (2026-11-30): the chain
  head has landed — host mode (#10693) closed 2026-11-25 and the
  hosted/local parity suite (#10698) closed 2026-11-26. What remains is
  the basement-cluster deployment pack (#10697), which waits on item 6,
  and the core topic (#6276).
- **Rationale:** the seed that turns ID from a binary into a platform; it
  depends on items 3, 6 and 16. Trackers: #10693–#10698, #9078, #2852,
  #3818, #3810, #6276.

### 18. Discovery, registry and federation at scale

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- Worlds findable and joinable across servers: publish-to-pkarr
  announcements, a discovery resolver (invite link, pkarr, registries, in
  that order), a public registry endpoint, and federation with boundary
  gates, jurisdiction routing and delete propagation.
- **Status:** designed, head slices blocked. The specific upstream blocker
  for #10706 and #10708 was unverified in the ID census (labels only) —
  recorded as a gap, not guessed; the census's recommendation is that this
  item's first slice be a blocker-identification read, not implementation.
  B2 (2026-11-30): the head slices landed — publish-to-pkarr (#10706)
  and the discovery resolver (#10708) both closed 2026-11-25, discharging
  the census gap below; the v2 design (#10712), delete propagation
  (#2091) and the core topic (#6277) remain open.
- **Rationale:** federation before scale (item 19) — little value hardening
  a single-server world while joining across servers is still blocked.
  Trackers: #6277, #10706, #10708, #10712, #6289, #8281, #7787, #2091.

### 19. ID scale and performance hardening — measured limits at 10× and 100×

- **Type:** problem · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- A generator and harness producing worlds at 10× and 100× current sizes,
  measuring join time, replay, frame cost and memory, ending in a measured
  limits table — with Drew's doctrine as the bar: a multiplier is proven by
  benchmark, never asserted.
- **Status:** in flight. At census, two of five measurement slices were
  closed with real numbers: the generator built 10× (11,001 worlds,
  200,000 events in 35.7 seconds, #13083) and frame cost measured flat
  to 1,000,000 events (#13085). Join-time benches (#13084) were held
  under a platform flag at census; the memory profile (#13086) was in
  progress. Correction (2026-11-23, re-verified against live state):
  both gates have since cleared — #13084's hold was released and the
  issue closed with the join-benchmark PR #13424 (merged 2026-11-23),
  and #13086 closed as completed the same day — so four of the five
  measurement slices are now closed; #13087 and #13088 remain open. B2
  (2026-11-30): the first 10× stress run (#13087) closed 2026-11-26, so
  all five 1×/10× measurement slices are closed; only the 100×
  feasibility run (#13088) remains open. A
  codified wall was found:
  `WorldLimits` caps participants at 256 against tier targets of 320 at 10×
  and 3,200 at 100×.
- **Rationale:** measurement before optimisation, and before currency and
  federation load arrives. Trackers: #6281, #6304, #13087, #13088, #5685.

### 20. Production currencies v1, then the scaling path

- **Type:** milestone · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- Ship production currencies v1 (graph-to-ledger reconciliation, the grant
  service, RateAuthorisation), then the designed scaling path: Redis, then
  multi-Turso, then TigerBeetle.
- **Status:** in flight, the v1 remainder parked (task 21343). Scaling is
  design-only, sequenced behind v1 by standing triage verdicts — a recorded
  reprioritisation: v1 first. B2 (2026-11-30): the reconciliation half of
  v1 closed (#2320, 2026-11-23), as did the RateAuthorisation design
  (#2290) and the scaling design (#5676); the v1 remainder (#10070) and
  the grant-service and TigerBeetle builds (#2294, #2292) remain open.
- **Rationale:** correctness for money outranks breadth, and v1 is close
  and parked, so finishing it is cheap. Trackers: #10070, #2320, #2290,
  #2294, #2292, #5676.

### 21. IndexedDB local caching in web apps

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- Browser ID clients cache and work against a local IndexedDB store behind
  the same store interface (item 16), with conformance proven in a real
  browser engine.
- **Status:** prototype done; the adoption decision was open at census.
  The prototype (#10213, closed, PR #13219) verified, in a headless
  Chromium conformance
  suite: per-batch whole-database atomic scope, quota of about 10.7 GB, and
  `persisted: false`. Correction (2026-11-23, re-verified against live
  state): the adoption decision has since been taken — #9082 closed as
  completed on 2026-11-23, adopting the IndexedDB request-batch
  profile. What remains is production wiring.
- **Rationale:** the prototype de-risked the seed; it is the prerequisite
  half of the offline seed (item 23). Trackers: #9082, #10191, #6377.

### 22. Dynamic Android platform — many apps, push, touch, GPS, driver scope

- **Type:** shift goal · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- One dynamic Android platform hosting many ID apps, with push
  notifications, touchscreen, GPS and driver scope exposed to the hosted
  apps — and the same shape for the Bevy native shell and the web app: one
  shell contract, many surfaces.
- **Status:** in flight, early. Android v1 slice 1 landed (PR #13445 via
  #13403); the Bevy design was adopted 2026-11-23 (#5781); rich
  presentation surfaces step 2a landed (PR #13214), with 2b (audio) and 2c
  (widget) remaining. The dynamic multi-app platform with the full driver
  scope is designed at outline level, not built. B2 (2026-11-30): the
  shell slices kept landing — notification capability (#10930),
  conformance packaging (#10931), the second native target (#12817) and
  the presentation-surfaces contract (#12657) all closed; the Android v1
  build (#7938) and the shell v2 outline (#6297) remain open.
- **Rationale:** the shell programme is where ID becomes tangible on the
  devices Drew carries; it follows the store and hosting items because
  every shell is a client of them. Trackers: #1831, #7938, #6297, #10930,
  #10931, #12817, #1071, #12657.

### 23. Service-worker offline and local-first web apps

- **Type:** capability set · **Primary book:** [ID](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- Web apps that keep working offline: a service-worker shell plus the
  IndexedDB cache (item 21), syncing when the network returns — the web
  expression of ID's local-first principle.
- **Status:** not started as a named item. The IndexedDB half is
  prototyped; no service-worker work was found in the ID census. At
  census time this seed had no single owning issue — a census finding:
  one should be filed under the ID programme (#13240) rather than left
  implicit. History note (2026-11-23): the census found this item
  ownerless and the programme filed the owning issue that day —
  [#13918 — ID: service-worker offline / local-first web app — design
  and first slice](https://github.com/developing-today/code/issues/13918)
  — which now owns it. B2 (2026-11-30): #13918 closed 2026-11-25 with
  its design and first slice landed, so the item is started; what
  remains is production wiring, shared with item 21.
- **Rationale:** last in the ID tier by dependency (it composes items 16,
  17 and 21), not by value.

### 24. ESP32 hardware platform line — ID on microcontrollers

- **Type:** capability set · **Primary book:** [Lab Book](https://developing-today.github.io/code/lab/)
- ESP32-family boards as an ID hardware shell — sensors and LoRa connected
  to the ID project — a lab chapter today, its own line long-term.
- **Status:** designed; a side line. The hardware census records it as a
  side project of a side project for now — noted, not scheduled. Per-device
  verification lives in the sibling `developing-today/hardware-doc`
  repository. Tracker: #5783.
- **Rationale:** genuinely long-term — it inherits the shell contract (item 22) and the lab's physical readiness (items 4–6), and blocks nothing.

## Tier 5 — Gateway, PM and forks surfaces

### 25. mcpx completion — supervisor, session resume, config tail, embedding surface

- **Type:** problem · **Primary book:** [mcpx](https://developing-today.github.io/code/program/high-level-roadmap.html)
- Finish the MCP gateway: a supervisor owning every stdio child's pipes for
  its whole life, cold-restart session resume completed, the settings
  effect-probe exemption tail burned to zero, and the embedding surfaces
  (Go API, C ABI, WASM, mcpx as its own upstream) decided.
- **Status:** in flight, close on several fronts. The daemon, about 50
  commands and 252 settings are live; the supervisor (#1384) and supervised
  stdio (#9963) have merged PRs with acceptance carried by #13264; session
  resume (#1414) has phases 1–2 landed; OAuth for remote servers (#1950)
  landed 2026-11-23. The exemption tail is exactly 8 settings: 5 unheld,
  3 held under platform flags (#8472, #8473). B2 (2026-11-30): the
  supervisor programme completed — #1384 and #9963 both closed
  2026-11-30 — and session resume (#1414) closed 2026-11-25. The
  exemption tail burned further: #8472 closed 2026-11-26 and #8473
  closed 2026-11-23. The item also carries the mcpx main-broken chain:
  #16561 (priority/critical) — its root-cause fix merged 2026-11-30
  (PR #17138) and the issue stays open until the first clean post-merge
  mcpx main run is recorded.
- **Rationale:** mcpx is the tool gateway every agent uses daily, so its
  reliability items outrank its expansion items; it sits in Tier 5 because
  Tiers 0–4 are its dependencies, not its dependents. Trackers: #13264,
  #1900, #1877, #1940, #16561.

### 26. PM stack completion — backlog as derived state, hosted PM, push end-to-end

- **Type:** capability set · **Primary book:** [PM](https://developing-today.github.io/code/pm/development/high-level-roadmap.html)
- The PM stack finishes its own roadmap: backlog state derived from
  database plus GitHub with markdown as a view, the hosted-editions PM
  service, decision sets v2, and the push path (aggregator, Web Push,
  phone, answer) deployed end-to-end.
- **Status:** in flight. Aggregator and console are live (29 routes, 21
  console views at census); the notify relay is built but not deployed, its
  answer routes unrouted. Decision sets v2 (#9335) landed acceptance and
  was live-verified 2026-11-13, awaiting close at census. Backlog derivation
  (#5007) carries a verdict of record: correctly blocked on phase ordering
  — do not start yet. B2 (2026-11-30): decision sets v2 (#9335) closed
  2026-11-24; the PM book's roadmap chapter — missing at census — landed
  2026-11-30 and now carries this item in full. The Cloudflare-first
  programme (#14866: move PM Stack, queues, and all unblocked services to
  Workers + D1) is this item's deployment substrate and is in flight.
- **Rationale:** PM coordinates Tiers 0–4 rather than blocking them, and its
  blocked-on-ordering verdict is respected in this ranking. Trackers:
  #13504, #9060, #9078, #14866.

### 27. OpenCode and OpenChamber forks programme — one shared routing implementation

- **Type:** problem · **Primary book:** [PM](https://developing-today.github.io/code/pm/development/high-level-roadmap.html)
- Converge the forks' duplicated machinery — AUDIT-7 Lane 7's top
  convergence candidate, with quota and routing fixes recurring in both
  forks (249 and 201 titles) — and finish the OpenCode 2 configuration and
  plugin migration.
- **Status:** in flight. Across the census window the forks' work was 66
  percent fix-titled — a reactive stream, which is itself the finding this
  item answers. OpenCode 2 work (#730) was active 2026-11-23. B2
  (2026-11-30): the OpenCode 2 plugin-array verdict pass (#3286) closed
  2026-11-25; #730, #1858, #2841, #13874 and #1334 remain open, and the
  forks' anti-slop restatement wave (openchamber #1437/#1438) is the
  current reactive stream this item answers.
- **Rationale:** real leverage (one implementation instead of two fix
  streams), but no other census item is blocked on it. Trackers: #730,
  #3286, #1858, #2841, #13874, #1334. Detail: [The OpenCode and OpenChamber
  forks](../systems/forks.md).

### 28. Fleet secrets, CA and quota plane — the trust and capacity layer

- **Type:** capability set · **Primary book:** [Fleet](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- The fleet CA and credentials design completed, the secrets broker hardened
  (no silent eviction on partial refresh), and the quota plane's staged
  acceptance (observation history, single-pool trial, recurring activation)
  finished.
- **Status:** in flight. Observation history is accumulating: the first
  qualifying record is dated 2026-11-23 02:30 UTC, with 63 records in 61 of
  62 quarter-hour buckets at census. The census carries the one hard
  near-term date in the whole list: the seven-day interval can first elapse
  **2026-11-30 at 02:30:06.420 UTC**. The weekly-review timer was absent on
  the laptop at inspection; its first scheduled invocation is #13591. B2
  (2026-11-30): that date has now elapsed. The secrets-broker hardening
  landed — the partial-refresh eviction defect (#5504) closed 2026-11-24,
  as did the secrets health-gate (#13081). The S7 verification tracker
  (#13591) and the quota epic (#12694) remain open; the CA/credentials
  design mill (#9155) remains open.
- **Rationale:** placed late deliberately — the quota doctrine (burn to
  100 percent at reset; a failed read never idles a pool) means today's
  manual stewardship works; this item makes it systematic. Trackers: #9155,
  #5504, #12694, #13591, #13081.

## Tier 6 — The record itself

### 29. Design-register burn-down — AUDIT-7 lanes 5 and 6

- **Type:** problem · **Primary book:** [PM](https://developing-today.github.io/code/pm/development/high-level-roadmap.html)
- Close the design gap the audit measured: 312 issues demanding design, of
  which 111 have a design missing or very simple and 121 more deficient or
  partial — designed as families where the audit flags convergence (the
  Supabase-to-Turso family, the Atlas/ID hosted cluster, and #9085 before
  #9081).
- **Status:** in flight. The audit completed 2026-11-24; the first 28
  prioritised design packets plus 2 continuation packets are live in the
  queue. The audit's only "sufficient" design set in the repo is the
  pm-orchestration family (#9478, #9479, #9443, #9444, #9481–#9484). B2
  (2026-11-30): the design-gaps lane itself (#13873) closed 2026-11-24,
  and the pm-orchestration family is now closed except #9444 — #9443
  closed 2026-11-30 under the priority-graph remediation. The design
  register epic (#8986) and the audit programme (#13871) remain open.
- **Rationale:** designs gate implementation everywhere, but the audit
  already sequenced this work into packets; the merged list keeps it
  visible as one item rather than re-ranking its interior. Trackers:
  #13871, #13873, #8986.

### 30. The books and Spaces themselves — Code Book programme completion

- **Type:** milestone · **Primary book:** [PM](https://developing-today.github.io/code/pm/development/high-level-roadmap.html); programme tracker [#13905](https://github.com/developing-today/code/issues/13905)
- This programme's own deliverables: the Code Book, the Lab Book, per-book
  high-level roadmap sections in the fleet, Atlas, ID and mcpx books (plus
  PM via its tracker), the Code Space and the Lab Space, and the AliExpress
  hardware-inventory issue.
- **Status:** in flight. The fleet, Atlas, ID and mcpx books all exist and
  deploy; the Code Book and Lab Book are this programme's remaining book
  builds; the AliExpress inventory is pending Drew's access step (no login
  attempted by the programme, per the tracker). B2 (2026-11-30): both
  programme trackers have closed (#13900 on 2026-11-24, #13905 on
  2026-11-26) with the books standing; the two chapters missing at census
  landed 2026-11-30 — the PM book's high-level roadmap and the Lab book's
  issue-map — and this chapter's Census B2 refresh is part of the same
  completion pass.
- **Rationale:** last by construction — the record describes the work; it
  does not precede it. Its per-book sections are nevertheless the delivery
  vehicle for this whole list.

## Census gaps carried forward

Census B closed with gaps it refused to paper over; this chapter carries
them forward, with the post-census corrections of 2026-11-23 noted in
place:

1. Item 23 (service-worker offline) had no owning issue at census.
   Recommendation of record: file one under the ID programme (#13240).
   History note (2026-11-23): the census found this item ownerless and
   the programme filed the owning issue that day —
   [#13918](https://github.com/developing-today/code/issues/13918) now
   owns it.
2. Item 4 (switches) had no owning issue at census and an incomplete
   inventory; the Lab census (Census C) owns closing it. History note
   (2026-11-23): the census found this item ownerless and the programme
   filed the owning issue that day —
   [#13920](https://github.com/developing-today/code/issues/13920) now
   owns it. The inventory gap is real and stays: the record still lacks
   location and state per device, #13920's first slice owns completing
   it, and Census C's findings are recorded on #13920.
3. The discovery blocker for #10706 and #10708 is unverified (item 18).
   B2 (2026-11-30): discharged — both issues closed 2026-11-25 with
   their slices landed (item 18); the blocker-identification read the
   census recommended was overtaken by the implementations themselves.
4. Book roadmap paths differ per book by design; the merged list does not
   force one path on all books.
5. Platform flag holds paced several items at census (#13106, #13084,
   #13036, the #10237-chain close, 3 mcpx exemptions). They are recorded
   per item as gates with reasons. Correction (2026-11-23, re-verified
   against live state): the first four of those holds have since
   cleared — #13106, #13084 (closed via PR #13424), #13036, and all
   three of the #10237 → #10252 → #10269 chain closed as completed on
   2026-11-23. No reversal is recorded for the 3 mcpx exemptions in
   this pass. B2 (2026-11-30): two of the mcpx exemption families have
   since closed (#8472 on 2026-11-26, #8473 on 2026-11-23).
6. B2 gap, new: item 14's product decision (Atlas as a multi-client
   service vs a personal CLI) is no longer carried by an open tracker —
   #12900 and #6805 closed without the answer recorded. The next census
   should either record the decision where it was taken or re-file the
   question; B2 leaves the item's ranking untouched meanwhile.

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
  issues**. _(The other 7 post-`03:17Z` open issues belong to per-system
  books: `#17070` ID, `#17146` Atlas, `#17168` Fleet, and
  `#17077`/`#17079`/`#17145`/`#17163` PM-Stack.)_

### 1. GitHub Org, Rulesets, Backup Publisher & Dynamic Compute (29 open)

| Issue    | Priority          | Status / Queue                          | Native Blocking State                                         | Title                                                                                                                           |
| -------- | ----------------- | --------------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `#1480`  | `priority/normal` | `queue/blocked`, `status/blocked`       | —                                                             | feat(orchestrator): GitHub intake triage — every new issue + issue comment assessed, labeled, horizon-set, answered             |
| `#8985`  | `priority/normal` | `status/needs-triage`                   | —                                                             | epic: GitHub and dynamic compute — rulesets, CI capacity, and elastic compute across the orgs                                   |
| `#12291` | `priority/low`    | `status/needs-triage`                   | —                                                             | rulesets: verify protection for developing-today/.github-private                                                                |
| `#12295` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for developing-today/cla                                                                             |
| `#12296` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for developing-today/cluster-api-provider-xapi                                                       |
| `#12298` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for developing-today/demo-repository                                                                 |
| `#12303` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for developing-today/documents                                                                       |
| `#12309` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for developing-today/finance                                                                         |
| `#12313` | `priority/low`    | —                                       | —                                                             | ruleset: verify protection for developing-today/forum                                                                           |
| `#12317` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for developing-today/internal                                                                        |
| `#12318` | `priority/low`    | `queue/parked`, `status/parked`         | —                                                             | ruleset: verify protection for developing-today/mail-list                                                                       |
| `#12322` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for developing-today/org                                                                             |
| `#12323` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for developing-today/proprietary                                                                     |
| `#12325` | `priority/low`    | `queue/queued`, `status/triaged`        | —                                                             | ruleset: verify protection for developing-today/pub                                                                             |
| `#12331` | `priority/low`    | `queue/queued`, `status/triaged`        | —                                                             | ruleset: verify protection for developing-today/secret                                                                          |
| `#12336` | `priority/low`    | `status/triaged`                        | —                                                             | ruleset: verify protection for developing-today/slip                                                                            |
| `#12338` | `priority/low`    | `status/triaged`                        | —                                                             | ruleset: verify protection for developing-today/wiki                                                                            |
| `#12341` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for dezren39/AvgPricingAndFileMerging                                                                |
| `#12345` | `priority/low`    | `status/needs-triage`, `status/triaged` | —                                                             | ruleset: verify protection for dezren39/DB_CodeChallenge_VBNET                                                                  |
| `#12346` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for dezren39/EmployeeApplication_Inheritance_Java                                                    |
| `#12347` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for dezren39/FightGame                                                                               |
| `#12354` | `priority/low`    | `queue/parked`, `status/parked`         | —                                                             | ruleset: verify protection for dezren39/Final_ImageGallery_Js                                                                   |
| `#12355` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for dezren39/Final_dpope3_JAVA                                                                       |
| `#12356` | `priority/low`    | `status/needs-triage`                   | —                                                             | ruleset: verify protection for dezren39/FitnessCalc_VB.NET                                                                      |
| `#12359` | `priority/low`    | `queue/queued`, `status/needs-triage`   | —                                                             | ruleset: verify protection for dezren39/HB-DRM-free-bulk-downloader-helper                                                      |
| `#14565` | `priority/normal` | `status/blocked`                        | —                                                             | cold-store-rehydrator: private staging workflow + prod environment for Actions upload/promotion (remainder of #5767, PR #12569) |
| `#15000` | `priority/high`   | `queue/queued`, `status/in-progress`    | —                                                             | feature: publish GitHub mirrors, R2 bundles, and rehost from hosted runners                                                     |
| `#15515` | `priority/high`   | `queue/blocked`, `status/blocked`       | blockedBy: #15539,#16050                                      | main CI failure: github-backup hosted freshness (run 45794883171)                                                               |
| `#15539` | `priority/high`   | `queue/queued`, `status/blocked`        | blockedBy: #16050; blocks: #16207,#15515,#15502,#15501,#15503 | main CI failure: github-backup hosted publisher (run 45804369724)                                                               |

### 2. Cloud Infrastructure (Cloudflare, Turso, D1, Supabase, DNS) (16 open)

| Issue    | Priority          | Status / Queue                       | Native Blocking State                    | Title                                                                                                                       |
| -------- | ----------------- | ------------------------------------ | ---------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `#3860`  | `priority/normal` | `status/ready`                       | —                                        | supabase backups: staging uploads leak incomplete multipart uploads; staging never reconciled                               |
| `#5690`  | `priority/normal` | `status/blocked`                     | —                                        | design: move agent append streams (agent.events, agent.quota_records) from Supabase to Turso staging                        |
| `#5692`  | `priority/normal` | `queue/blocked`, `status/blocked`    | blockedBy: #6581                         | design: move sheet-derived domain staging + curated rows (19 tables) from Supabase to Turso                                 |
| `#6581`  | `priority/high`   | `status:in-review`                   | blocks: #5692                            | Supabase → Turso migration — merged wave plan (executes #5690–#5693)                                                        |
| `#6827`  | `priority/low`    | `status/needs-triage`                | —                                        | turso CLI: no rename and no libsql->TursoDB mode conversion — every fix is a full export/import data move                   |
| `#8807`  | `priority/normal` | `status/blocked`, `user/review`      | —                                        | Grounded search plane: AI Gateway billing decision — load ~$10 credits vs BYOK vs hold                                      |
| `#8808`  | `priority/normal` | `status/needs-triage`, `user/review` | —                                        | Registrar/DNS: per-domain classification for Drew's transfer/DNS picks (Porkbun stays the default layer)                    |
| `#8820`  | `priority/low`    | `status/needs-triage`                | —                                        | Cloudflare credential architecture — scoped tokens + Bitwarden backup (shipped — tracking home)                             |
| `#8832`  | `priority/low`    | `status/needs-triage`                | —                                        | Turso + Cloudflare idea engine — the standing idea cron (shipped — tracking home)                                           |
| `#8870`  | `priority/normal` | `status:in-review`                   | —                                        | design(P6): Turso + Cloudflare integration — DRAFT for Drew's ratification                                                  |
| `#8987`  | `priority/normal` | `status/needs-triage`                | —                                        | epic: Turso + Cloudflare integration — databases, edge, gateway, and DNS                                                    |
| `#13844` | `priority/normal` | `status:in-review`, `user/review`    | —                                        | Turso-to-D1 migration audit + programme                                                                                     |
| `#14250` | `priority/normal` | `status/blocked`                     | blockedBy: #14247; blocks: #14251,#13457 | impl(backups): mesh class-A live first light — init restic-turso-mesh, first snapshots + delta measurement (#13455 slice 3) |
| `#15503` | `priority/normal` | `queue/blocked`, `status/blocked`    | blockedBy: #15539                        | [backup-freshness] cloudflare_rehost for developing-today/code is missing (#15001)                                          |
| `#16822` | `priority/normal` | `status/needs-triage`                | —                                        | Dead Supabase pointers, owner's-call remainder from #13245: hatch-source supabase-exec tools + bws.yaml muse-dev2 entries   |
| `#16852` | `priority/normal` | `status/needs-triage`                | —                                        | small live Turso stores to D1: voice-line-ledger and notes-submissions (#14866)                                             |

### 3. Backups, Cold-Store, Mesh & Storage Program (5 open)

| Issue    | Priority          | Status / Queue                        | Native Blocking State | Title                                                                                                                                                   |
| -------- | ----------------- | ------------------------------------- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `#5451`  | `priority/normal` | `status/triaged`                      | —                     | bws.yaml mirror freshness check: periodic bws-to-sops dry-run diff                                                                                      |
| `#8833`  | `priority/low`    | `status/triaged`                      | —                     | Cold-store backup design + nightly run (shipped — tracking home)                                                                                        |
| `#8988`  | `priority/normal` | `status/triaged`                      | —                     | epic: storage program — backups, cold store, and disk headroom                                                                                          |
| `#14251` | `priority/normal` | `status/blocked`                      | blockedBy: #14250     | impl(backups): mesh class-A first restore verification — per-DB restore vs manifest (#13455 slice 4)                                                    |
| `#16304` | `priority/high`   | `queue/claimed`, `status/in-progress` | —                     | Sandbox backup watchdog FAILED on all three legs: state-backup sparse capture (58 vs 4260 files), home-backup cycle stalled, home-mirror 3.4 days stale |

### 4. Daily Maintenance, Scheduled Tasks & Hygiene Sweeps (14 open)

| Issue    | Priority          | Status / Queue                    | Native Blocking State | Title                                                                                                   |
| -------- | ----------------- | --------------------------------- | --------------------- | ------------------------------------------------------------------------------------------------------- |
| `#24`    | `priority/low`    | `status:in-review`, `user/review` | —                     | Dependency Dashboard                                                                                    |
| `#3205`  | `priority/low`    | `status/triaged`                  | —                     | Standard task: per-repo hygiene census + cleanup documentation (low priority)                           |
| `#4604`  | `priority/normal` | `status/in-progress`              | —                     | Standing sweep: git-hygiene-sweep job — publish reconciliation + idle build-artifact cleanup (tracking) |
| `#5648`  | `priority/low`    | `user/review`                     | —                     | Scheduled Suggestions — developing-today/code                                                           |
| `#8052`  | `priority/low`    | `status/needs-triage`             | —                     | Scheduled Suggestions — developing-today/code                                                           |
| `#8324`  | `priority/low`    | `status/needs-triage`             | —                     | Scheduled Suggestions — developing-today/code                                                           |
| `#8926`  | `priority/low`    | `status/needs-triage`             | —                     | Daily flake sync & config optimization                                                                  |
| `#8978`  | `priority/low`    | `status/needs-triage`             | —                     | epic: daily maintenance — recurring daily innovation & flake-sync reports                               |
| `#8979`  | `priority/low`    | `status/needs-triage`             | —                     | epic: scheduled tasks — recurring Scheduled Bolt / Palette / Suggestions reports                        |
| `#10538` | `priority/low`    | `status/triaged`, `user/review`   | —                     | Scheduled Suggestions — developing-today/code                                                           |
| `#10880` | `priority/normal` | `user/review`                     | —                     | Daily codebase innovation & maintenance                                                                 |
| `#11321` | `priority/normal` | `user/review`                     | —                     | Daily codebase innovation & maintenance                                                                 |
| `#13872` | `priority/normal` | `status/in-progress`              | —                     | AUDIT-7 Lane 1 — PR-SWEEP tracking (open PRs, 4 repos)                                                  |
| `#13919` | `priority/normal` | `status:in-review`                | —                     | Repo sweep 2026-11-23: leftovers holding unlanded or unjudged state                                     |

### 5. Repo Audits, PR Clearance & Cross-Cutting Governance (15 open)

| Issue    | Priority          | Status / Queue                      | Native Blocking State | Title                                                                                  |
| -------- | ----------------- | ----------------------------------- | --------------------- | -------------------------------------------------------------------------------------- |
| `#7297`  | `priority/low`    | `status/needs-triage`               | —                     | Unowned PR batch from branch disposition (2026-11-07)                                  |
| `#12238` | `priority/normal` | —                                   | —                     | plan: results first — priorities and order of work (2026-11-21)                        |
| `#13507` | `priority/normal` | `status/in-progress`                | —                     | Code rename: replace identifier-bound person-name identifiers with role terms          |
| `#13871` | `priority/normal` | `status/in-progress`                | —                     | Audit programme: seven-lane review of PRs, issues and designs (2026-11-23)             |
| `#13874` | `priority/low`    | `status:in-review`                  | —                     | Stray work audit: PRs and issues not tied to a design or roadmap item                  |
| `#13879` | `priority/low`    | `queue/queued`, `status:in-review`  | —                     | AUDIT-7 Lane 4 — MERGED-PR-AUDIT: merged PRs since 2026-10-23 vs their spawning issues |
| `#13938` | `priority/high`   | `status/in-progress`                | —                     | [audit7] #3805 Phase 3 remainder: lease-handoff acceptance items not in PR #10641      |
| `#13962` | `priority/normal` | —                                   | —                     | LLM plans disagreement register (PM book programme #13900)                             |
| `#14166` | `priority/high`   | `status/in-progress`, `user/review` | —                     | Open-PR clearance programme 2026-11-24: every open PR merged, fixed+merged, or tasked  |
| `#14199` | `priority/normal` | `status/blocked`                    | —                     | Complete PR #12510: bridge deployment gates                                            |
| `#14200` | `priority/normal` | `status/blocked`                    | —                     | Complete PR #12547: pin image digests and pass parity                                  |
| `#14201` | `priority/normal` | `queue/queued`, `status/blocked`    | —                     | Complete PR #12553: resolve the branch-policy evidence gap                             |
| `#14202` | `priority/normal` | `status/blocked`                    | —                     | Complete PR #12576: resolve the image metadata/attestation blocker                     |
| `#14863` | `priority/high`   | `queue/parked`, `status/parked`     | —                     | audit: open-issue graph hygiene — blockers, children, labels, splits                   |
| `#16842` | `priority/high`   | —                                   | —                     | Owner asks: what's most important work that was started but dropped never finished     |

### 6. Nix, Laptop & Local Host Operations (9 open)

| Issue    | Priority          | Status / Queue                                               | Native Blocking State | Title                                                                                                                                                         |
| -------- | ----------------- | ------------------------------------------------------------ | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `#1687`  | `priority/high`   | `queue/queued`, `user/escalated`                             | —                     | power-guard: gate UPower's critical-power hybrid-sleep behind a sustained-reading confirmation (laptop slept 2h40m on a glitched battery reading, 2026-10-28) |
| `#4167`  | `priority/low`    | `queue/parked`, `status/parked`                              | —                     | chore(deps): remove the awscli botocore/s3transfer pins once nixpkgs' awscli pairing is consistent again                                                      |
| `#5447`  | `priority/low`    | `queue/parked`, `status/parked`, `status/waiting-dependency` | —                     | chore(deps): remove the nixpkgs-25 regex-pcre pkg-config/pcre override once stock regex-pcre builds at the channel rev                                        |
| `#9521`  | `priority/normal` | `status/in-progress`, `user/review`                          | —                     | Nix cache as the content store: derivations + flakes per item (design program)                                                                                |
| `#10503` | `priority/normal` | `queue/parked`, `status/parked`                              | —                     | Daily flake sync & config optimization                                                                                                                        |
| `#10724` | `priority/normal` | `queue/parked`, `status/parked`                              | —                     | laptop keyring stays locked after daemon restart — Secret Service consumers (agy) blocked until manual unlock                                                 |
| `#12448` | `priority/normal` | —                                                            | —                     | [dezren39/darwin-nix#2047] main-broken: dezren39/darwin-nix flake packages build @f196d33 — nix build (aarch64-darwin) cai-claude-apim-proxy                  |
| `#13404` | `priority/low`    | `queue/queued`, `status:in-review`                           | —                     | Self-hosted Desktop Commander MCP endpoint (OAuth 2.1 front door, laptop bridge)                                                                              |
| `#16568` | `priority/normal` | `status/in-progress`                                         | —                     | Daily flake sync & config optimization                                                                                                                        |

### 7. Secrets Plane, Broker TLS & Cross-Cutting Design Register (8 open)

| Issue    | Priority          | Status / Queue                    | Native Blocking State                                        | Title                                                                                                             |
| -------- | ----------------- | --------------------------------- | ------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------- |
| `#13948` | `priority/high`   | `status:in-review`                | blocks: #13950                                               | design: secrets plane — delta refresh, broker peer sync, dual-store puts                                          |
| `#14403` | `priority/normal` | `status/blocked`                  | blockedBy: #9155,#13685; staleClosed: #14400; blocks: #14404 | broker-tls BT-5: secrets broker Phase 1 — TLS server auth on the off-host leg, self-independent renewal (M4)      |
| `#14404` | `priority/normal` | `queue/blocked`, `status/blocked` | blockedBy: #14403; blocks: #14405                            | broker-tls BT-6: Phase 2 across brokers — optional client certs, identity logging, cert-token pairing census      |
| `#14405` | `priority/normal` | `queue/blocked`, `status/blocked` | blockedBy: #14404                                            | broker-tls BT-7: Phase 3 across brokers — required client certs on TCP legs, failure-matrix tests, rollback drill |
| `#16958` | `priority/high`   | `status/needs-triage`             | blockedBy: #16762                                            | dispatch probe: dispatch.security.cab public path DOWN                                                            |
| `#17140` | `priority/high`   | —                                 | —                                                            | Secrets plane: wire 1Password in as a backup resolution path + provision it on every seat from the beginning      |
| `#17141` | `priority/high`   | —                                 | —                                                            | Secrets plane: build the Cloudflare secrets tier and order both chains local → Cloudflare → laptop                |
| `#17142` | `priority/high`   | —                                 | —                                                            | Secrets plane: multi-source check-and-sync — reconcile runs from multiple seats/sources, not only the laptop      |

### 8. Platform Transports, Providers, Quota & General Infra (13 open)

| Issue    | Priority          | Status / Queue                    | Native Blocking State        | Title                                                                                                                                                  |
| -------- | ----------------- | --------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `#3150`  | `priority/normal` | `status/parked`                   | —                            | investigate(routing): uncensored fallback lane (Sable) for content-policy rejections — long-term topic                                                 |
| `#7011`  | `priority/normal` | `queue/parked`, `status/parked`   | —                            | investigate: CPU/memory load over time + parallelism sweet spot on the sandbox VM                                                                      |
| `#8976`  | `priority/high`   | `status/needs-triage`             | —                            | epic: main-broken — main-branch CI failure reports                                                                                                     |
| `#11020` | `priority/normal` | `queue/blocked`, `status/blocked` | —                            | quota-recorder: units still vanish mid-boot — #6148 restore block only heals at init, switch activations wipe the /etc copies with no mid-boot restore |
| `#13677` | `priority/normal` | `status:in-review`                | —                            | Wire the untapped free providers: commandcode flip, SambaNova, Kilo, LongCat, NVIDIA completion, OpenAI data-sharing, EXAONE rotation, free-first pass |
| `#13910` | `priority/low`    | `status/needs-info`               | —                            | Lab: aggregate AliExpress purchase history into a hardware inventory                                                                                   |
| `#13920` | `priority/normal` | `status/blocked`                  | —                            | Lab: switches — complete the inventory, then integrate and rack                                                                                        |
| `#13926` | `priority/normal` | —                                 | —                            | epic: Multi-transport reach — any protocol as a carrier                                                                                                |
| `#13929` | `priority/normal` | `status/triaged`                  | —                            | design: transport adapter contract — declarations, levels, asymmetric routing (multi-transport head)                                                   |
| `#13984` | `priority/normal` | `status/needs-review`             | —                            | OpenClaw: Slack + WhatsApp channels and heartbeat delivery still unverified (remainder of #1029, bot-closed by #9423)                                  |
| `#14524` | `priority/low`    | `queue/parked`                    | —                            | 9378 after-measure (2026-12-10): before/after burn-by-hour for the time-of-day window switch                                                           |
| `#16762` | `priority/high`   | `status/needs-triage`             | blocks: #16904,#14060,#16958 | Queue transport incident: repo-queue broker unreachable since 2026-11-29T12:15:42Z                                                                     |
| `#16913` | `priority/high`   | `status/needs-triage`             | —                            | Antigravity ACP door: upstream refuses generation — AI credits balance too low                                                                         |
