# The ID idea inventory: every recorded idea, its dependencies, and the priority order

_ Phase 0 of the ID research fan-out, executed 2026-12-02 under [#18437](https://github.com/developing-today/code/issues/18437). The commissioning prompt is the dated record [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). The inventory itself is the machine-readable companion file [`idea-inventory.toml`](idea-inventory.toml) in this directory. This chapter is the human read: how the inventory was built, the dependency graph, the priority order and its rule, and the gap pass._

_Phase 2 update, 2026-12-03: all nine Phase 1 tracks have landed and the inventory now holds 527 entries (IDEA-0001..IDEA-0529). The aggregation record — consolidated counts, the rebuilt dependency graph and priority order, and the deduped candidate-filing list — is the dated record [`doc/2026-12-03_id-research-phase2-aggregation.md`](../../../../doc/2026-12-03_id-research-phase2-aggregation.md)._

## What this is

The ID programme has been designing in public for two months: dated design records, book chapters, code comments, and over a hundred open issues. The ideas were all recorded _somewhere_, but nowhere together — so nobody could answer "what do we think we should build, in what order, and what depends on what?" This inventory is that answer's first edition. It expands the collection this research section already kept (the theme chapters, the issue routes in [Route each open issue to its next proof](roadmap-routing.md), the [Current ID issue map](current-issue-map.md)) into a single structured list with stable IDs; it does not replace those chapters, and where they disagree with a one-line inventory statement, the chapter's fuller text wins.

**The counts.** Six mining shards extracted **512 candidate entries**: the book's research chapters (115), the book's other chapters (105), the dated `doc/` records plus `pkgs/id` architecture/TODO/roadmap sources (140), code-level future work in `pkgs/id` (74), all open ID issues clustered by idea (66 entries covering 113 unique open issues), and closed ID issues carrying a rejection, deferral or remainder (13, from a full enumeration of 1,705 closed `app/id` issues). Cross-shard duplicates of the same idea were merged (67 absorptions; a merged entry keeps every source). The result is **457 canonical entries**: 21 foundations, 34 programmes, 393 items, and 9 set-asides — plus 16 gap-pass entries marked inferred (below). Status at mining time: 67 entries are carried by at least one open issue, 365 rest on documents and code alone (no issue), 9 are set-asides, 16 are inferred.

**Method notes and limits.** Mining was read-only and source-faithful: every entry names its source (file, issue, or code location) in the TOML. The book's `tutorials/` folder was checked and states no future work — its content is shipped behaviour, so it contributed no entries. `pkgs/id/TODO.md` was mined but its entries keep their "(TODO.md: idle-planning source)" flag in the source field, per that file's own warning. Area and tier fields were assigned by a stated heuristic (keyword classification over title and statement; foundations hand-picked from the dependency structure) — they are a first sort, not a judgement, and Phase 2 of the fan-out is expected to refine them. `depends_on` and `unblocks` carry the miners' recorded hints verbatim; the graph below is the curated read of them.

## The dependency graph

Read at cluster level, the inventory's dependency direction is consistent across every shard:

```text
planes model ──► signed-record substrate ──► reconstruction-as-admission ──► capability model
      │                    │                            │                        │
      │                    ▼                            ▼                        ▼
      │              store ports ──► store admission pipeline ──► store backends (redb/Turso/D1/IndexedDB/Postgres/NATS…)
      │                    │                            │                        │
      ▼                    ▼                            ▼                        ▼
 namespace ──► sync handshake ──► writer sets ──► trust views ──► discovery/registry ──► apps on one graph
                        │              │               │                 │
                        ▼              ▼               ▼                 ▼
                 transports    graph query      knowledge layer    program ecosystem
                        │      (SQL/PGQ, Falcor)      │                 │
                        ▼              │               ▼                 ▼
                 hosted editions ◄── residency/jurisdiction      shells & clients
                        │
                        ▼
                 economy (currencies, grants, metering) — anchored to capabilities + ledger throughout
```

The load-bearing chains, with their inventory IDs:

- **Authority chain.** [IDEA-0012](idea-inventory.toml) (model the peer, link, storage, tier and namespace planes independently) frames everything. [IDEA-0017](idea-inventory.toml) (the signed-record substrate slice, #9106) is the walking skeleton; [IDEA-0006](idea-inventory.toml) (reconstruction is admission — a node admits only what it can reconstruct and verify) is the invariant the substrate serves. The capability line — [IDEA-0001](idea-inventory.toml) (requested vs discovered-used sets), attenuation, ceilings, [IDEA-0004](idea-inventory.toml) (the provider registry and declaration lifecycle) — is what every guest effect, agent action and provider grant is bounded by.
- **Storage chain.** [IDEA-0014](idea-inventory.toml) (store ports stay separate per store kind; an adapter serves one port or says unsupported) is the boundary; [IDEA-0007](idea-inventory.toml) (the store lifecycle-hooks and admission pipeline, #10192) is the live blocker the book already names as the ID tier's dependency root — it gates the Turso row-layer backend, the browser adapter, and the adapter conformance work. [IDEA-0011](idea-inventory.toml) (adopt the IndexedDB request-batch profile) unlocks the browser store and its proof family.
- **Sync and trust chain.** [IDEA-0013](idea-inventory.toml) (one `/id-sync/1` handshake with a range-store seam) underlies replication; [IDEA-0008](idea-inventory.toml) (writer sets v2 — view-as-object, set algebra) on top of [IDEA-0005](idea-inventory.toml) (accept-all ingest, writer-set views as the trust model) is the federation trust foundation; discovery, registry and the knowledge layer all read through it.
- **Addressing chain.** [IDEA-0019](idea-inventory.toml) (the `id://` URI scheme), [IDEA-0009](idea-inventory.toml) (the namespace resolution contract) and [IDEA-0016](idea-inventory.toml) (one receipt contract for all artifacts) are the naming/evidence layer apps and discovery share.
- **Runtime chain.** [IDEA-0010](idea-inventory.toml) (pin the guest/library profile, #5955) is the profile every app proof replays against; [IDEA-0002](idea-inventory.toml) (ID core v1: app model and minimum capabilities) states the smallest honest platform. [IDEA-0018](idea-inventory.toml) (the knowledge layer: stable notes, signed revisions, typed links) is the first big consumer and the prerequisite of the importers, export, and the "ID apps on one graph" epic.
- **Sovereignty chain.** [IDEA-0020](idea-inventory.toml) (the residency framework — declarations, evidence, enforcement) cuts across storage, sync and hosting: jurisdiction-partitioned stores, fenced migration, and shared-world residency all hang off it.
- **Acceptance capstone.** [IDEA-0021](idea-inventory.toml) (the peer/hosted equivalence fixture — identical signed inputs, policy snapshot and causal cut must produce identical accepted event IDs, projections and refusal classes on any backend) is the programme's master acceptance case; a large share of the item tier is, directly or indirectly, evidence for or against it.

## The priority order

**The ordering rule.** Sort by tier, then by dependency depth, then by leverage:

1. **Tier 1 — foundations first**: an entry is a foundation when many other entries' `depends_on` chains pass through it or when the book's own records name it a dependency root. Foundations are ordered among themselves by the chains above (framing → substrate → authority → storage → sync/trust → addressing → runtime → sovereignty → acceptance).
2. **Tier 2 — programmes next**: multi-slice design lines and epics, ordered by how much of the item tier they organise.
3. **Tier 3 — items**: single features, fixes, proofs and questions, worked as their programmes and foundations allow.
4. **Tier 4 — set-asides last**: recorded rejections, deferrals and duplicates. They stay in the inventory so the ideas are never re-mined as new; each carries its disposition and the ruling that set it aside.

Within a tier, an item that unblocks an open issue outranks one that rests on documents alone; a correctness defect outranks a feature of the same size.

**Tier 1 — the foundations, in order:**

| Order | ID        | Foundation                                                          |
| ----- | --------- | ------------------------------------------------------------------- |
| 1     | IDEA-0012 | Model peer, link, storage, tier and namespace planes independently  |
| 2     | IDEA-0017 | Signed-record substrate end-to-end slice (#9106)                    |
| 3     | IDEA-0006 | Reconstruction is admission                                         |
| 4     | IDEA-0001 | Capability model: requested vs discovered-used sets                 |
| 5     | IDEA-0004 | The provider registry and declaration lifecycle                     |
| 6     | IDEA-0014 | Store port boundaries: separate ports per store kind, no flattening |
| 7     | IDEA-0007 | Store abstraction: lifecycle hooks and admission pipeline (#10192)  |
| 8     | IDEA-0011 | Adopt the IndexedDB request-batch profile                           |
| 9     | IDEA-0010 | Pin the guest/library profile (#5955)                               |
| 10    | IDEA-0013 | One /id-sync/1 handshake with range-store seam                      |
| 11    | IDEA-0005 | Accept-all ingest with writer-set views as the trust model          |
| 12    | IDEA-0008 | Writer sets v2: view-as-object and set algebra                      |
| 13    | IDEA-0019 | The id:// URI scheme                                                |
| 14    | IDEA-0009 | Namespace resolution contract                                       |
| 15    | IDEA-0016 | One receipt contract for all artifacts                              |
| 16    | IDEA-0003 | SQL/PGQ graph query as a capability boundary                        |
| 17    | IDEA-0015 | Falcor-style path-set navigation                                    |
| 18    | IDEA-0018 | Knowledge layer: stable notes, signed revisions, typed links        |
| 19    | IDEA-0002 | ID core v1: app model and minimum capabilities                      |
| 20    | IDEA-0020 | Residency framework: declarations, evidence, enforcement            |
| 21    | IDEA-0021 | Peer/hosted equivalence fixture                                     |

**Tier 2 — the programmes** (IDEA-0022…IDEA-0055 in the TOML): the first provider family; the OCapN/keyhive decentralised-capabilities direction; the speech capability family; hosted worlds and always-on hosting; the SAML IdP chain and our own OIDC/SAML/SSO provider; shells v2 and the native TUI/GUI lines; ID apps on one graph; the Turso EventStoreBackend port; Roc-defined multiplayer worlds; staged store decomposition; the adapter certification pack; hot-world sharding; the scale programme and the #5685 tiered-CI system; spill v2; the grant lifecycle system; discovery/registry/federation v1; the program ecosystem ladder (share/fork → gallery → open discovery); currencies v1 and production currencies; market and escrow; metered fuel budgets; jurisdiction fenced migration and partitioned hosted worlds; the Cloudflare hosted edition; the DoS/benchmark programme; group encryption long-term; and the product lines held behind named triggers.

**Tier 4 — the set-asides** (IDEA-0433…IDEA-0441): the per-user Turso rehome (superseded by the 2026-11-26 per-tenant D1 ruling; successor #15538), the P8.1 time-and-witnesses designs (rejected by the 2026-11-03 ruling on #802 — causal-validity-only is permanent Phase 8 scope), and six duplicate filings whose canonical issues carry the work (#4071, #4455, #3187, #16019, #14270, #14272), plus two rejected-as-unmeasurable/unsupported items (#3438, #1401). One further deferral sits in the item tier because its parent feature landed: the SSH-over-iroh UDP-denied fallback transport choice (the #785 remainder), which still awaits its A/B/C decision.

## The gap pass — implied but never stated

Sixteen entries (IDEA-0442…IDEA-0457, `status = "inferred"`) state ideas the corpus implies but nowhere records — most of them surfaced by reading the corpus against the fan-out prompt's research tracks:

- **Storage breadth the corpus gestures at but never names**: GraphBLAS-class graph analytics (IDEA-0442), Redpanda as a graph-change feed (IDEA-0443 — the corpus has the NATS adapter but not its log-store sibling), and Parquet/S3 object-bucket backends (IDEA-0444). The store-port design (IDEA-0014) makes all three cheap to try; none had an entry.
- **The Rust Falcor check** (IDEA-0445): the corpus designs Falcor-style navigation (IDEA-0015) without ever evaluating the existing Rust implementation the prompt names.
- **Drew's platform-contract layer**: the corpus has capability ceilings, change diffs and permission UX, but never states the _requirement expression language_ (required/optional, all-of/any-of, preference-ordered — IDEA-0446), the _specialization declaration + client pre-flight_ that tells a client before connecting whether a world behaves differently on its platform (IDEA-0447), or the _declared purity-level taxonomy_ for apps (IDEA-0451). These three are the contract half of several recorded designs.
- **The two-process terminal platform** (IDEA-0448): Kitty graphics work exists in the shell, but the companion-process split (terminal renders; a local-or-remote companion holds engine/DLL access) is nowhere stated.
- **The graph-native journal and blob objects** (IDEA-0449, IDEA-0450): journal replication and blob GC exist; the journal-as-linked-list contract for app logs (starting ID, latest ID, forgery-resistant next link) and the blob-object model (hash metadata, successor links) do not.
- **The starter library as conformance suite** (IDEA-0452): six playbook apps exist, but the deliberate library — calculators, calendars, a few dozen classic games — as the platform's conformance instrument is unstated, as are further fantasy consoles beyond the Pico-8 reference point (IDEA-0453).
- **Protocol surface audits and hosting shapes**: the REST/WebSocket/GraphQL audit with latency budgets (IDEA-0454), the packaged ticket-based friend-hosting flow (IDEA-0455), time-travel debugging from journals (IDEA-0456), and the ECS execution model for very large simulations (IDEA-0457).

## Keeping this inventory live

- **IDs are stable.** Never renumber. New ideas append at the end with the next free `IDEA-####`.
- **One entry per idea.** When work files an issue for an entry, add the number to its `issues` list; when a PR must reference an idea whose issue does not exist yet, reference the `IDEA-####` ID and replace it when the issue is filed (the placeholder protocol in [#18437](https://github.com/developing-today/code/issues/18437)).
- **Status moves, entries don't die.** An entry whose idea lands becomes `status = "landed"` with the landing PR in its sources; a rejected idea becomes a set-aside with the ruling recorded — it is never deleted, so it is never re-mined as new.
- **Phase 2 refines.** The fan-out's aggregation phase merges this inventory with the Phase 1 research findings, files the missing issues for actionable entries, and re-derives tiers and the graph from the enlarged set. Until then, this chapter's order is the working order.

## Change log

- 2026-12-02 — created: Phase 0 inventory (457 entries) from the six-shard corpus mine, with the dependency graph, the priority order and its rule, and the 16-entry gap pass. Refs #18437.
