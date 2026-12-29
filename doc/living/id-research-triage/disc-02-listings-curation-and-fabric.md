# Research-Inventory Triage — Discovery Part 2: Listings, Curation, & Zero-Monopoly Fabric

- **Snapshot commit**: `84deec1545dadd99c6b1932c19aba97748c154fe`
- **Generated (UTC)**: `2026-12-09T20:25:03Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 8 un-issued `discovery` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0381`, `IDEA-0383`, `IDEA-0384`, `IDEA-0512`, `IDEA-0562`, `IDEA-0623`, `IDEA-0629`, `IDEA-0645`).
- **Dedupe evidence**: Checked live GitHub issues (`#21508`, `#21470`, `#6277`, closed `#10712`) and `pkgs/id/crates/id-cli/src/app_manifest.rs:89`, `pkgs/id/crates/id-worlds/src/program_bundle.rs`, `pkgs/id/crates/id-caps/src/cap_diff.rs`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (`8fd43d7f89`, 2026-12-27):** Core `id-sync` discovery listing and herd-proof namespace resolution modules tracked in Packets **D2-B** and **D2-C** have landed in `pkgs/id/`:
>
> - **Packet D2-B (`IDEA-0629`, `#22006`):** Herd-proof namespace refresh (`REFRESH_CENTRE_PER_MILLE`, `JITTER_PER_MILLE`, `refresh_at`, `Flight`, `Singleflight`, `Staleness`, `OfflineAnswer`, `Verified`, `offline_answer`, `MAX_SNAPSHOT_BYTES`, `SNAPSHOT_VERSION`, `NamespaceSnapshot`) has landed in `pkgs/id/crates/id-sync/src/namespace_refresh.rs` (529 lines), paired with the resolver front (`ResolverFront`, `Lookup`, `Fetched`, `Answer`, `Completion`, `name_key`) in `pkgs/id/crates/id-sync/src/namespace_front.rs` (425 lines) and bounded negative cache in `pkgs/id/crates/id-sync/src/negative_cache.rs` (341 lines). Four-layer zero-monopoly discovery fabric composition (`IDEA-0645`) remains open.
> - **Packet D2-C (`IDEA-0512`, `#18855`):** Signed world/app discovery announcements (`Announcement`, `SignedAnnouncement`, `Occupancy`, `Visibility`, `Subject`, `validate`, `validate_at`, `sign`, `verify`) and verified listing views (`Listing`, `ListingSource`, `ListingSubject`, `ListingFacts`, `ListingRefusal`, `verify_listing`) have landed in `pkgs/id/crates/id-sync/src/announcement.rs` (772 lines) and `pkgs/id/crates/id-sync/src/listing.rs` (419 lines), backed by property tests in `pkgs/id/crates/id-sync/tests/listing_proptest.rs` (285 lines). Discovery v4 §9 follow-ons (`IDEA-0381`) and arithmetic v1 recommendations (`IDEA-0384`) remain open.
> - **Remaining scope:** Packets **D2-A** (`IDEA-0623` remix purity-delta re-certification) and **D2-D** (`IDEA-0383` manifest execution/confinement) remain open, and the corrupted trailing indented duplicate accounting table from the initial export has been removed.

## 1. Entry Accounting Table (8 Entries)

| Entry ID    | Tier | Disposition                                 | Target Packet / Existing Issue / Reason                                                                                                                                  |
| ----------- | ---- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `IDEA-0381` | 3    | **Clustered -> Packet D2-C**                | Discovery v4 follow-ons (§9): default subscription budgets, attestation object format, local reputation computation, hosted delist-transparency practice.                |
| `IDEA-0383` | 3    | **Clustered -> Packet D2-D**                | Execute and bind discovered apps (`resources.files`, `program.source`, declared route confinement in `app_manifest.rs:89`).                                              |
| `IDEA-0384` | 3    | **Clustered -> Packet D2-C**                | ID recommendations across all object types (arithmetic v1: signed edges, recency/diversity shaping, popularity cap, hard privacy opt-outs).                              |
| `IDEA-0512` | 2    | **Clustered -> Packet D2-C**                | Signed content-addressed world/app listing records any host may mirror, with strict private-world non-disclosure rule.                                                   |
| `IDEA-0562` | 3    | **Deduped -> open `#21508` (and `#21470`)** | Jini-leased namespace bindings, UTS #39 confusable guards, anti-squatting, and forkable dispute trails are verbatim `#21508` / `#21470`.                                 |
| `IDEA-0623` | 3    | **Clustered -> Packet D2-A**                | Remix purity-delta re-certification and zero-trust-inheritance gate (`program_bundle.rs` + `cap_diff.rs`).                                                               |
| `IDEA-0629` | 2    | **Clustered -> Packet D2-B**                | Thundering-herd-proof namespace resolution (immutable signed snapshots, +/-20% jittered leases, singleflight coalescing, <=16 MiB negative LRU, local petname immunity). |
| `IDEA-0645` | 2    | **Clustered -> Packet D2-B**                | Four-layer zero-monopoly cross-namespace discovery fabric (petnames/friends, DHT+pkarr, public iroh-gossip freshness, competing federated registries).                   |

## 2. Issue-Ready Packets

### Packet D2-A: Remix purity-delta re-certification and zero-trust-inheritance gate

- **Proposed title**: `feat(id-worlds,id-caps): enforce remix purity-delta whole-closure re-certification and zero-trust-inheritance gate`
- **Covers**: `IDEA-0623`
- **Problem statement**: Forking or remixing a program must never silently inherit upstream publisher signatures or user capability baselines; `program_bundle.rs` lineage and `cap_diff.rs` pre-flight notices need mandatory whole-closure `used_caps` re-certification surfacing purity-level deltas.
- **Dedupe evidence**: Checked open capability/bundle issues; no open issue owns remix purity-delta re-certification or zero-trust-inheritance gating.
- **Acceptance sketch**:
  1. Strip upstream publisher signatures and require whole-closure `used_caps` re-certification on fork/remix in `program_bundle.rs`.
  2. Surface purity-level deltas explicitly in `cap_diff.rs` pre-flight output with regression tests.

### Packet D2-B: Thundering-herd-proof namespace resolution and four-layer zero-monopoly discovery fabric

- **Proposed title**: `feat(id-store,id-sync): build thundering-herd-proof namespace resolution and four-layer zero-monopoly discovery fabric`
- **Covers**: `IDEA-0629`, `IDEA-0645`
- **Problem statement**: Namespace resolution needs immutable signed snapshot distribution, +/-20% jittered lease refresh, hub singleflight coalescing, bounded (`<=16 MiB`) negative LRU caching, and offline local-petname fallback with staleness badges — integrated into the four-layer zero-monopoly discovery fabric (local petnames/friends, DHT+pkarr, public iroh-gossip freshness, competing curated registries).
- **Dedupe evidence**: `#21508` owns petname/upstream resolver semantics and anti-hijack diffing, while `#10712` (closed) shipped the registry endpoint; neither owns thundering-herd snapshot/singleflight/negative-LRU resilience or the unified four-layer fabric composition.
- **Acceptance sketch**:
  1. Add signed snapshot blob fetch, +/-20% jittered lease refresh, singleflight coalescing, and bounded (`<=16 MiB`) negative cache to `namespace_registry.rs` / `registry.rs`.
  2. Compose all four discovery layers with offline local-petname immunity and explicit staleness badges.

### Packet D2-C: Signed world/app listing records, discovery v4 follow-ons, and arithmetic v1 recommendations

- **Proposed title**: `feat(id): implement signed world/app listing records, discovery v4 budgets/attestations, and arithmetic v1 recommendations`
- **Covers**: `IDEA-0512`, `IDEA-0381`, `IDEA-0384`
- **Problem statement**: Decentralized discovery needs signed content-addressed world/app listing records with a strict private-world non-disclosure invariant, concrete discovery v4 follow-ons (default subscription budgets, attestation object format, local reputation computation, hosted delist-transparency), and arithmetic v1 recommendations (signed edges, recency/diversity shaping, popularity cap, hard privacy opt-outs).
- **Dedupe evidence**: Checked `#6277` and open discovery issues; `IDEA-0512` is marked `open-issue` gap in inventory with no linked issue number, and neither v4 §9 follow-ons nor arithmetic recommendations have open issues.
- **Acceptance sketch**:
  1. Define signed content-addressed listing and attestation schemas with negative tests proving private worlds never leak.
  2. Implement default subscription budgets and arithmetic v1 recommendation scoring with popularity caps and privacy opt-out tests.

### Packet D2-D: Execute and bind discovered app manifests (`resources.files`, `program.source`, route confinement)

- **Proposed title**: `feat(id-cli,id-worlds): execute and bind discovered app manifests (resources.files, program.source, route confinement)`
- **Covers**: `IDEA-0383`
- **Problem statement**: `pkgs/id/crates/id-cli/src/app_manifest.rs:89` parses discovered app manifests but no code yet reads `resources.files`, executes `program.source`, or binds declared routes under confinement.
- **Dedupe evidence**: Checked open CLI/app issues; no open issue owns executing and confining discovered app manifests from `app_manifest.rs:89`.
- **Acceptance sketch**:
  1. Wire `resources.files` loading, confined `program.source` execution, and declared route binding from `app_manifest.rs`.
  2. Add confinement tests proving undeclared routes or file paths outside `resources.files` fail closed.
