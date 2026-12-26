# Research-Inventory Triage — Worlds & Runtime Part 2: ECS, Sharding, Scale, & Limits

- **Snapshot commit**: `d1e7f23763b0c44ba2925e671ee868f507f3840c`
- **Generated (UTC)**: `2026-12-09T21:49:10Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `worlds-and-runtime` + `operations` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0034`, `IDEA-0035`, `IDEA-0249`, `IDEA-0271`, `IDEA-0457`, `IDEA-0538`, `IDEA-0549`, `IDEA-0586`, `IDEA-0587`, `IDEA-0628`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21542`, `#18847`, `#13088`, `#10697`, `#6281`, `#6304–#6307`) and `pkgs/id/crates/id-caps/src/account_quota.rs:21`, `pkgs/id/crates/id-worlds/src/world_hub.rs`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                                                        |
| ----------- | ---- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `IDEA-0034` | 2    | **Clustered -> Packet W2-A** | Hot-world sharding escalation ladder beyond one Durable Object (shed non-actor work, topic partition, regional sibling shards, native spill, hierarchical aggregation).        |
| `IDEA-0035` | 2    | **Clustered -> Packet W2-B** | Scale programme 10x/100x measured limits table (`#13088` 100x feasibility behind `#6281` -> `#6304–#6307`).                                                                    |
| `IDEA-0249` | 3    | **Clustered -> Packet W2-C** | Aggregate per-account quota across all of an account's worlds at the hub (`account_quota.rs:21`).                                                                              |
| `IDEA-0271` | 3    | **Clustered -> Packet W2-B** | Resolve 256-participant `WorldLimits` cap conflict against 10x (320) / 100x (3,200) tier targets (align with `#21542` `max_concurrent_sessions` vs `max_active_capabilities`). |
| `IDEA-0457` | 3    | **Deduped -> open `#21542`** | ECS execution model for large simulations with interest management is tracked by `#21542`.                                                                                     |
| `IDEA-0538` | 2    | **Deduped -> open `#21542`** | ECS as a rebuildable projection of the world graph with interest management is tracked by `#21542`.                                                                            |
| `IDEA-0549` | 2    | **Deduped -> open `#21542`** | Spatial/graph interest management, chunked zone/instance handoff, and relevance-tiered delta replication is verbatim `#21542`.                                                 |
| `IDEA-0586` | 2    | **Deduped -> open `#21542`** | Two-plane ECS/Graph decoupling (hot `bevy_ecs` ticks + async group-committed boundary events) is verbatim `#21542`.                                                            |
| `IDEA-0587` | 3    | **Deduped -> open `#21542`** | Multi-bot ECS & Kitty companion benchmark harness (100/500/1000/2500 clients + flash-crowd SLO suite) is verbatim `#21542`.                                                    |
| `IDEA-0628` | 3    | **Clustered -> Packet W2-C** | File-descriptor hygiene, lazy `FileJournal` FD pooling, `LimitNOFILE=65536`, and `RLIMIT_NOFILE` startup guard in `id serve` (`world_hub.rs`).                                 |

## 2. Issue-Ready Packets

### Packet W2-A: Hot-world sharding escalation ladder beyond a single Durable Object

- **Proposed title**: `design(id-worlds): specify hot-world sharding escalation ladder (topic partition, regional sibling shards, native spill, hierarchical aggregation)`
- **Covers**: `IDEA-0034`
- **Problem statement**: When a single world outgrows one Durable Object or host core, operators need a concrete, tested escalation ladder (shedding non-actor work -> topic partitioning -> regional sibling shard-worlds -> native node spill -> hierarchical aggregation) rather than ad-hoc manual splits.
- **Dedupe evidence**: `#21542` covers single-world zone/instance handoff; the Durable Object -> native-spill -> hierarchical-aggregation escalation ladder is un-issued.
- **Acceptance sketch**:
  1. Specify escalation triggers, state handoff invariants, and failure-isolation bounds for each rung.
  2. Prototype topic-partition + regional sibling shard routing with a load-shedding test.

### Packet W2-B: Scale programme 10x/100x measured limits table and 256-participant cap resolution

- **Proposed title**: `perf(id-worlds): complete 10x/100x scale limits run (#13088) and reconcile 256-participant cap with session/capability split`
- **Covers**: `IDEA-0035`, `IDEA-0271`
- **Problem statement**: `WorldLimits` hard-caps participants at 256 while the 10x/100x scale tiers require 320 and 3,200 members, blocking `#13088` 100x feasibility and the published measured limits table.
- **Dedupe evidence**: `#18847` covers the six-cliff load-test programme and `#21542` separates `max_concurrent_sessions` from `max_active_capabilities`; reconciling `WorldLimits` and closing `#13088` with the published 1x/10x/100x limits table remains open.
- **Acceptance sketch**:
  1. Update `WorldLimits` to split concurrent sessions from active capabilities (unblocking 320/3,200-member tiers).
  2. Run the seeded 1x/10x/100x generator and publish the verified measured limits table.

### Packet W2-C: Hub-wide per-account quota aggregation and `FileJournal` FD hygiene / `RLIMIT_NOFILE` guard

- **Proposed title**: `feat(id-worlds,id-caps): aggregate hub-wide per-account quotas and add lazy FileJournal FD pooling with RLIMIT_NOFILE startup guard`
- **Covers**: `IDEA-0249`, `IDEA-0628`
- **Problem statement**: `account_quota.rs:21` charges quotas only per-sandbox without aggregating one account budget across all of an account's worlds at the hub, and `world_hub.rs` holds open `FileJournal` FDs for quiescent worlds without lazy reopen or an `RLIMIT_NOFILE` startup guard.
- **Dedupe evidence**: Checked open `id-worlds`/`id-caps` issues; neither hub-wide account quota aggregation nor lazy `FileJournal` FD pooling / `RLIMIT_NOFILE` guard is filed.
- **Acceptance sketch**:
  1. Aggregate per-account invocation/resource budgets across all worlds hosted on a hub in `account_quota.rs`.
  2. Close quiescent `FileJournal` FDs with lazy reopen on write, set `LimitNOFILE=65536` in service units, and fail/warn cleanly on insufficient `RLIMIT_NOFILE` at `id serve` startup.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0034` | 2 | **Clustered -> Packet W2-A** | Hot-world sharding escalation ladder beyond one Durable Object (shed non-actor work, topic partition, regional sibling shards, native spill, hierarchical aggregation). |
     | `IDEA-0035` | 2 | **Clustered -> Packet W2-B** | Scale programme 10x/100x measured limits table (`#13088` 100x feasibility behind `#6281` -> `#6304–#6307`). |
     | `IDEA-0249` | 3 | **Clustered -> Packet W2-C** | Aggregate per-account quota across all of an account's worlds at the hub (`account_quota.rs:21`). |
     | `IDEA-0271` | 3 | **Clustered -> Packet W2-B** | Resolve 256-participant `WorldLimits` cap conflict against 10x (320) / 100x (3,200) tier targets (align with `#21542` `max_concurrent_sessions` vs `max_active_capabilities`). |
     | `IDEA-0457` | 3 | **Deduped -> open `#21542`** | ECS execution model for large simulations with interest management is tracked by `#21542`. |
     | `IDEA-0538` | 2 | **Deduped -> open `#21542`** | ECS as a rebuildable projection of the world graph with interest management is tracked by `#21542`. |
     | `IDEA-0549` | 2 | **Deduped -> open `#21542`** | Spatial/graph interest management, chunked zone/instance handoff, and relevance-tiered delta replication is verbatim `#21542`. |
     | `IDEA-0586` | 2 | **Deduped -> open `#21542`** | Two-plane ECS/Graph decoupling (hot `bevy_ecs` ticks + async group-committed boundary events) is verbatim `#21542`. |
     | `IDEA-0587` | 3 | **Deduped -> open `#21542`** | Multi-bot ECS & Kitty companion benchmark harness (100/500/1000/2500 clients + flash-crowd SLO suite) is verbatim `#21542`. |
     | `IDEA-0628` | 3 | **Clustered -> Packet W2-C** | File-descriptor hygiene, lazy `FileJournal` FD pooling, `LimitNOFILE=65536`, and `RLIMIT_NOFILE` startup guard in `id serve` (`world_hub.rs`). |
