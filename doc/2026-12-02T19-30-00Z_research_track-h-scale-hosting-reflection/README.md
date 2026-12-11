# Track H Research: Scale Cliffs, Portable Multi-Shape Hosting, and the First Long-Horizon Routine-User Reflection Memo

- **Programme:** ID Project Research Fan-Out (`developing-today/code#18437`, `PROMPT.md` §0 & §Phase 1 Track H)
- **Target Repo Path:** `doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md` (`Refs #18437`)
- **Authored:** `2026-12-02`
- **Source Baseline:** `developing-today/code` `main` inspected read-only via GitHub API on `2026-12-02` (post-PR `#18429` multiplatform suite, post-PR `#18442` Phase 0 `idea-inventory.toml` with 457 entries `IDEA-0001..IDEA-0457`, and post-PR `#18459` 100× limits-table update), plus live-fetched external primary specifications and pricing/benchmark data verified `2026-12-02`.
- **Builds On (No Duplication):** [`pkgs/id/book/research/scale.md`](https://github.com/developing-today/code/blob/main/pkgs/id/book/research/scale.md), [`research-measurement.md`](https://github.com/developing-today/code/blob/main/pkgs/id/book/research/research-measurement.md), [`research-operations.md`](https://github.com/developing-today/code/blob/main/pkgs/id/book/research/research-operations.md), [`federation.md`](https://github.com/developing-today/code/blob/main/pkgs/id/book/research/federation.md), [`design/scale-hardening.md`](https://github.com/developing-today/code/blob/main/pkgs/id/book/design/scale-hardening.md), [`design/hosted-editions.md`](https://github.com/developing-today/code/blob/main/pkgs/id/book/design/hosted-editions.md), [`operations/services.md`](https://github.com/developing-today/code/blob/main/pkgs/id/book/operations/services.md), [`operations/backup-and-restore.md`](https://github.com/developing-today/code/blob/main/pkgs/id/book/operations/backup-and-restore.md), [`doc/2026-11-23T07-53-00Z_design_scale_perf_stress_v1/`](https://github.com/developing-today/code/blob/main/doc/2026-11-23T07-53-00Z_design_scale_perf_stress_v1/2026-11-23T07-53-00Z_design_scale_perf_stress_v1.md), [`doc/2026-11-16_design_id6283_hosted_worlds_v1.md`](https://github.com/developing-today/code/blob/main/doc/2026-11-16_design_id6283_hosted_worlds_v1.md), and [`doc/2026-10-30T19-35-00Z_investigation_hot_world_sharding/`](https://github.com/developing-today/code/blob/main/doc/2026-10-30T19-35-00Z_investigation_hot_world_sharding/2026-10-30T19-35-00Z_investigation_hot_world_sharding.md).

---

## Executive Summary

ID's governing architectural invariant (`PROMPT.md` §0; Phase 14 principles `#1240`) imposes a dual constraint that breaks naive architectures from both ends:

1. **Heavy use at serious scale:** hundreds of routine concurrent users, thousands at peak, terabytes of graph and content-addressed blob data, and sustained high bandwidth — scaling up on one machine and scaling out across clusters.
2. **Local-first peer-to-peer with zero central dependency:** one person runs a simple server on their own laptop and invites a friend by an `iroh` node ID / signed ticket with **zero central infrastructure in the path** — no mandatory cloud account, auth server, central database, or global namespace authority.

Existing ID benchmarks on `main` (verified through PR `#18459`, `2026-12-02`) already prove three encouraging baselines on the reference laptop (AMD Ryzen 7 7840U, 16 threads, 123 GB RAM, NixOS): (a) guest rendering fuel for the fixed Territory 2-seat workload is flat at `958,616` view fuel (`75.7–79.3 µs` median wall) from `10k` through `1M` applied events (`#13085`, `#13087`); (b) blended resident world RSS is `17.2–21.8 KB/world` (`11,001` worlds held at `271.6 MiB` peak RSS, `#13086`/`#13087`); and (c) cold join at `100,000` events takes `3.245–5.199 ms` p50 when checkpointed (`#13084`/`#13087`). However, the same evidence exposes real operational walls:

- **Live empirical walls already hit on `main`:** `FileJournal` unbatched append+`fsync` is `5,180 µs` (`≈193 appends/s/world`); `#557` `many_worlds` p99 remains `426.224 ms` on the reference laptop (vs `50 ms` SLO; `2.018 ms` only on a faster-storage AWS fleet runner); `WorldLimits::default().participants = 256` (`world/mod.rs:215`), `HubLimits::default().max_open_worlds = 256` (`world_hub.rs:140`, `#15056`), and `HubLimits::default().max_sessions = 1,024` (`world_hub.rs:141`, raised in harness via `#16266`); at 100× (`100,000` idle / `10,000` active), Fleet run `46444090608` (`2026-11-30`, PR `#18459`) cleared assembly (`173.5 s` + `44.6 s`) but stalled at `0/10,000` load tasks in `39 m 02 s` on a 4-core runner (`#13088` server-class run still open); and `100k`-entry journal compaction spikes RSS by `+89.36 MiB` (`#13087`).
- **Five production scaling cliffs quantified in §1:** (1) $O(U \times E)$ live graph query fan-out and single-writer `redb`/SQLite lock saturation; (2) $O(L)$ cryptographic replay (`41.3 s` serial Ed25519 verify at `1M` entries without verified `latest_id` checkpoints) plus weak-key pitfalls in `ed25519-dalek` batch verify and single-writer chain-tip serialization; (3) `10 GiB` tileset wake bursts (`~80 Gbps-sec`) and raw S3 egress bills (`$8,423/mo` at `100 TB/mo` vs `$186/mo` on R2+CDN or `$69.50/mo` on Backblaze B2 with 80% `iroh-blobs` P2P swarm assist); (4) hot-name thundering herds on `"chess"` and upstream outages stranding offline resolvers; and (5) Wasmtime's default on-demand allocator in `sandbox.rs:153-160` reserving `4–8 GiB` virtual address space per instance (`40–80 TiB` VA at 10,000 worlds!) alongside `8–16 MiB` physical linear memory (`80–160 GiB` RSS at 10,000 active worlds) and Linux `RLIMIT_NOFILE = 1,024` FD exhaustion.
- **Four portable hosting shapes contracted in §2 (`IDEA-0455` + `IDEA-0021`):** Local Machine Server, Friend via `iroh` Ticket (replacing today's 4-step, 2-terminal manual capability CLI with a single signed `id://ticket/<base32>` + ISO-18004 QR flow and explicit symmetric-NAT dumb-relay fallback), Community Hub (VPS / NixOS basement box), and Large Central Deployment — bound by a 9-row **Portability Obligations Matrix** and a bidirectional **Graduation & Evacuation Protocol** (flagging the critical gap that `hosted-worker` has `GET /v1/export` with no import/restore path and the CLI has no whole-node `id backup`/`id restore` verb).
- **First standing routine-user reflection memo in §3 (3m / 1y / 2y / 5y):** Evaluates lived friction for both a casual friend-hoster and a 150-user community world author, generating concrete Phase 2 priority shifts — most urgently promoting `IDEA-0455` (ticket friend hosting), whole-node backup + `redb` compaction (`6.1×` uncompacted bloat), Wasmtime pooling + hibernation, and `#2261`/`#2262` swarm blob assist ahead of speculative multi-node write-sharding work.

---

## 0. Verified Ground Truth Already Measured on `main`

To avoid duplicating [`pkgs/id/book/research/scale.md`](https://github.com/developing-today/code/blob/main/pkgs/id/book/research/scale.md) and [`doc/2026-11-23T07-53-00Z_design_scale_perf_stress_v1/`](https://github.com/developing-today/code/blob/main/doc/2026-11-23T07-53-00Z_design_scale_perf_stress_v1/2026-11-23T07-53-00Z_design_scale_perf_stress_v1.md), Table 0 consolidates the latest verified constants and live benchmark facts on `main` (reconciling the Nov 23 book snapshot against closed issues `#13084`, `#13087`, `#16266`, PR `#18459`, and live comments on `#557`, `#13088`, `#15056`, `#15577` as of `2026-12-02`):

| Subsystem / Axis                | Verified `main` Constant or Measurement                                                                                                                                                                                                                                                                                                 | Kind                   | Exact Source on `main`                                                                              |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- | --------------------------------------------------------------------------------------------------- |
| Pinned core crates              | `iroh = "1"`, `iroh-tickets = "1"`, `iroh-blobs = "0.103"`, `iroh-docs = "0.101"`, `iroh-gossip = "0.101"`, `redb = "=5.0.0"`, `rusqlite = "0.43"`, `ed25519-dalek = "3"`, `blake3 = "1"`, `wasmtime = "=49.0.7"`                                                                                                                       | Codified               | `pkgs/id/Cargo.toml`, `pkgs/id/crates/id-worlds/Cargo.toml`                                         |
| Hub default ceilings            | `max_open_worlds = 256` (`#15056`), `max_sessions = 1,024` (`#16266` closed), `WorldLimits::participants = 256`                                                                                                                                                                                                                         | Codified               | `crates/id-worlds/src/world_hub.rs:138-145`, `crates/id-worlds/src/world/mod.rs:215`                |
| Wasmtime guest limits           | `fuel = 10,000,000`, `memory = 16 MiB` (Roc wasm32 min `--wasm-memory=8454144` ≈ `8.06 MiB`), `total_world_memory = 64 MiB`, `max_wasm_stack = 512 KiB`, **no pooling allocator configured**                                                                                                                                            | Codified               | `crates/id-worlds/src/sandbox.rs:153-160,585-592`, `book/reference/cli-serve.md:98-104`             |
| Journal durability & caps       | `MAX_JOURNAL_BYTES = 64 MiB`, `JOURNAL_ACK_BATCH_SIZE = 64`, inline `write_all` + `sync_data`; unbatched append+`fsync` = `5,180 µs` (`≈193 appends/s`)                                                                                                                                                                                 | Codified + Measured    | `crates/id-worlds/src/world_store.rs:51,62,135`, `benches/baseline.txt`                             |
| Resident world RSS              | 1× (`1,101` worlds): `21,834 B/world` blended (`28.56 MiB` RSS). 10× (`11,001` worlds): `+17,151 B/world` blended (`271.6 MiB` peak RSS; idle `+8.0 KB`, active `+87.5 KB`, hot 256-member `+20.8 MiB`)                                                                                                                                 | Measured               | `#13086`, `#13087` `stress_mem`, Ryzen 7 7840U (16T, 123 GB RAM, NixOS)                             |
| Compaction memory spike         | `+5.17 MiB` over pre-op RSS at `2,000` entries; **`+89.36 MiB` at `100,000` entries**; `10.97 ms` median time at `2,000` entries                                                                                                                                                                                                        | Measured               | `#13087` `stress_mem`, `benches/baseline.txt`                                                       |
| Guest frame & join latency      | Territory 2-seat frame: flat `958,616` view fuel (`75.7–79.3 µs` median) at `10k`/`100k`/`1M` events. Cold join 10× hot world (`100k` ev, 256 members): `3.245 ms` boundary / `5.199 ms` mid-interval (`255`-event tail); warm join `464 µs`                                                                                            | Measured               | `#13084` (PR `#13424`), `#13085`, `#13087` (Ryzen 7 7840U)                                          |
| Many-worlds p99 (`#557`)        | **`426.224 ms` p99** on reference laptop (reopened `2026-12-02` by `#18332`; earlier `4,549–5,650 ms` pre-fixes) vs `50 ms` SLO; `2.018 ms` on faster-storage AWS fleet runner (`PR #17376`)                                                                                                                                            | Measured               | `#557` comments (`2026-11-30`, `2026-12-02`)                                                        |
| 100× feasibility (`#13088`)     | Tier-sized ceilings (`11,000` open/`11,000` sessions): assembly finishes (`100k` idle in `173.5 s`, `10k` active in `44.6 s`), then **load phase stalls (`0/10,000` load tasks in `39 m 02 s`, 60-min timeout)** on 4-core GitHub runner. Server-class run still open.                                                                  | Measured               | PR `#18459` (`2026-12-02`), Fleet run `46444090608` (`2026-11-30`)                                  |
| Fair guest scheduler (`#15577`) | Pre-fix respawn spinners hit `27.859×` victim p99 (`2.036×` persistent vs `1.10×` target). Scheduler merged (`PR #15797`); awaiting 5+5 quiet-host reps on `amd`.                                                                                                                                                                       | Measured / Pending     | `#15577` body & `2026-11-29` comment                                                                |
| Spill v2 controller (`#7572`)   | `spill_controller.rs` wires `CursorAuthenticator` + `id_core::residency::evaluate` + `WorldHandle::dispatch_spill_copy` (superseding Nov 23 book note that `evaluate_spill` had no callers); deployed failover timing remains open.                                                                                                     | Shipped library        | `crates/id-worlds/src/world/spill_controller.rs:1-45`, `#7572`                                      |
| Hosted Workers PoCs & scaffold  | `id-worker-poc` proved unmodified `plaza_*` state equivalence on DO SQLite (`13 steps equal`, cold-start pass); `id-d1-journal-poc` proved local D1 exact-byte JSONL append+bookmark; `id-hosted-worker` is local-only fail-closed scaffold (`503 jurisdiction_unavailable`), `GET /v1/export` exists with **no import/restore route**. | Shipped PoC / Scaffold | `book/reference/{worker-poc,d1-journal-poc}.md`, `book/operations/{services,backup-and-restore}.md` |

---

## 1. Quantitative Scaling Cliff Analysis (100s Routine / 1,000s Peak Users, TB Data, High Bandwidth)

Every analysis below explicitly separates **verified measurements** (from `main` or fetched primary documentation) from **`[Speculation]`** (derived projections or unmeasured assumptions). Every mitigation architecture is constrained to satisfy BOTH **heavy-use scale** AND **Shape 1–2 zero-central-infrastructure P2P equivalence**.

### 1.1 Cliff 1 — Graph Query Fan-Out & Live Subscriptions

#### Assumptions & Target Envelope

- **Workload:** One hot community world or default-home global stream with $U = 1,000$ peak concurrent subscribers ($3,200$ at 100× stress) watching a live stream / live graph query while mutations arrive at $E = 20\text{ events/s}$ (baseline active rate from `ManyWorldsConfig::full`) up to $E = 100\text{ events/s}$ (peak event burst), plus background fleet writes of $100\text{ active worlds} \times 20\text{ ev/s} = 2,000\text{ writes/s}$ (`1×` fleet) to $20,000\text{ writes/s}$ (`10×` fleet).
- **Verified ID Code Reality (`main`):**
  - `pkgs/id/crates/id-store/src/graph_index.rs` materializes every graph assertion triple into **three** `redb` B-tree tables (`SPO`, `POS`, `OSP`) — an intrinsic **$3\times$ B-tree write amplification** per triple inside `redb`'s single-writer `WriteTransaction`.
  - `pkgs/id/crates/id-store/src/stream_subscribe.rs` models pull-cursor chunked subscriptions that re-check current caller authorization on every poll (`#9083`).
  - `pkgs/id/benches/baseline.txt` measures bare in-process `session_fanout` at `1.437 µs/delivery` (`32` clients × `100` rounds) without per-subscriber query evaluation, capability filtering, or network framing.
- **Verified External Engine Ceilings:**
  - **`redb` (`cberner/redb` README benchmark, Ryzen 9950X3D + Samsung 9100 PRO NVMe):** single-writer ACID B-tree achieving **`1,110 txn/s`** individual synced writes, **`79.2K key/s`** small batch writes, **`88.9K txn/s`** nosync writes, **`1.18M key/s`** (1 thread) to **`20.3M key/s`** (32 threads) random reads, **`522K scan/s`** range scans — and **`4.00 GiB` uncompacted vs `650.89 MiB` compacted (`6.1×` disk bloat without compaction)**.
  - **SQLite WAL ([`sqlite.org/wal.html`](https://www.sqlite.org/wal.html) + `cberner/redb` benchmark):** writers do not block readers and readers do not block writers, but strictly **one writer at a time** (risking `SQLITE_BUSY`), WAL requires same-host shared memory (fails over network filesystems), individual synced writes measure **`142 txn/s`**, small batch writes **`37.6K key/s`**, and concurrent reads peak around 8 threads (**`3.38M key/s`**) before regressing at 16–32 threads (**`2.72M` → `2.26M key/s`**).

#### First-Principles Math & Cliff Knee

1. **CPU Notification Storm ($O(U \times E)$):**
   $$\text{Deliveries/s} = U \times E = 1{,}000 \times 20 = 20{,}000\text{/s}\quad\text{(routine hot world)}, \quad 1{,}000 \times 100 = 100{,}000\text{/s}\quad\text{(burst)}$$
   - Even bare in-process fan-out (`1.437 µs/delivery` measured) consumes $100{,}000 \times 1.437\,\mu\text{s} = 144\text{ ms/s}$ of CPU before network I/O.
   - **`[Speculation]`** If each delivery instead re-executes an uncoalesced live graph query + per-subscriber capability filter over `redb` taking `50–200 µs` (typical multi-table prefix scan + JSON/postcard serialize), CPU cost explodes to:
     $$100{,}000 \times 100\,\mu\text{s} = 10.0\text{ full CPU cores}\quad\text{for ONE hot world!}$$
2. **Wake-Burst & Full-Snapshot Egress Storm:**
   - Delta frames at `512 B` × `100,000 deliveries/s` = `51.2 MB/s` (`410 Mbps`).
   - Full-snapshot resync on wake/reconnect (today's v1 fallback behavior relative to landed `#805` delta frames [closed `COMPLETED` `2026-11-24`, `IDEA-0226`]; `WorldLimits::snapshot_bytes = 512 KiB`, typical `64 KiB` snapshot): `1,000` reconnecting users × `64–512 KiB` = **`64–512 MiB` instantaneous burst (`0.5–4.1 Gbps-sec`)**, directly confirming `design_id6283_hosted_worlds_v1.md` §9 F3 (_"what breaks first: egress bandwidth on wake bursts"_).
3. **Single-Writer Store Lock Contention:**
   - At `1×` fleet scale (`100` active worlds × `20 ev/s` = `2,000 commits/s`), unbatched individual writes exceed both SQLite WAL (`142 txn/s`, **`14×` over ceiling**) and even high-end NVMe `redb` (`1,110 txn/s`, **`1.8×` over ceiling**) — compounded $3\times$ by `SPO`/`POS`/`OSP` index updates! At `10×` (`20,000 commits/s`), single-DB unbatched writes collapse completely.

#### Root Cause & Mitigation Architecture (Heavy-Use + Local-First P2P)

- **Root Causes:** (1) Evaluating live queries per-subscriber instead of per capability equivalence class; (2) Coupling live fan-out directly to the authoritative single-writer store transaction; (3) Full-state push on wake instead of cursor-resumed deltas (`#805`).
- **Layered Mitigation (Behind `IDEA-0014` Separate Store/Stream Ports):**
  1. **Query Coalescing by `(query_ast_hash, capability_cohort_hash)`:** Partition subscribers with identical read-authority frontiers (e.g., `public`, `world:chess:member`, or shared writer-set hash) into cohorts. A single incremental delta computation feeds $1$ or $1{,}000$ subscribers in that cohort, slashing evaluation from $O(U \times E)$ to $O(C \times E)$ where $C \ll U$ (typically $C \in [1, 10]$ per world `[Speculation]`).
  2. **Differential Delta Fan-Out + Adaptive Tick Coalescing (`#805` landed baseline, `IDEA-0226`):** Transmit binary/postcard diffs with monotonic resume cursors; coalesce high-churn UI feed deltas over a `50–100 ms` window (capping delivery rate at `10–20 Hz` for social/graph views regardless of $E$), while keeping low-latency arcade/game channels uncoalesced.
  3. **Write Batching + Read Replicas (`IDEA-0036` / `#7573`):** Group-commit graph index updates (`redb` rises from `1.11K txn/s` to `79.2K key/s` batched — a `71×` jump!) and route read-only live queries/snapshots to position-watermarked read replicas (`#7573`) enforcing monotonic read-your-writes.
  4. **Decoupled Change-Feed Spine at Scale (Shape 4) vs Zero-Broker In-Process Ring (Shapes 1–2):**
     - **Shape 4 (Large Central):** Publish committed graph/world deltas onto **NATS JetStream** ([`nats.io`](https://nats.io/about/), [`docs.nats.io/nats-concepts/jetstream`](https://docs.nats.io/nats-concepts/jetstream): subject-based pub/sub delivering millions of msgs/s core at sub-ms latency with server-side stateful consumers; `IDEA-0154` `#10215`) for low-latency live fan-out, or **Redpanda** ([`docs.redpanda.com/current/get-started/architecture/`](https://docs.redpanda.com/current/get-started/architecture/), [`redpanda.com/blog/redpanda-vs-kafka-performance-benchmark`](https://www.redpanda.com/blog/redpanda-vs-kafka-performance-benchmark): Seastar thread-per-core C++, OpenMessaging Benchmark `50 MB/s` @ `13.91 ms` p99.99, `500 MB/s` @ `16.658 ms` p99.99, `1 GB/s` @ `79.574 ms` p99.99 on 3 nodes; `IDEA-0443`) for multi-GB/s durable cross-region replication spines and cold Parquet ingestion.
     - **Shapes 1–2 (Local / Friend Ticket):** The **exact same `ChangeFeedPort` trait** resolves to a zero-dependency in-process bounded `tokio::sync::broadcast` ring + local `redb` read transactions — zero external brokers, zero background daemons.

#### Concrete Load-Test Measurement Plan (Cliff 1)

- **Generator:** Extend `pkgs/id/benches/world_bench.rs` (`session_fanout`) + `#5685` shared workload generator with a deterministic `graph_live_sub` profile (`BENCH_SEED` pinned, manifest-verified final view digest per cohort).
- **Sweep Matrix:** $U \in \{32, 256, 1{,}000, 3{,}200\}$ subscribers × $E \in \{20, 100\}\text{ ev/s}$ × $C \in \{1, 8, 64\}$ distinct capability cohorts (including 10% revoked/restricted readers as a leak oracle), across 5 fresh processes per condition (Kalibera-Jones separation per `research-measurement.md`).
- **Metrics & SLO Budgets:**
  - Interactive delta delivery latency: **p95 < 25 ms, p99 < 50 ms**; UI-coalesced feed p99 **< 250 ms**.
  - Writer commit stall under 1,000 concurrent live queries: **p99 < 10 ms**.
  - Cross-cohort capability leak count: **strictly `0`** (hard failure on any unauthorized triple/event leaked).
  - Wake burst (1,000 clients reconnecting within 1 s after 100 missed events): **< 50 MiB total egress** with `#805` (landed) delta resume (vs `> 64–512 MiB` full snapshot).
- **Testbed:** Laptop-class (Ryzen 7 7840U, NVMe) for Shapes 1–3; 3-node server-class (16+ cores, 10 Gbps NIC, NVMe) running NATS/Redpanda fan-out workers for Shape 4.

---

### 1.2 Cliff 2 — Journal Validation & Chain-Tip Contention

#### Assumptions & Target Envelope

- **Workload:** Track B graph-native journals (`IDEA-0449`: linked lists of signed graph objects with `starting_id` and optional `latest_id`) and world `FileJournal` histories reaching `10k`, `100k`, and `1M` entries, under concurrent joins (hundreds of cold joiners/min) and high-rate writes (`200–2,000+ appends/s` per hot world or hub).
- **Verified ID Code Reality (`main`):**
  - `pkgs/id/Cargo.toml` pins `ed25519-dalek = "3"` and `blake3 = "1"`.
  - `pkgs/id/crates/id-worlds/src/world_store.rs:51,62,135`: `MAX_JOURNAL_BYTES = 64 MiB`, `JOURNAL_ACK_BATCH_SIZE = 64` (note: `JournalAckMode::Batched` delays `sync_data` until every 64th append, accepting up to a 63-event / ~3 s OS-crash loss window rather than zero-loss concurrent waiter coalescing!), and default `Sync` mode runs inline `write_all` + `sync_data` (`5,180 µs` median = `≈193 appends/s/world`).
  - `pkgs/id/benches/baseline.txt` + `#13087`: Guest state replay is fast (`0.170 µs/event` ≈ `170 ms` for `1M` events), **but** `100k`-entry compaction spikes RSS by **`+89.36 MiB`** because entries are held in memory during open/restore/replace.
- **Verified External Ceilings:**
  - **`ed25519-dalek` v3 ([`dalek-cryptography/curve25519-dalek/ed25519-dalek/README.md`](https://github.com/dalek-cryptography/curve25519-dalek/blob/main/ed25519-dalek/README.md), Intel 10700K stock):**
    - Single `verify_strict()` (`u64`): **`41.334 µs`** (`~24,193 ops/s/core`); (`simd +avx2`): **`27.874 µs`** (`~35,876 ops/s/core`).
    - Batch `verify_batch/64` (`u64`): **`1.2136 ms`** = **`18.96 µs/sig`** (`~52,736 ops/s/core`).
    - Batch `verify_batch/256` (`simd +avx2`): **`2.8864 ms`** = **`11.28 µs/sig`** (`~88,692 ops/s/core`).
    - **Critical Security Finding (`ed25519-dalek` README L158–164):** `verify_batch()` **omits weak-key checks**! If a forged signature under a low-order (weak) public key enters two distinct valid batches, there is a **~21% chance one batch passes while the other fails** — destroying deterministic replay across peers! Callers MUST run `VerifyingKey::is_weak()` on keys before batch verification.
  - **Cloudflare Durable Objects & D1 ([`developers.cloudflare.com/durable-objects/platform/limits/`](https://developers.cloudflare.com/durable-objects/platform/limits/), [`developers.cloudflare.com/d1/platform/limits/`](https://developers.cloudflare.com/d1/platform/limits/)):** Each DO is single-threaded with a **`~1,000 req/s` soft ceiling** and **`10 GB` max storage**; rows written cost `$1.00/M` (`hot_world_sharding.md` §1). Each D1 database is **strictly single-threaded** (`1 ms` avg query ⇒ max `1,000 q/s`; `10 ms` query ⇒ max `100 q/s`; **`10 GB` max DB size**; `1 TB` account storage).

#### First-Principles Math & Cliff Knee

1. **$O(L)$ Cryptographic Replay Wall (Without Verified `latest_id` Checkpoints):**
   - Re-verifying every signature from `starting_id` on an $L$-entry journal:
     - $L = 100{,}000$ entries:
       - Serial `verify_strict` (`u64`): $100{,}000 \times 41.334\,\mu\text{s} = \mathbf{4.13\text{ s}}$ (1 core)
       - Batch `verify_batch/256` (`avx2`, 1 core): $100{,}000 \times 11.28\,\mu\text{s} = \mathbf{1.13\text{ s}}$
     - $L = 1{,}000{,}000$ entries:
       - Serial `verify_strict` (`u64`): **$\mathbf{41.3\text{ s}}$** (1 core)
       - Batch `verify_batch/256` (`avx2`, 8 cores `[Speculation]` ideal scaling): **$\mathbf{1.41\text{ s}}$** CPU alone (before disk I/O + JSON/postcard decode!)
   - Contrast with `#13087`'s `3.245–5.199 ms` cold join when trusting a verified local checkpoint and replaying only a `255`-event tail ($255 \times 41.3\,\mu\text{s} = 10.5\text{ ms}$ serial / $2.9\text{ ms}$ batched). Without verified `latest_id` checkpoints, **cold join latency blows past interactive UX (`> 1 s`) around $L \approx 25{,}000$ entries on 1 core!**
2. **Single-Writer Chain-Tip Serialization Wall:**
   - Every append to one total-order world journal serializes on one actor + one durable commit (`FileJournal::sync_data` at `5,180 µs` = `193 appends/s` unbatched, or DO soft cap `1,000 req/s`, or single-threaded D1 `100–1,000 q/s`).
   - At `100×` fleet demand (`10,000` active worlds × `20 ev/s` = `200,000 appends/s` host-wide), unbatched per-world `fdatasync` calls saturate NVMe IOPS (`~50k–150k` durable sync IOPS on datacenter NVMe; `~2k–10k` on laptop/cloud EBS `[Speculation]`), starving Tokio threads and directly explaining why Fleet run `46444090608` (`#13088`) completed `0/10,000` load tasks in `39 m 02 s`.
3. **Compaction Memory Wall:**
   - Linear extrapolation from `#13087` (`+89.36 MiB` spike for `100k` entries ≈ `937 B/entry` peak overhead): compacting a `1M`-entry journal in RAM would spike by **`~894 MiB` per world (`[Speculation]`)** — OOM-killing a 4 GiB Shape 3 VPS if 4 hot worlds compact concurrently!

#### Root Cause & Mitigation Architecture (Heavy-Use + Local-First P2P)

- **Root Causes:** (1) Full-chain replay lacking cryptographically anchored `latest_id` checkpoints; (2) No multi-waiter zero-loss group commit across worlds sharing one disk; (3) Whole-journal RAM buffering during compaction; (4) Putting non-conflicting per-user/per-session logs into one global world chain.
- **Mitigation Architecture:**
  1. **Verified `latest_id` Checkpoints (`IDEA-0449`):** Anchor checkpoints every `N` entries (default `1,000`) carrying `(journal_id, starting_id, checkpoint_id, seq, state_hash, merkle_root_of_segment, writer_sig)`. Clients/replicas verify the checkpoint signature + BLAKE3 state hash and cryptographically verify only the tail `[checkpoint_id..latest_id]` in $O(\text{tail})$, while background/audit verifiers (`match_audit`) can verify the full genesis chain asynchronously.
  2. **Weak-Key-Guarded Batch Verification:** Enforce `VerifyingKey::is_weak()` rejection at key-admission time (and cache verified non-weak keys per session), then run `ed25519-dalek` `verify_batch` (batch size `64–256`, falling back to bisected `verify_strict` on batch failure to pinpoint the exact forged entry).
  3. **True Waiter-Coalescing Group Commit (Zero-Loss Durability):** Replace single-actor `Batched` loss-window semantics with a shared host-level WAL / group-commit flusher: concurrent appends across active worlds (or batched turns within one world) write sequentially into a shared WAL buffer and wait on a single coalesced `fdatasync` every `2–5 ms` (or `64` writes), acknowledging **only after the `fdatasync` returns** — raising durable throughput from `~193/s` to **`10,000–50,000+ appends/s`** on NVMe (`[Speculation]`) with **zero crash-loss window**, while remaining 100% single-binary local-first for Shapes 1–3!
  4. **Sharded Per-User / Per-Session Journals + `IDEA-0034` Escalation Ladder:** Split non-conflicting app logs into per-session / per-user journals (Track B `IDEA-0449`); for one genuinely hot world, follow `IDEA-0034` strictly (Rung 0 shed ephemeral inputs `#2034` → Rung 1 topic partition → Rung 2 region shards → Rung 3 native spill under epoch lease `IDEA-0036`), **never** CRDT multi-writer journals.
  5. **Streaming O(1)-Memory Compaction:** Stream-fold `FileJournal` line-by-line into a temp file + `fsync` + atomic rename, bounding peak compaction RSS to **`< 16 MiB`** regardless of whether the journal holds `2k`, `100k`, or `1M` entries.

#### Concrete Load-Test Measurement Plan (Cliff 2)

- **Workloads (in `world_bench.rs`):**
  1. `journal_crypto_replay`: `10k` / `100k` / `1M` signed entries comparing (a) serial `verify_strict`, (b) `is_weak()`-filtered `verify_batch/64..256` (1 and 8 threads), and (c) `latest_id` checkpoint + `255`-entry tail; include 1 injected forged entry and 1 weak-key entry per batch test.
  2. `group_commit_durability`: `1`, `16`, `100`, `1,000` concurrent writers under true waiter-coalescing group commit + power-loss `SIGKILL`/crash-reopen verification (`research-measurement.md` §2 rule: a single missing acknowledged event aborts and fails the run!).
  3. `streaming_compaction_rss`: Fresh child processes measuring `VmRSS`/`VmHWM` across `2k`, `100k`, `1M` entries (separating setup from compaction per `research-measurement.md`).
- **SLO Pass/Fail Thresholds:** Checkpointed `1M`-entry cold join **p99 < 50 ms**; `0` forged or weak-key entries admitted; zero-loss group commit **≥ 5,000 durable appends/s** on reference laptop NVMe with **p99 < 15 ms** and **0 lost acknowledged writes** across 50 crash kills; `1M`-entry compaction peak RSS **< 16 MiB**.

---

### 1.3 Cliff 3 — Blob Replication & TB Bandwidth / Egress Economics

#### Assumptions & Target Envelope

- **Workload:** World assets (PNG/WebP tilesets, sprites, audio, video, PDFs, Wasm modules) referenced as `IDEA-0450` graph blob objects (`BLAKE3` content hash + `successor`/`derives-from` links). Burst scenario: **`1,000` users simultaneously joining a world** and pulling a **`10 MiB` media/tileset pack** (`10.0 GiB` binary = `10.74 GB` decimal; `~85.9 Gbit` burst). Sustained scenarios: **`1 TB` stored / `1 TB/mo` egress**, **`1 TB` stored / `10 TB/mo` egress**, and **`10 TB` stored / `100 TB/mo` egress** (billing convention: `1 TB = 1,000 GB`, assuming `100 KB` average blob/chunk request = `10M GETs/TB` `[Speculation]`).
- **Verified ID Code Reality (`main`):**
  - `pkgs/id/crates/id-core/src/swarm.rs:1-56` implements a review-gated PoC (`#2261`) rarest-first multi-provider chunk scheduler over `iroh-blobs 0.103` (`CHUNK_GROUP_BYTES = 16 KiB` Bao verified streaming, `MAX_SOURCES = 4`, endgame duplicate cancel), with concurrent driving in draft PR `#18351`. **Default `get` is still single-source** (`store.remote().fetch(conn, hash)`), and **partial-holder re-serving (`#2262`) is still blocked** on `#2261` + LIST 8 serving budgets.
  - `pkgs/id/book/research/federation.md:57` notes a hash mismatch between native `id-store` (`BLAKE3`) and `hosted-worker` R2 (`SHA-256`).
- **Verified External Pricing & Specs (Fetched Live `2026-12-02`):**
  - **AWS S3 Standard (US East N. Virginia, official AWS JSON [`s3.json`](https://b0.p.awsstatic.com/pricing/2.0/meteredUnitMaps/s3/USD/current/s3.json) & [`datatransfer.json`](https://b0.p.awsstatic.com/pricing/2.0/meteredUnitMaps/datatransfer/USD/current/datatransfer.json)):** Storage `$0.023/GB-mo` (first `50 TB`), PUT `$5.00/M`, GET `$0.40/M`; Data Transfer OUT to Internet: first `100 GB/mo` free, next `10 TB` `$0.09/GB`, next `40 TB` `$0.085/GB`, next `100 TB` `$0.07/GB`, `>150 TB` `$0.05/GB`.
  - **Cloudflare R2 ([`developers.cloudflare.com/r2/pricing/`](https://developers.cloudflare.com/r2/pricing/)):** Standard Storage `$0.015/GB-mo` (IA `$0.01/GB-mo`), Class A `$4.50/M`, Class B `$0.36/M`, **Egress `$0.00/GB`**.
  - **Backblaze B2 ([`backblaze.com/cloud-storage/pricing`](https://www.backblaze.com/cloud-storage/pricing)):** Storage `$6.95/TB-mo`, **free egress up to `3×` average monthly stored**, then `$0.01/GB` (`$10/TB`).
  - **`iroh-blobs` ([`github.com/n0-computer/iroh-blobs`](https://github.com/n0-computer/iroh-blobs)):** BLAKE3 Bao verified streaming verifies every `16 KiB` chunk group against the 32-byte root hash on arrival, in any order, from any untrusted peer or partial holder — enabling safe peer-assisted swarming and progressive rendering.

#### First-Principles Math & Monthly Egress Cost Breakdown

1. **Wake-Burst Bandwidth Cliff (`1,000` users × `10 MiB` = `10 GiB` ≈ `85.9 Gbit`):**
   - Shape 1–2 home fiber (`100 Mbps` upload): $85.9\text{ Gbit} / 0.1\text{ Gbps} = \mathbf{859\text{ s}\ (14.3\text{ min})}$ — **completely unusable** without peer assist!
   - Shape 3 single VPS (`1 Gbps` NIC): **$\mathbf{85.9\text{ s}}$** total NIC saturation — starving live QUIC/WebSocket game packets unless blob serving runs under strict LIST 8 pacing (`#2262`).
   - With `iroh-blobs` P2P swarm + partial-holder re-serving (`#2261` + `#2262`): as soon as peers verify their first `16 KiB` Bao chunk group, they become cryptographic-grade seeders. In a balanced swarm where `≥ 50%` of peers are direct-reachable, origin upload drops to **$1\text{–}3\times$ the bundle (`10–30 MiB`)** (`[Speculation]`), shrinking completion time on a `100 Mbps` home uplink from `14.3 min` to **`~3–10 s`**!
2. **Monthly TB-Scale Storage & Egress Economics (`100 KB` avg GET `[Speculation]`, exact verified 2026-12-02 rates):**

| Monthly Workload Tier                          |               AWS S3 Direct (no P2P) | AWS S3 + 80% P2P Swarm `[Speculation]` | Cloudflare R2 Direct | Cloudflare R2 + 90% CDN Cache `[Speculation]` |                 Backblaze B2 Direct | Backblaze B2 + 80% P2P Swarm `[Speculation]` |
| ---------------------------------------------- | -----------------------------------: | -------------------------------------: | -------------------: | --------------------------------------------: | ----------------------------------: | -------------------------------------------: |
| **1 TB stored, 1 TB/mo egress** (`10M` GETs)   |          `$108.00/mo` (`$81` egress) |                            `$32.80/mo` |          `$18.60/mo` |                                   `$15.36/mo` | **`$6.95/mo`** (`$0` egress ≤ 3 TB) |                               **`$6.95/mo`** |
| **1 TB stored, 10 TB/mo egress** (`100M` GETs) |         `$954.00/mo` (`$891` egress) |                           `$202.00/mo` |          `$51.00/mo` |                                   `$18.60/mo` |       `$76.95/mo` (`$70` over 3 TB) |         **`$6.95/mo`** (`2 TB` ≤ 3 TB free!) |
| **10 TB stored, 100 TB/mo egress** (`1B` GETs) | **`$8,423.00/mo`** (`$7,793` egress) |                         `$2,051.50/mo` |         `$510.00/mo` |                              **`$186.00/mo`** |    `$769.50/mo` (`$700` over 30 TB) |      **`$69.50/mo`** (`20 TB` ≤ 30 TB free!) |

> **Key Economic Takeaway:** At `100 TB/mo`, raw AWS S3 egress (`$8,423/mo`) is a lethal scaling cliff for community and open public hosting. Pairing **zero-egress / 3×-free object storage (R2 or B2)** with **`iroh-blobs` P2P swarm assist (`#2261`/`#2262`)** and **CDN caching of immutable BLAKE3 blobs** cuts monthly transfer bills by **`45×` to `121×`**!

#### Root Cause & Mitigation Architecture (Heavy-Use + Local-First P2P)

- **Mitigations:**
  1. **Promote `#2261` + `#2262` to Default Blob Retrieval Path:** Wire multi-source rarest-first `iroh-blobs` swarm fetch + partial-holder re-serving behind per-peer/per-world LIST 8 egress budgets (`bytes/window` token buckets so blob seeding never starves interactive world frames).
  2. **Progressive Bao Range Streaming:** Stream `16 KiB` verified chunks immediately to viewers/games (e.g., progressive tileset LODs, media seeking) instead of blocking world join on full-bundle download.
  3. **Unified Content-Addressed Offload + Deduplication (`IDEA-0444`, `IDEA-0450`):** Content-address cold/large blobs by `BLAKE3` in R2/B2/S3 (resolving the `federation.md:57` BLAKE3↔SHA-256 friction via either BLAKE3 object keys or a verified dual-digest index) so identical sprites/tilesets across 1,000 worlds store **one copy**; enforce reference-counted/generational GC (`#9935`, `id-store/src/graph_gc.rs`) so unreferenced blobs never leak TB of dead disk.
  4. **Local-First P2P Continuity:** Shapes 1–2 need zero S3/R2/CDN — peers swarm directly over `iroh-blobs` QUIC! Shapes 3–4 simply add an immutable HTTP/S3/R2 read-through cache as **one more untrusted content-verified provider** alongside peer holders (same BLAKE3 Bao verification!).

#### Concrete Load-Test Measurement Plan (Cliff 3)

- **Testbed:** Multi-peer Linux network-namespace + `tc netem` emulated WAN lab (`1` origin capped at `100 Mbps` + `32`, `256`, and `1,000` concurrent leechers across `0%`, `20%`, and `50%` symmetric-NAT relay-only cohorts, pulling a `10 MiB` blob plus concurrent `20 Hz` interactive world ticks).
- **Metrics & SLO Pass/Fail Thresholds:**
  - Origin egress amplification ratio at `256` leechers (`≤ 20%` relay-only): **≤ `5×` blob size** (`≤ 50 MiB` vs `2.56 GiB` naive).
  - Time-to-first-verified-`16 KiB`-chunk: **p99 < 250 ms**; full `10 MiB` completion p95 **< 8 s** (`100 Mbps` origin).
  - Interactive game frame jitter during simultaneous blob burst under LIST 8 QoS: **p99 delta < +10 ms**.
  - Corrupted-chunk injection (10% adversarial peers sending bad bytes): **100% rejected** via Bao verification, adversarial peer deprioritized within 1 chunk, `0` corrupt bytes persisted.

---

### 1.4 Cliff 4 — Namespace Resolution & Hot-Name Storms

#### Assumptions & Target Envelope

- **Workload:** Human-readable namespaces over IDs (`IDEA-0009`, `IDEA-0019`: `"enter chess"` → user's default upstream opinion). Storm scenarios: (a) Viral hot name (`10,000` clients resolving `id://chess` within `10 s` = `1,000 res/s` sustained, `10,000 res/s` burst on synchronized TTL expiry); (b) Negative-lookup DoS (`10,000 res/s` of random nonexistent names); (c) Complete upstream registry outage while routine users open `"chess"`.
- **Verified ID Code Reality (`main`):**
  - `pkgs/id/crates/id-store/src/namespace_registry.rs` implements optimistic generation-counter CAS (`RegistryState`) with authorization-first checks and audit logs (`#10257`).
  - `pkgs/id/crates/id-sync/src/{announcement.rs,registry.rs}` implements v1 signed announcements (7-day max lifetime, half-life republish) and signed curator registry lists (`#10705`, `#10707`; public endpoint `#10712` [closed `COMPLETED` `2026-12-02` along with child slices `#18465`–`#18469`; parent `#6277` open] and resolver `#10708` tracked under `IDEA-0040`/`IDEA-0382`).

#### First-Principles Math & Cliff Knee

- **Synchronized Expiry Thundering Herd:** If `10,000` clients cache a hot name with a fixed `300 s` TTL aligned to a curator publish timestamp, all `10,000` caches expire within the same second → **`10,000` simultaneous uncached misses**.
  - If resolved over Mainline DHT (multi-hop UDP Kademlia lookup `[Speculation]` `~150–400 ms` RTT, ~8–20 UDP RPCs per miss), `10,000` misses generate **`80,000–200,000` UDP packets/s** against the exact same DHT K-bucket responsible for `hash("chess")`, triggering immediate packet drops and lookup failure!
  - Against a Shape 3/4 public registry endpoint (`#10712`, closed `2026-12-02`; parent `#6277` open), `10,000` uncached negative lookups/s (random typos/scanners) bypass positive caches and force `10,000` store reads/s + signature/auth checks per second.
- **Availability Cliff:** Any architecture that treats upstream lookup as synchronous-required on every world launch turns an upstream registry outage into a **total local-first outage**, breaking the `#1240` invariant.

#### Root Cause & Mitigation Architecture (Heavy-Use + Local-First P2P)

1. **Signed Immutable Resolution Snapshots + Jini-Style Leases (Track A Cross-Ref):** Curated upstream namespaces publish signed immutable snapshot blobs (`(upstream_key, generation, entries_merkle_root, valid_until, refresh_after, sig)`), distributed as normal content-addressed `iroh-blobs` / R2+CDN static objects! Hot names never hit dynamic origin databases — clients/CDN/peers serve signed immutable blobs at wire speed.
2. **Jittered Lease Refresh + Request Coalescing (Singleflight):** Every resolver adds **±20% deterministic-per-node jitter** to `refresh_after` (turning a `10,000/s` synchronized cliff into a flat `~83/s` trickle over `120 s`!). Hubs coalesce all concurrent in-flight misses for `(upstream, name)` into **one** upstream fetch (`Singleflight`).
3. **Bounded Negative Caching (RFC 2308 Discipline):** Cache signed `NotFound` / `Revoked` proofs (or upstream-generation-bound negative entries) for `30–120 s` in a fixed-memory LRU (`≤ 16 MiB` hard cap) so random-name scanner storms cannot OOM caches or amplify onto storage.
4. **Local Petname Cache Immunity (`IDEA-0009` Offline Continuity):** Every local node persists resolved `(petname, authority, namespace_id, handler_schema_version, target_world_id, registry_generation, cached_at)` in local `redb`/IndexedDB. During an upstream outage or offline flight, `"enter chess"` resolves **instantly from local petname cache** with an explicit UI freshness indicator (_"Using cached opinion from upstream X, 6h old — upstream unreachable"_), preserving 100% local-first autonomy.

#### Concrete Load-Test Measurement Plan (Cliff 4)

- **Generator:** Deterministic resolver loadgen driving `10,000` virtual clients across 3 scripted phases (30 s each, 5 reps): (1) Zipf ($\alpha = 1.2$) + single hot-name `"chess"` synchronized TTL expiry spike (`10k res/s`); (2) 100% random nonexistent names (`10k res/s` DoS); (3) hard blackhole of upstream registry mid-run while routine users resolve previously visited petnames.
- **SLO Pass/Fail Thresholds:**
  - Hot-name cache hit ratio: **≥ 99.5%**; origin QPS strictly **≤ 50 req/s** under `10,000 res/s` herd.
  - Resolution latency: **p99 < 5 ms** (local cache hit), **p99 < 100 ms** (warm hub singleflight).
  - Negative-cache memory under random-name DoS: strictly **≤ 16 MiB** (`0` unbounded growth).
  - Upstream blackhole continuity: **100%** of previously resolved local petnames resolve cleanly with explicit stale-cache metadata (`0` false crashes or silent hijacks).

---

### 1.5 Cliff 5 — World Runtime, Memory & File-Descriptor Ceilings

#### Assumptions & Target Envelope

- **Workload:** `1,000` active worlds (10×) to `10,000` active worlds (100×) and `1,000–3,200` concurrent connected sessions on a single Shape 3/4 host, running Roc/Rust/Zig Wasm guests (`plaza_*` ABI).
- **Verified ID Code Reality (`main`):**
  - `pkgs/id/crates/id-worlds/src/sandbox.rs:153-160,585-592`: `sandbox_engine()` enables `consume_fuel(true)`, `epoch_interruption(true)`, `max_wasm_stack(512 * 1024)` and allocates each `WorldInstance` with Wasmtime's **default on-demand allocator** (`StoreLimitsBuilder::new().memory_size(self.limits.memory_bytes)`). **Neither `PoolingAllocationConfig`, nor reduced `memory_reservation`/`memory_guard_size`, nor `memory_init_cow` pooling is configured!**
  - Default per-world linear memory cap is **`16 MiB`** (`--world-memory-mib`, `cli-serve.md:99`); Roc `wasm32` modules are compiled with `--wasm-memory=8454144` (**`8.06 MiB`** minimum linear memory, `PROJECT.md:269`).
  - `world_hub.rs:140-141`: `max_open_worlds = 256`, `max_sessions = 1,024`; `world/mod.rs:215`: `participants = 256`.
- **Verified External Engine Mechanics ([`bytecodealliance/wasmtime` `docs/examples-fast-execution.md`](https://github.com/bytecodealliance/wasmtime/blob/main/docs/examples-fast-execution.md), [`examples-fast-instantiation.md`](https://github.com/bytecodealliance/wasmtime/blob/main/docs/examples-fast-instantiation.md), [`struct.PoolingAllocationConfig.html`](https://docs.wasmtime.dev/api/wasmtime/struct.PoolingAllocationConfig.html)):**
  - To elide explicit bounds checks on 64-bit hosts, Wasmtime defaults to a **`4 GiB` virtual memory reservation + up to `4 GiB` guard region (`4–8 GiB` VA per linear memory)**! Explicitly bounds-checking instead slows execution by `1.2×–1.8×`, whereas using `32 MiB` guards keeps nearly all speed benefits at far lower VA cost.
  - `PoolingAllocationConfig` + `Config::memory_init_cow(true)` pre-allocates a bounded slot pool up front; steady-state instance teardown/reset is **a single `madvise`**, eliminating `mmap`/`munmap` churn and bounding RSS/VA deterministically.

#### First-Principles Math & Cliff Knee

1. **Physical RSS Wall (Resident Wasm Linear Memories):**
   - Idle uninstantiated worlds (`#13087`): `8–11 KB/world` → `100,000` idle worlds ≈ `0.8–1.1 GiB` (fine).
   - Resident instantiated Wasm guests touching their linear memory (`8.06 MiB` Roc min to `16 MiB` default):
     $$\text{1,000 active worlds} \times 8.06\text{–}16\text{ MiB} = \mathbf{8.06\text{–}16.0\text{ GiB\ RSS}}$$
     $$\text{10,000 active worlds (100×)} \times 8.06\text{–}16\text{ MiB} = \mathbf{80.6\text{–}160.0\text{ GiB\ RSS}}$$
   - A `16 GiB` Shape 3 VPS OOMs before reaching even `1,000` concurrently resident Roc Wasm worlds!
2. **Virtual Address Space & Linux `vm.max_map_count` Wall:**
   - Default Wasmtime on-demand allocator (`4–8 GiB` VA reservation + `2–4` VMAs per instance):
     - `1,000` active instances = **`4–8 TiB` VA**, `~2,000–4,000` VMAs.
     - `10,000` active instances (`100×`) = **`40–80 TiB` VA** (up to **62% of the entire 128 TiB 48-bit x86_64 user address space**!) and **`20,000–40,000+` VMAs** rapidly colliding with Linux's default `vm.max_map_count = 65,530` when combined with `redb` mmaps and thread stacks!
3. **File Descriptor (`RLIMIT_NOFILE`) Ceiling:**
   - Every open durable world holds `1` `FileJournal` FD (plus SQLite/redb FDs); every HTTP/WebSocket/SSH/Telnet client holds `1` TCP socket FD (by contrast, `iroh` QUIC multiplexes streams over 1 shared UDP socket!).
   - At `1,000` active worlds + `3,200` WebSocket/HTTP sessions = **`≥ 4,200` open FDs** — shattering standard Linux default `ulimit -n = 1,024` by **`4.1×`** before hitting even moderate community load!
4. **CPU / Scheduler Wall (`#15577` & `#13088`):**
   - Empirically verified on `main`: without fair quantum slicing, respawn fuel spinners caused **`27.859×` victim p99 degradation**; `256` active actors on 4 cores hit `1,007 s` p99; `10,000` active worlds stalled completely on 4 cores (`PR #18459`).

#### Root Cause & Mitigation Architecture (Heavy-Use + Local-First P2P)

1. **Wasmtime `PoolingAllocationConfig` + CoW (`memory_init_cow`) + Shared `InstancePre`:**
   - Configure `PoolingAllocationConfig` sized to the host's RAM budget (e.g., `16` slots on Shape 1 laptop, `128–256` slots on Shape 3 VPS, `512–1,024` slots per worker on Shape 4) with `max_memory_size = 16 MiB`, `memory_reservation = 16 MiB` (or `64 MiB` for 32-bit bounds elision where VA allows), `memory_guard_size = 32 MiB`, and `memory_init_cow(true)`. Pre-compile & cache `Module` + `InstancePre` by BLAKE3 hash so identical apps (`chess`, `checkers`, `irc`) share one compiled code image across all worlds!
2. **Guest Instance Hibernation (Decouple Open Sessions from Resident Wasm Slots):**
   - For turn-based and low-frequency worlds (chess, forums, notes, RPG lobbies), keep only lightweight session metadata + network streams resident (`~4–16 KB/session` `[Speculation]`), while **evicting idle Wasmtime linear memory slots back to the pool after `5–30 s` of turn inactivity** via `plaza_snapshot` (compressed snapshot `~10–100 KB` in RAM/disk).
   - Result (`[Speculation]`): **`10,000` open turn-based worlds multiplex cleanly over `128–256` pooled Wasmtime slots** (`2–4 GiB` total RSS instead of `80–160 GiB` — a **`40×` memory reduction**!), waking in `< 2–5 ms` from `InstancePre` + `plaza_restore`!
3. **File-Descriptor Hygiene & Startup Guard:**
   - Close `FileJournal` FDs for quiescent worlds (re-open lazily on write) or multiplex low-traffic worlds into a partitioned SQLite/redb journal table behind the same `WorldJournal` trait; emit a loud startup diagnostic when `RLIMIT_NOFILE < 2 * (max_open_worlds + max_sessions) + 256`; set `LimitNOFILE=65536` in `pkgs/id/nix/id-module.nix` and `#10697` systemd packs.
4. **Fair Guest Scheduler (`#15577`) + Hot-World Escalation (`IDEA-0034`, `IDEA-0457`):**
   - Keep Wasm guest burns strictly off Tokio's async I/O worker pool (dedicated bounded CPU pool + `GUEST_QUANTUM` epoch preemption + weighted fair queuing per account/world); escalate single worlds beyond `256` active participants via `IDEA-0034` (topic/region shards) or optional ECS simulation workers (`IDEA-0457`, Track D).

#### Concrete Load-Test Measurement Plan (Cliff 5)

- **Workloads (`world_bench.rs`):**
  1. `wasm_pool_churn`: `1,000` and `10,000` active turn-based worlds (`chess` / `territory` Wasm modules, `1` turn every `15 s` per world) multiplexed over `64` and `256` pooled Wasmtime slots with snapshot hibernation; measure RSS, VA size (`/proc/self/status` `VmSize`/`VmRSS`/`VmHWM`), VMA count (`/proc/self/maps`), FD count (`/proc/self/fd`), and wake-from-hibernation p50/p95/p99.
  2. `fd_ceiling_guard`: Run with artificial `RLIMIT_NOFILE = 256` to verify fail-fast startup warning and bounded open-FD count under `500` active worlds.
  3. Complete `#15577` 5+5 quiet-host `fuel_spin_isolation` runs on `amd` + `#13088` server-class 100× run.
- **SLO Pass/Fail Thresholds:**
  - `10,000` active turn-based worlds on `256` pooled slots: **peak RSS < 4.5 GiB**, **VA < 64 GiB**, **VMA count < 10,000**.
  - Wake-from-hibernation latency: **p99 < 15 ms**.
  - Open FDs: strictly **≤ `2 × active_write_worlds + active_tcp_conns + 128`**.
  - `fuel_spin_isolation` victim p99 ratio: **≤ `1.10×`** across 5 quiet-host reps (`#15577`).

---

## 2. Four Portable Hosting Shapes (`IDEA-0455` + `IDEA-0021`)

### 2.1 The Portability Invariant: Same World, Zero App Rewrites

Building on `IDEA-0021` (_Peer/hosted equivalence fixture_), `IDEA-0014` (_Separate store ports_), and `design_id6283_hosted_worlds_v1.md` §7 (F4 Parity Checklist), ID enforces one strict boundary:

> **Hosting Shape Portability Invariant:** A world artifact — its compiled `plaza_*`/`web_*` Wasm module (`modules/<blake3>.wasm`), `app.toml` capability/specialization manifest, signed journal, and content-addressed `BLAKE3` blobs — MUST execute **unmodified** across all four hosting shapes. Given identical signed inputs, policy snapshot, and causal cut, all four shapes MUST produce **byte-identical accepted event IDs, journal replay hashes, authority/refusal classes, and visible projections**.

Everything that differs across shapes (embedded `redb`/SQLite vs Postgres/D1/DO; loopback vs `iroh` QUIC+relay vs Cloudflare edge/NATS/Redpanda; local disk vs R2/B2/S3; quotas, billing, jurisdiction fencing, rate limits) lives **strictly behind platform ports**, never inside app code!

```
                    +---------------------------------------------------+
                    |    INVARIANT WORLD ARTIFACT (0 app-code edits)    |
                    |  Wasm module (BLAKE3) + app.toml + Signed Journal |
                    |            + Content-Addressed Blobs              |
                    +-------------------------+-------------------------+
                                              |
         +--------------------+---------------+---------------+--------------------+
         |                    |                               |                    |
         v                    v                               v                    v
  [SHAPE 1: Local]    [SHAPE 2: Friend P2P]          [SHAPE 3: Comm. Hub]  [SHAPE 4: Large Host]
  1 laptop, offline   Laptop + iroh ticket           VPS / Basement Box    Multi-node / Edge
  redb + local FS     ZERO central infra!            NixOS/systemd + S3/B2 NATS/Redpanda + R2/CDN
  mDNS / loopback     QUIC holepunch (+ dumb relay)  10-500 users, drills  1,000s users, TB, shards
         \                    \                               /                    /
          +---- Graduate up (id world migrate) ----->  <----- Evacuate down (id world evacuate) ----+
```

### 2.2 Detailed Architecture of the Four Hosting Shapes

#### Shape 1 — Local Machine Server (`id serve`)

- **Audience & Envelope:** 1 user (or household LAN), 0 external accounts, 0 monthly cost, 100% offline-capable.
- **Concrete Stack:** Single `id` binary; `.iroh-store/` (`redb` + local FS blobs), `events/events.redb`, `.id-worlds/<world>/journal.jsonl`, `.iroh-key` + `.id-keyset.jsonl`; loopback Web UI (`127.0.0.1:3000`) + TUI + stdio + optional mDNS LAN discovery (`--no-relay --no-gossip` for strict air-gap).
- **Verified Gaps on `main` to Close:** (1) Foreground-only — no daemon mode, systemd/launchd user service, or `id serve stop` verb (`IDEA-0431`, `operations/services.md:19`); (2) Unverified stale `.iroh-serve.lock` recovery after unclean power cut (`operations/services.md:201`); (3) No whole-node `id backup` / `id restore` verb (`operations/backup-and-restore.md:3`); (4) No automatic background `redb` compaction (risking `6.1×` disk bloat).

#### Shape 2 — Friend Connecting via `iroh` Ticket (`IDEA-0455`) — ZERO Central Infrastructure in the Path

- **Why Today's UX Fails Routine Users (`book/reference/cli-worlds.md:17-55`):** Today, inviting a friend requires **4 manual steps across 2 terminals**: (1) host invents `--world-admin-token` and launches `id serve --world --world-admin-token ...`; (2) host discovers their 64-hex node ID; (3) host runs `id world invite <64-hex-NODE> --name alice --admin-token ... --role guest`; (4) host manually copies TWO separate opaque strings (`<64-hex-NODE>` + `--capability <CAP>` + `--world <NAME>`) and friend runs `id world join <NODE> --capability <CAP> --world <NAME>`. Although `iroh-tickets = "1"` is already a dependency in `pkgs/id/Cargo.toml`, `id world invite` does not emit a bundled endpoint+capability ticket!
- **Target Zero-Ops UX Flow (`id share` / `id join` + Web/TUI "Invite Friend" Button):**
  1. **Host (1 command or 1 click):** Runs `id share chess --role player --expires 24h --uses 1` (or clicks **Invite Friend** in the running `id serve` UI). The local host starts the world if asleep, binds its `iroh` QUIC endpoint, mints an attenuated Ed25519-signed capability grant bound to `(world_id, nonce, role, expires_at, max_uses)`, bundles it with `iroh_base::EndpointAddr` into a canonical **`id://ticket/<base32>`** string (`~200–350 B`), and renders an ISO/IEC 18004 QR code (`id_core::qr`) right in the terminal/web UI.
  2. **Friend (1 command or 1 QR scan):** Runs `id join id://ticket/<base32>` (or pastes/scans in Web/TUI/mobile). Client decodes the ticket offline, runs **Track D pre-flight capability & specialization check** against `manifest_digest` (surfacing any missing local capability or platform divergence _before_ connecting!), and dials the host's `PublicKey` directly over `iroh` QUIC (mutual TLS 1.3 authenticated by the 32-byte Ed25519 key — **zero CA, zero DNS, zero login server**).
  3. **Local Revocation & Attenuation:** Host can revoke any ticket locally (`id world revoke <nonce>`) or attenuate a delegated invite (`--role spectator`, `--expires 2h`, `--uses 1`) with zero central coordination.
- **Explicit NAT Traversal & Symmetric-NAT Failure Analysis:**
  - **Direct Success Rate:** Per Tailscale's NAT traversal engineering analysis ([`tailscale.com/blog/how-nat-traversal-works`](https://tailscale.com/blog/how-nat-traversal-works), RFCs 4787/5382/5508), combining mDNS (LAN), IPv6, Endpoint-Independent Mapping ("Easy NAT") hole-punching, and birthday-paradox port spraying against one-sided "Hard NAT" achieves **>90% direct UDP connections** (with carrier CGNAT × home NAT currently tracked for empirical phone-leg verification in `#795` / `IDEA-0425`).
  - **Deterministic Failure Cases:**
    1. _Symmetric NAT × Symmetric NAT_ (e.g., corporate firewall ↔ strict carrier CGNAT): both sides allocate unpredictable per-destination external ports; UDP hole-punching fails.
    2. _UDP-Blocked Networks_ (enterprise/hotel/airplane Wi-Fi dropping all outbound UDP): QUIC over UDP cannot leave the LAN.
  - **Zero-Central-Infrastructure Preservation Ladder:**
    - **Rung 1 (Default — Pure Direct):** mDNS LAN / direct IPv6 / IPv4 QUIC hole-punching (QAD). Zero bytes leave the peer pair.
    - **Rung 2 (Symmetric×Symmetric Fallback — Dumb Encrypted Relay):** Fall back automatically to a stateless **`iroh-relay`** over HTTPS/443 ([`n0-computer/iroh/iroh-relay/README.md`](https://github.com/n0-computer/iroh/blob/main/iroh-relay/README.md), [`iroh.computer/docs/concepts/relay`](https://www.iroh.computer/docs/concepts/relay)). Crucially — preserving `research/federation.md:20-26`'s distinction between an **Iroh packet relay** and an **ID member relay / hosted backstop** — the relay forwards **only E2E-encrypted QUIC ciphertext**, holds **zero auth keys, zero world state, zero plaintext, and zero namespace authority**, and may be **self-hosted by a friend/community** (`--relay-url https://relay.friend.org` with optional `access.shared_token`), or use public n0 relays as an interchangeable dumb pipe. Shutting down or switching the relay breaks nothing about identity, tickets, or world data!
    - **Rung 3 (UDP-Denied Corporate Fallback):** Explicit upgrade to SSH exec frame transport (`IDEA-0214` / `#785`) or WSS/HTTPS relay (`#5811`) if operator/user configures a reachable tunnel.
    - **Honest UX & `--no-relay` Fail-Closed Guarantee:** UI ALWAYS displays the live transport path (_"Direct P2P · 14 ms"_ vs _"E2E Encrypted Relay via relay.example · 52 ms (relay sees ciphertext only)"_); if host or friend passes `--no-relay`, fallback is **strictly refused** with an explicit NAT-type diagnostic rather than silently relaying!

#### Shape 3 — Community Hub (Always-On VPS or Basement Box, 10–500 Concurrent Users)

- **Audience & Envelope:** Guilds, labs, friend groups, schools, local clubs running 10–500 concurrent users on a `$20–40/mo` VPS or basement Ryzen/NUC box (`IDEA-0258` `#10697`, `design_id6283_hosted_worlds_v1.md`).
- **Concrete Stack:** `id serve --world-host` managed by NixOS (`pkgs/id/nix/id-module.nix`) or systemd (`LimitNOFILE=65536`); strict process-boundary split (`operations/services.md:118` — public `iroh`/web endpoint vs owner-only Unix `host.sock` control plane and private-tunnel backends); local `redb`/SQLite (or local Postgres `#10175`) + Wasmtime `PoolingAllocationConfig` (64–256 slots) + turn-based hibernation; automated snapshots (`id host snapshots --every 6h --keep 7`) + scheduled restore drills & missing-success alarm (`#13744` `id host drill-status`); per-world disk/CPU/memory limits (`#13748`); optional Backblaze B2 (`$6.95/TB-mo`, 3× free egress) or Cloudflare R2 (`$15/TB-mo`, `$0` egress) cold blob offload; community-curated signed namespace lists (`registry.rs`) + moderation-as-apps; federated peering over `/id-sync/1`.
- **Capacity Estimate (`[Speculation]` grounded in verified baselines):** One 8-core / 32 GiB RAM / 2 TB NVMe basement box or VPS handles `5,000–10,000` asleep worlds (`~100 MiB` metadata), `100–500` active worlds (via `128` pooled Wasmtime slots + hibernation ≈ `2–3 GiB` RAM), `500` concurrent users, and `1–5 TB` of blobs (`$7–$35/mo` B2 offload) with zero central vendor dependency.

#### Shape 4 — Large Central Deployment (1,000s Concurrent Users, TB Graph + Blobs, Multi-Region)

- **Audience & Envelope:** Public backstops (`#6286` v4, `#6307`), mainstream zero-install browser/mobile onboarding (`IDEA-0052`), and large public worlds (1,000s concurrent users, 10–100+ TB graph + blobs).
- **Concrete Stack (Strictly Behind the Same ID Ports):**
  - **Edge & Tenancy Control Plane:** Single authoritative account/binding registry (`#15480` `IDEA-0422`), keyless-custody login (`#13710`), jurisdiction-restricted routing (`IDEA-0020`, `IDEA-0051` `#5528`/`#9935`) failing closed on missing bindings (`operations/services.md:213`).
  - **Compute Tier:** Multi-node Rust world-worker fleet (with Wasmtime pooling, hibernation, fair guest scheduler `#15577`, and optional ECS simulation workers `IDEA-0457`) and/or Cloudflare Workers + `UserDO` / per-tenant D1 (`#15538`) strictly respecting DO's verified `1,000 req/s` / `10 GB` and D1's single-threaded / `10 GB` ceilings; hot worlds escalate via `IDEA-0034` (Shed → Topic → Region → Native Spill `IDEA-0036` `#7572`–`#7574` → Hierarchy).
  - **Data, Fan-Out & Cold Archive Tier:** Hub-and-spoke SQLite/Postgres + **NATS JetStream** (`#10215`) / **Redpanda** (`IDEA-0443`) live change spine + monotonic-watermark Read Replicas (`#7573`) + **R2/B2 + CDN + `iroh-blobs` P2P swarm assist** (`#2261`/`#2262`) + **Parquet/S3 cold history archive** (`IDEA-0444`).
  - **Sovereignty & Zero-Lock-In Mandate:** Jurisdiction-fenced epoch migration (`IDEA-0050`; `#3404` control plane closed/landed in PR `#13167`, live follow-up `#3899`), signed resumable export/import (`#3810`, `#3402`), and **first-class bidirectional evacuation** back to Shape 3 or Shape 1!

### 2.3 Mandatory Portability Obligations Matrix

| Platform Obligation                                           | Shape 1: Local Machine                                                         | Shape 2: Friend via `iroh` Ticket                                                                            | Shape 3: Community Hub                                                                                                                           | Shape 4: Large Central Deployment                                                                                               |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------- |
| **1. App / World Code (`plaza_*` / `web_*`)**                 | Unmodified Wasm + `app.toml`                                                   | Identical unmodified Wasm + `app.toml`                                                                       | Identical unmodified Wasm + `app.toml`                                                                                                           | Identical unmodified Wasm + `app.toml` (refuses `portability=native` on Workers isolate up front, naming reason)                |
| **2. Storage Ports (`IDEA-0014`)**                            | Local `redb` + FS blobs + `FileJournal`; zero external DB                      | Same as Shape 1; serves verified Bao chunks directly to friend                                               | `redb`/SQLite/Postgres + WAL group commit + optional B2/R2 cold blob tier                                                                        | Hub-and-spoke SQLite/Postgres/D1/DO + R2/S3/Parquet cold tier + NATS/Redpanda change spine                                      |
| **3. Identity, Keys & Tickets**                               | Local `.iroh-key` + `.id-keyset.jsonl`; loopback/LAN auth                      | Ed25519 NodeId + signed attenuated `id://ticket/<base32>` + QR; local revocation                             | Host key (`host.key`) + community directory/roles + signed tickets & federated invites                                                           | Authoritative binding registry (`#15480`) + keyless-custody login (`#13710`); SSO credential strictly separate from user ID key |
| **4. NAT, Transport & Relay Posture**                         | Loopback + optional mDNS; `--no-relay` air-gap supported                       | Direct mDNS/IPv6/QUIC holepunch first; dumb E2E `iroh-relay` only for Sym×Sym NAT; `--no-relay` fails closed | Direct QUIC + public HTTPS/WSS/SSH/Gemini/Gopher listeners; private-tunnel backends                                                              | Multi-region edge QUIC/HTTPS/WSS + CDN + P2P swarm assist (`#2261`/`#2262`); native peers interoperate via signed-object bridge |
| **5. Pre-Flight Capability & Specialization Check (Track D)** | Evaluates `app.toml` cap expressions locally before run                        | Ticket embeds `manifest_digest`; friend client runs pre-flight & displays platform divergence before join    | Hub advertises server ceiling (`--world-allowed-caps`) + per-world specializations pre-connect                                                   | Edge advertises Worker/region ceilings (e.g., 64 MiB Wasm cap, no native ELF) pre-connect with typed shortfalls                 |
| **6. Lifecycle, Pooling & Quotas**                            | On-demand open; sleep on idle; small Wasm pool (`8–16` slots)                  | Auto-wake on valid ticket connect; sleep after friend leaves; explicit "host offline" honesty                | `live`/`asleep`/`archived` supervisor (`#6283`), Wasm pooling + hibernation, per-world disk/CPU/mem limits (`#13748`), fair scheduler (`#15577`) | Auto-hibernation, multi-world spill pools (`#7572`–`#7574`), sharding ladder (`IDEA-0034`), per-tenant quotas & abuse controls  |
| **7. Backup, Compaction & Restore Drills**                    | Whole-node `id backup`/`id restore` + periodic `redb` compaction + seed export | Same as Shape 1 + friend keeps local verified mirror/cache of joined world (`id world mirror`)               | Automated `id host snapshots` + scheduled `id host drill` + `drill-status` alarm (`#13744`)                                                      | Geo-redundant snapshots + continuous scratch-world restore drills + partition-local GC (`#9935`)                                |
| **8. Shape Migration (Graduate & Evacuate)**                  | Export signed `.idworld` + BLAKE3 blob closure to graduate to Shape 3/4        | Friend can fork or take over hosting from mirrored journal + blobs (`id world migrate`)                      | `id host export`/`import` + guided `id world migrate` (to/from Shape 1 or Shape 4) + petname redirect notice                                     | Fenced epoch migration (`#3404`), signed resumable export **AND** symmetric import (`GET/POST /v1/export                        | import`) + 1-command `id world evacuate` to Shape 1/3 |
| **9. Parity Oracle (`IDEA-0021`)**                            | Reference local replay hash                                                    | Direct-vs-relayed route-pair oracle (`federation.md:59`)                                                     | P6 local-vs-hosted journal/authority/ceiling parity (`#10698`)                                                                                   | Full differential history oracle (`IDEA-0423`): identical admitted IDs, projections, refusals & blob closure vs Shape 1         |

### 2.4 Graduation (`1 → 2 → 3 → 4`) and Evacuation (`4 → 3 → 1`) Protocol

Moving a world UP or DOWN the hosting ladder uses **one unified signed closure format** (extending `id host export`'s `.idworld` with an explicit BLAKE3 blob-closure manifest, reusing `IDBUNDLE` v1 / `#3810` conventions):

1. **Freeze / Fence:** Source host transitions the world to `quiescing` (or issues an epoch fence under landed `#3404` control plane / `#2819`), drains in-flight turns, and `fsync`s the final journal entry `H_final`.
2. **Signed Closure Export:** Source emits a verifiable bundle containing: (a) verbatim `journal.jsonl` + latest checkpoint + `modules/<blake3>.wasm` + `app.toml`; (b) a sorted `blobs.manifest` listing every referenced BLAKE3 hash (verified present); and (c) an Ed25519 signature over `(world_id, H_final, epoch, manifest_digest)` by the world owner / host key.
3. **Atomic Import & Replay Oracle at Destination:** Destination (`Shape 3` hub, `Shape 4` host, or `Shape 1` laptop) verifies the signature, fetches all listed BLAKE3 blobs (from bundle, direct peer, or swarm), replays the journal in a scratch world, and asserts `dest_state_hash == source_state_hash` **before** activating the world. Failed checks leave zero partial state.
4. **Pointer / Petname Handoff:** Owner signs a `WorldMoved { world_id, old_host, new_host_addr, epoch }` record published to their namespace/discovery stream (and old host if cooperative), allowing friends' clients to update their local petname bookmarks automatically after verifying the owner's signature!
5. **Hostile-Hub Evacuation (`Shape 4 → Shape 1`):** Because every participating client or mirror can continuously pull verified journal tails + BLAKE3 blobs while authorized, **even if a Shape 4 host refuses to cooperate or goes dark**, the world owner (or any authorized member with a verified mirror up to `H_last`) runs `id world evacuate --from-mirror` to re-host on their own laptop (`Shape 1/2`) or a Community Hub (`Shape 3`) with zero data loss up to the last synced frontier!
6. **Critical Gap Uncovered on `main`:** [`pkgs/id/book/operations/backup-and-restore.md:143`](https://github.com/developing-today/code/blob/main/pkgs/id/book/operations/backup-and-restore.md#L143) documents that `hosted-worker` exposes `GET /v1/export` with **no corresponding import/restore route**, and `id host export` covers single worlds while `id` has **no whole-node backup/restore or blob-closure migration verb**. Closing both gaps is tracked in `IDEA-TH-07` and `IDEA-TH-08` below.

---

## 3. First Standing Routine-User Reflection Memo (3 Months / 1 Year / 2 Years / 5 Years)

> _Fulfilling `PROMPT.md` §0 and §Track H: an unsentimental standing reflection written from the perspective of two routine users — **Maya** (casual friend-hoster running `id` on laptop + phone for 3–8 friends, zero sysadmin appetite) and **Devon** (community/world author running a 150-member Shape 3 NixOS/VPS hub with custom Roc worlds and occasional Shape 4 public worlds)._

### 3.1 After 3 Months — Daily Habit & First-Contact Friction

**What breaks daily habit if we get it wrong:**

1. **The 60-Second Invite Test (Maya):** Maya wants to start a chess game or shared photo board and drop a link in her family group chat. If inviting a friend takes two terminals, an admin token, a 64-hex node ID, and a separate capability string (today's `cli-worlds.md` flow), she quits on Day 2. Even with `id share`, the first time her non-technical brother taps the invite link on iPhone Safari, he expects a **zero-install browser experience** (or a crystal-clear pre-flight card explaining _"Playing via browser WebAssembly — install `id` native for offline & P2P speed"_).
2. **The Closed-Laptop Surprise (Maya):** Maya hosts a turn-based chess world on her laptop and closes the lid at 10 PM. When her friend tries to make a move at 10:15 PM, a cryptic `connection timed out` error feels broken. Routine users expect honest, plain-language state (`research-operations.md`): _"Maya's laptop is offline; your move is queued locally and will deliver automatically when either of you reconnects — or add a friend's hub as an offline backstop."_
3. **Async Notifications & Turn Presence (Maya & Devon):** Without lightweight "it's your turn in chess" / "@mention in phpBB" notifications across desktop and mobile (`IDEA-0026`), async worlds die quietly after week 3 because users forget to poll them manually.
4. **No Whole-Node Backup & Scary Key Loss (Maya):** By month 3, Maya has real family notes and 40 game logs in `.iroh-store/`. Today there is **no `id backup` verb** (`backup-and-restore.md:3`), and accidentally deleting `.iroh-key` destroys her identity with no guided onboarding wizard to back up her 24-word recovery seed (`id key export-seed`) or pair a second device!
5. **Author Debugging Pain (Devon):** Devon writes his first custom Roc world. When a player triggers a `10,000,000` fuel trap or a Gemini rendering mismatch, Devon cannot see _which input broke it_ without deterministic **time-travel replay from the world journal (`IDEA-0456`)** and a basic author observability panel (connected users, fuel p95, active capability grants, refusal counts — Track I).

### 3.2 After 1 Year — Accumulation, Entropy & Growing Pains

**What silently accumulates and starts creaking at Month 12:**

1. **Uncompacted Disk Bloat & Orphaned Blobs (Maya & Devon):** `redb` uncompacted files bloat up to **`6.1×`** (`cberner/redb` benchmark: `4.00 GiB` uncompacted vs `650 MiB` compacted); un-archived asleep worlds on Devon's basement box grow disk indefinitely (`design_id6283_hosted_worlds_v1.md` F3); deleted images/tilesets linger as unreferenced blobs without automated GC (`graph_gc.rs`, `#9935`) and human-readable storage dashboards ("Which world is eating 40 GB of my SSD?").
2. **App Upgrades Breaking Live Saved Worlds (Devon):** Devon wants to ship v2 of his guild RPG with an inventory system. Twelve months of player progress sit in v1 `journal.jsonl` files. Without first-class **versioned state migration hooks + automatic pre-upgrade rollback snapshots** (`#8546` `IDEA-0268`, Track I versioning), upgrading breaks saves — paralyzing world authors or fracturing communities!
3. **Spam, Sybils & Griefing in Public Worlds (Devon):** Once Devon lists his community hub on a public registry (`#6277`; `#10712` closed `2026-12-02`), throwaway Ed25519 keys probe his open worlds. He urgently needs **quotas-as-capabilities** (storage bytes, post rate, blob upload caps per role/account `#13748`), invite-tree provenance (_"who invited this spammer?"_), and **composable moderation apps** (shared block/ban lists he can subscribe to without surrendering authority to a central corp).
4. **Namespace Collisions & Silent Swap Anxiety (Maya & Devon):** Three popular forks of `"chess"` emerge across communities. Maya expects her `"chess"` shortcut to keep opening _her friends' world_ via local petname pinning — never silently hijacked because an upstream curator changed their opinion — while Devon wants transparent diffs when an upstream namespace list updates.
5. **Graduating a Popular Laptop World to a Hub (Maya → Devon):** Maya's cozy 5-person book club world now has 45 active members and her home Wi-Fi can't keep up. She expects a **guided 1-command migration (`id world migrate`)** to hand hosting to Devon's Shape 3 hub (preserving full history, blobs, member roles, and automatic petname redirect) — NOT manual `cp -a` over SSH!
6. **Personalization & Remixing (Maya & Devon):** Routine players want custom pixel sprites/tilesets (`Track F` user assets as constrained graph blobs), custom board themes (`#13816`), and one-click "fork this world to tweak the rules" (`IDEA-0043`).

### 3.3 After 2 Years — Ecosystem & Multi-Device Maturity

**What routine users take for granted as table stakes by Year 2:**

1. **Seamless Offline-First Multi-Device Sync (Maya):** Maya switches effortlessly between laptop, Android/iOS phone (`#7938`), and work web browser. Notes written on an airplane, moves played on the subway, and photos dropped on desktop converge cleanly with clear custody badges (`Saved on device` → `Accepted by peer` → `Backed up on hub`, `research-operations.md`), and selective blob sync so her 128 GB phone never tries to mirror her 2 TB desktop archive!
2. **Routine Key Rotation & Lost-Laptop Recovery (Maya):** Maya's laptop is stolen in Year 2. Because she enrolled her phone + two trusted friends as keyset guardians (`.id-keyset.jsonl`, `#13710`), she revokes the stolen device key, rotates to a new laptop key, and **retains admin ownership of all her worlds and historical reputation** — zero identity wipeout!
3. **Federated Cross-Community Discovery & Graph Search (Devon & Maya):** Users browse worlds, calculators, games, wikis, and templates across multiple independent hubs and curated registries (`#6277`; `#10712` & child slices `#18465`–`#18469` closed `2026-12-02`) with local-first faceted search that strictly respects capability visibility (`#13583` — never leaking private graph existence!).
4. **Portable History & Live Cross-World Dashboards (Devon):** Players expect verifiable match-audit trophies/ratings (`match_audit.rs`) that travel across worlds without platform lock-in, and power users build live-query dashboards (`Track C`) aggregating tasks, unread replies, and scores across 10 different worlds in their Default Layout View.
5. **Healthy Third-Party Client & Platform Ecosystem:** Community-built shells — high-FPS Kitty+Bevy companion terminals (`IDEA-0448`), fantasy-console hosts (`IDEA-0453`), e-ink/ESP32 desk displays (`#13646`), and native mobile clients — pass the platform conformance kit so users freely pick clients without breaking worlds.

### 3.4 After 5 Years — Long-Term Durability & Digital Commons

**What separates a lasting digital commons from an abandoned 2020s experiment at Year 5:**

1. **Zero-Bit-Rot Runnable Archives ("2026 Worlds Still Run in 2031"):** Maya opens her 2026 family trivia world five years later. Because the world archived its immutable `modules/<blake3>.wasm`, declared ABI version (`plaza_v1`), capability manifest, and signed journal, the 2031 `id` runtime still executes it cleanly — backed by a strict **deprecation & compatibility-shim policy (Track I)** that never strands old saved worlds when `Ui.roc` v3 or Roc 2.0 arrives!
2. **Multi-TB Personal & Community Archives with Transparent Cold Tiering:** Devon's community hub now holds `15 TB` of 5-year chat, wiki revisions, photos, audio, and game journals. Hot worlds live on NVMe; cold/archived worlds transparently tier immutable journals to **Parquet on S3/R2/B2** (`IDEA-0444`) and blobs to zero-egress cold buckets while remaining searchable locally and continuously verified by automated **scheduled restore drills (`#13744`)** so silent bit-rot is caught in weeks, not discovered during a disaster.
3. **Clean Evacuation from Dying or Hostile Large Hosts:** A major Shape 4 public host goes bankrupt or turns hostile in Year 4. Because `IDEA-0021` parity and bidirectional `id world evacuate` were enforced from Day 1, 500 communities evacuate their worlds (journals + full BLAKE3 blob closures + signed membership proofs) to Shape 3 basement hubs and Shape 1 laptops in a single weekend — **zero dead links (`id://`), zero lost history, zero hostage data**.
4. **Resilient Namespace Stewardship & Multi-Year Provenance:** Popular namespace curators have transparent governance and forkable signed lists (no single curator monopoly); every remixed world, sprite pack, and document revision carries a verifiable cryptographic provenance chain (`successor` / `derives-from`) spanning five years of creative lineage.

### 3.5 Priority-Order Implications for Phase 2 (`idea-inventory.toml`)

Phase 0 ordered its 457 items purely by static structural fan-out (`research-idea-inventory.md`). Folding this standing reflection memo into Phase 2's priority derivation yields **five concrete re-orderings**:

1. **Promote `IDEA-0455` (Ticket-Based Friend Hosting — Shape 2) from Tier 3 `inferred` to Top-of-Tier 2 (immediately behind Tier 1 foundations):** It is the single highest-leverage 3-Month habit maker AND continuously tests the zero-central-infrastructure invariant across every capability, transport, and UX change.
2. **Promote Whole-Node Backup, Automated `redb` Compaction, and Scheduled Restore Drills (`#13744` + `IDEA-TH-07`) into early Tier 2:** Without safe backup/recovery and compaction against `6.1×` `redb` bloat, users cannot trust real 3-Month / 1-Year personal data to ID.
3. **Promote Wasmtime Pooling + Snapshot Hibernation (`IDEA-TH-04`) and Waiter-Coalescing Group Commit (`IDEA-TH-02`) directly onto the `#13088` / `#557` Scale Critical Path:** These two runtime fixes remove the `40×` memory cliff (`160 GiB → 4 GiB` at `10,000` worlds) and `193 appends/s` fsync wall before any complex multi-node sharding is needed!
4. **Promote `IDEA-0215` (`#2261`/`#2262` Swarm Blob Fetch + Partial-Holder Re-Serving) ahead of Hosted CDN/Edge Optimizations:** Swarming slashes Shape 1–2 wake bursts by `>80×` and Shape 3–4 TB egress bills by up to `121×` (when paired with B2/R2), benefiting _every_ hosting shape simultaneously.
5. **Gate Shape 4 Production Launch (`IDEA-0052`) on Bidirectional Import/Evacuation Parity (`IDEA-TH-08`) and Keep Multi-Writer CRDT Journals Permanently Rejected:** Never launch a Shape 4 public host that can ingest users (`UserDO`) before `id world evacuate` + `POST /v1/import` + key-recovery drills prove users can cleanly leave back to Shape 1/3!

---

## Ideas for the inventory

### Updates to Existing Phase 0 Entries (`IDEA-0001..0457`)

Phase 2 aggregation should **update these 13 existing Phase 0 entries in place** (never creating duplicate IDs):

1. **`IDEA-0021` (`Peer/hosted equivalence fixture`, Tier 1, `hosting`):** Expand scope from 2-way peer/hosted parity to a **4-shape equivalence & round-trip evacuation oracle** (Local ↔ Friend Ticket ↔ Community Hub ↔ Large Deployment, verifying byte-identical journal replay hashes, refusal classes, and BLAKE3 blob closure across `graduate` and `evacuate`).
2. **`IDEA-0025` (`Hosted worlds and always-on hosting design line`, Tier 2, `#6276`, `#6284`–`#6286`):** Link Track H Shape 3/4 Portability Obligations Matrix (§2.3) and note that v1 packets P1–P4 & P6 are closed while P5 (`#10697`), v2 Q2 (`#13744`), and v2 Q4 (`#13748`) remain active.
3. **`IDEA-0034` (`Hot-world sharding escalation ladder`, Tier 2, `worlds-and-runtime`):** Cross-reference Wasmtime pooling + turn-based snapshot hibernation (`IDEA-TH-04`) as Rung 0 complements and ECS workers (`IDEA-0457`) as Rung 2/3 option for `>256`-participant real-time simulations.
4. **`IDEA-0035` (`Scale programme: measured limits at 10x and 100x`, Tier 2, `worlds-and-runtime`):** Update stale prose: `#13084`, `#13087`, and `#16266` are now `CLOSED`, and PR `#18459` (`2026-12-02`) recorded the `2026-11-30` 100× wall moving from assembly (`1,024` sessions) to the load phase (`0/10,000` tasks in `39 m 02 s` on a 4-core runner); server-class `#13088` remains open.
5. **`IDEA-0036` (`Spill v2: failover and read replicas, never parallel writers`, Tier 2, `#7572`–`#7574`):** Correct stale statement _"evaluate_spill still has no production callers"_ — `crates/id-worlds/src/world/spill_controller.rs` now wires `CursorAuthenticator` + residency + `WorldHandle::dispatch_spill_copy`; remaining `#7572` gap is deployed game-day failover timing.
6. **`IDEA-0038` (`Scale and performance hardening design line`, Tier 2, `#6281`, `#6304`–`#6307`):** Bind Track H's 5 quantitative cliffs and concrete load-test SLO plans (§1.1–§1.5) into `#6305` (v2 growth policy) and `#6307` (v4 public-server targets).
7. **`IDEA-0052` (`Hosted edition: Cloudflare Workers equivalence`, Tier 2, `hosting`):** Record verified Cloudflare platform bounds (`10 GB` DO storage, `1,000 req/s` DO soft ceiling, `128 MB` isolate, strictly single-threaded `10 GB` D1) and gate production rollout on bidirectional import/evacuation parity (`IDEA-TH-08`) in addition to `#2285`/`#3403`/`#15480`.
8. **`IDEA-0053` & `IDEA-0055` (`DoS suite, benchmark programme and adversarial CI tiering`, Tier 2, `#5685`, `#5893`):** Add Track H's 5 cliff test profiles (`graph_live_sub`, `journal_crypto_replay` + `group_commit_durability`, `swarm_burst_netem`, `namespace_herd_blackhole`, `wasm_pool_churn`) to the `#5893` tiered CI catalogue.
9. **`IDEA-0081` (`Scale feasibility: many worlds per node, 100x wall, hub ceiling`, Tier 3, `#557`, `#13088`, `#15056`):** Update live evidence: `#557` reopened `2026-12-02` at `426.224 ms` reference-laptop p99 (vs `2.018 ms` AWS runner); `#15056` logged its 3rd cancelled 10× CI runner run (`46619744596`); `#13088` awaits server-class host + runtime pooling/group-commit fixes.
10. **`IDEA-0215` (`Swarm fetch loop wiring into the get path and live multi-holder benchmarks`, Tier 3, `#2261`, `#2262`):** Link Track H §1.3 TB-scale egress economics (`$8,423/mo` S3 direct vs `$69.50/mo` B2 + 80% P2P swarm at `100 TB/mo`) and elevate Phase 2 priority; note draft PR `#18351` concurrent-holder slice.
11. **`IDEA-0425` (`Real-network validation: holepunch, deployments, owner-blocked tests`, Tier 3, `#795`, `#794`):** Bind `#795` (carrier CGNAT × home NAT phone leg) and `#794` (Cloudflare Tunnel relay kit) directly as empirical validation gates for Shape 2's NAT fallback ladder (§2.2).
12. **`IDEA-0455` (`Ticket-based friend hosting flow`, Tier 3 `inferred` → promote to Tier 2 `recorded`):** Enrich with exact `id share` / `id join` UX, `iroh-tickets` + signed attenuated capability `id://ticket/<base32>` + ISO-18004 QR format, pre-flight `manifest_digest` verification, dumb-relay Sym×Sym NAT fallback with `--no-relay` fail-closed guarantee, and local revocation.

### New Candidate Inventory Entries (TOML)

```toml
[[idea]]
id = "IDEA-TH-01"
title = "Query-coalesced live graph subscriptions by capability cohort"
statement = "Coalesce live graph and world-stream subscriptions by (normalized_query_hash, capability_cohort_hash) with adaptive tick batching and #805 delta resume tokens, cutting fan-out CPU from O(U*E) to O(C*E) across in-process local rings (Shapes 1-2) and NATS/Redpanda spines (Shape 4)."
area = "graph-and-query"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "pkgs/id/crates/id-store/src/stream_subscribe.rs", "pkgs/id/crates/id-store/src/graph_index.rs"]
depends_on = "IDEA-0003; IDEA-0014; #805 delta frames (closed/landed baseline, IDEA-0226)"
unblocks = "1,000+ concurrent subscriber worlds; #6305 growth policy; Shape 4 NATS/Redpanda fan-out"

[[idea]]
id = "IDEA-TH-02"
title = "Waiter-coalescing zero-loss group commit and streaming journal compaction"
statement = "Replace per-world unbatched fsync (5,180 us / ~193 appends/s) and loss-windowed Batched ack mode with a shared waiter-coalescing group-commit flusher acknowledging only post-fdatasync, paired with O(1)-memory streaming FileJournal compaction eliminating the +89.36 MiB 100k-entry RSS spike."
area = "store-and-data"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "pkgs/id/crates/id-worlds/src/world_store.rs", "doc/2026-11-23T07-53-00Z_design_scale_perf_stress_v1/2026-11-23T07-53-00Z_design_scale_perf_stress_v1.md"]
depends_on = "IDEA-0014"
unblocks = "#557 reference-laptop p99 < 50 ms; #13088 100x load phase; Shape 3/4 write density"

[[idea]]
id = "IDEA-TH-03"
title = "Weak-key-guarded Ed25519 batch verification and verified latest_id checkpoints"
statement = "Pre-filter Ed25519 verifying keys with VerifyingKey::is_weak() at admission (preventing ed25519-dalek verify_batch's ~21% weak-key non-determinism), enable parallel verify_batch/64..256 on cold replay, and anchor signed latest_id checkpoints so 1M-entry journal joins verify in O(tail) (< 50 ms) instead of 41.3 s serial CPU."
area = "authority-and-trust"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "https://github.com/dalek-cryptography/curve25519-dalek/blob/main/ed25519-dalek/README.md"]
depends_on = "IDEA-0006; IDEA-0449"
unblocks = "fast cold joins on 1M-entry journals; deterministic batch replay; IDEA-0456 time-travel replay"

[[idea]]
id = "IDEA-TH-04"
title = "Wasmtime PoolingAllocationConfig, CoW heaps, and turn-based snapshot hibernation"
statement = "Configure Wasmtime PoolingAllocationConfig with memory_init_cow, shared InstancePre, and tuned 32 MiB guard pages in id-worlds/sandbox.rs, and hibernate idle turn-based guest memories via plaza_snapshot so 10,000 open worlds multiplex onto 128-256 pooled slots (< 4.5 GiB RSS instead of 80-160 GiB RSS and 40-80 TiB VA)."
area = "worlds-and-runtime"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "pkgs/id/crates/id-worlds/src/sandbox.rs", "https://docs.wasmtime.dev/api/wasmtime/struct.PoolingAllocationConfig.html"]
depends_on = "IDEA-0259 (#15577)"
unblocks = "#13088 100x feasibility; #15056 10x density; Shape 3 VPS and Shape 4 multi-world hosting"

[[idea]]
id = "IDEA-TH-05"
title = "File-descriptor hygiene, lazy journal FD pooling, and RLIMIT_NOFILE startup guard"
statement = "Close FileJournal FDs for quiescent worlds with lazy reopen on write, set LimitNOFILE=65536 in NixOS/systemd service packs (#10697), and emit an actionable startup refusal/warning in id serve whenever RLIMIT_NOFILE cannot cover configured max_open_worlds + max_sessions."
area = "operations"
kind = "todo"
size = "S"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "pkgs/id/crates/id-worlds/src/world_hub.rs", "pkgs/id/book/operations/services.md"]
depends_on = "IDEA-0258 (#10697)"
unblocks = "10x/100x host stability on default Linux limits; Shape 3/4 operations"

[[idea]]
id = "IDEA-TH-06"
title = "Thundering-herd-proof namespace resolution: signed snapshots, jittered leases, negative LRU, and local petname immunity"
statement = "Distribute curated namespace snapshots as immutable signed blobs (R2/CDN/iroh-blobs), add +/-20% jittered Jini-style lease refresh, hub singleflight coalescing, bounded (<=16 MiB) negative caching, and offline local-petname fallback with explicit staleness badges during upstream outages."
area = "discovery"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "pkgs/id/crates/id-store/src/namespace_registry.rs", "pkgs/id/crates/id-sync/src/registry.rs"]
depends_on = "IDEA-0009; IDEA-0019; IDEA-0040"
unblocks = "viral hot-name survival (10k res/s); offline local-first naming immunity; #6277 public registry (#10712 closed 2026-12-02)"

[[idea]]
id = "IDEA-TH-07"
title = "Whole-node id backup/restore CLI, online redb compaction, and stale serve-lock recovery"
statement = "Add atomic whole-node id backup and id restore verbs covering .iroh-store, keys, events.redb, groups, registry, and worlds; schedule online redb compaction to prevent 6.1x uncompacted disk bloat; and add PID/flock-verified stale .iroh-serve.lock recovery after power loss."
area = "operations"
kind = "todo"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "pkgs/id/book/operations/backup-and-restore.md", "pkgs/id/book/operations/services.md", "https://github.com/cberner/redb/blob/master/README.md"]
depends_on = "IDEA-0170 (#13744); IDEA-0431"
unblocks = "3-month and 1-year routine-user data safety across Shapes 1-3"

[[idea]]
id = "IDEA-TH-08"
title = "4-shape world graduation/evacuation CLI and hosted-worker bidirectional import parity"
statement = "Ship id world migrate (graduate Shape 1->3->4) and id world evacuate (hostile-hub exit Shape 4->3->1 from mirror/export) over one signed journal + BLAKE3 blob-closure bundle with signed WorldMoved petname handoff, and add the missing POST /v1/import restore route to hosted-worker."
area = "hosting"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "pkgs/id/book/operations/backup-and-restore.md", "pkgs/id/hosted-worker/src/export.ts"]
depends_on = "IDEA-0021; IDEA-0050 (#3404 landed control plane); IDEA-0052"
unblocks = "zero platform lock-in across all 4 hosting shapes; 1-year growth and 5-year commons durability"

[[idea]]
id = "IDEA-TH-09"
title = "Unified BLAKE3-indexed object-bucket blob offload (R2/B2/S3) with CDN and swarm provider interop"
statement = "Eliminate the BLAKE3 (id-store) vs SHA-256 (hosted-worker R2) blob-addressing mismatch via BLAKE3 object keys or verified dual-digest manifests, exposing R2/B2/S3+CDN as an untrusted content-verified provider alongside iroh-blobs P2P swarm holders under LIST 8 budgets."
area = "store-and-data"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "pkgs/id/book/research/federation.md", "pkgs/id/crates/id-core/src/swarm.rs"]
depends_on = "IDEA-0014; IDEA-0215 (#2261/#2262); IDEA-0444; IDEA-0450"
unblocks = "45x-121x monthly egress reduction at 10-100 TB/mo; seamless Shape 3/4 cold blob offload"

[[idea]]
id = "IDEA-TH-10"
title = "Zero-install browser join bridge and honest offline-host queue UX for Shape 2 friend invites"
statement = "Pair id://ticket/<base32> friend invites with an optional zero-install browser WASM join flow (showing explicit pre-flight capability/performance diffs vs native) and honest offline-host UX explaining sleeping-laptop status, locally queued turns, and optional friend-hub backstop handover."
area = "clients-and-shells"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "pkgs/id/book/research/research-operations.md"]
depends_on = "IDEA-0455; IDEA-0447"
unblocks = "3-month casual friend onboarding; non-technical mobile/browser adoption"

[[idea]]
id = "IDEA-TH-11"
title = "Guided key-backup onboarding, selective mobile blob sync, and tested key-loss recovery drills"
statement = "Add first-run guided seed/guardian enrollment UX over .id-keyset.jsonl (#13710), selective on-demand blob sync budgets for mobile devices (#7938), and a repeatable lost-laptop recovery drill proving world-admin ownership survives key rotation."
area = "identity"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "pkgs/id/book/operations/backup-and-restore.md"]
depends_on = "IDEA-0026 (#7938); IDEA-0134 (#13710)"
unblocks = "2-year multi-device maturity without catastrophic identity or world loss"

[[idea]]
id = "IDEA-TH-12"
title = "Five-year runnable archive compatibility contract and automated standing reflection gate"
statement = "Codify versioned plaza_*/web_* ABI compatibility shims plus archived-world Parquet/S3 cold tiering so 2026 worlds replay identically in 2031, and embed the standing 3m/1y/2y/5y routine-user reflection check into Phase 2/4 aggregation PR checklists."
area = "operations"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md", "doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md"]
depends_on = "IDEA-0444; IDEA-0170 (#13744); IDEA-0268 (#8546)"
unblocks = "5-year digital-commons durability; continuous priority calibration in Phase 4"
```

---

## Candidate issues

### Existing Open Issues to Comment / Link (No Twin Issue)

Verified live `OPEN` in `developing-today/code` on `2026-12-02` — Phase 2 should comment linking Track H findings rather than filing duplicates:

- **Scale Spine & Empirical Ceilings:**
  - `#557` (_many worlds per node: 1,000 idle / 100 active_) — link Cliff 2 zero-loss group commit (`IDEA-TH-02`) and Cliff 5 Wasmtime pooling (`IDEA-TH-04`) to close the `426.224 ms` reference-laptop p99 gap.
  - `#6281`, `#6304`, `#6305`, `#6306`, `#6307` (_Scale & performance hardening core + v1–v4 ladder_) — link all 5 quantitative cliff analyses and SLO load-test plans (§1.1–§1.5) directly into `#6305` (growth policy) and `#6307` (public-server targets).
  - `#13088` (_100× feasibility run_) & `#15056` (_10× hub open-worlds ceiling_) — link Cliff 5 VA/RSS/FD math (`40–80 TiB` VA and `80–160 GiB` RSS without pooling/hibernation) explaining the 2026-11-30 `0/10,000` load-task wall.
  - `#15577` (_hub-level fair guest scheduler_) — link Cliff 5 scheduler SLO (`≤ 1.10×` victim p99 across 5 quiet-host reps) and Wasmtime pooling synergy.
  - `#5685` & `#5893` (_DoS suite & tiered CI benchmark programme_) — add the 5 Track H cliff load-test profiles to the shared generator & CI tiering matrix.
- **Spill, Swarm, Transport & Hosted Infrastructure:**
  - `#7572`, `#7573`, `#7574` (_Spill v2 phases 1–3_) — note `spill_controller.rs` progress on `#7572` and link Cliff 1 read-replica watermark fan-out (`#7573`).
  - `#2261` & `#2262` (_iroh-blobs swarm scheduler & partial-holder re-serving under LIST 8 budgets_) — link Cliff 3 TB egress breakdown (`$8,423/mo` S3 vs `$69.50/mo` B2 + 80% P2P) and wake-burst `tc netem` load-test plan.
  - `#794` & `#795` (_P7.5 deployments & P3.7 real-network holepunching_) — link Shape 2 NAT traversal matrix & dumb-relay fallback verification (§2.2).
  - `#10215` (_additive NATS stream adapter prototype_) — link Cliff 1 Shape 4 change-feed fan-out architecture (§1.1).
  - `#10712` _(closed `COMPLETED` `2026-12-02` along with child slices `#18465`–`#18469`; redirect live comment to `#6277`)_ (_discovery/public registry endpoint_) — link Cliff 4 hot-name storm math, signed immutable snapshot blobs, and local petname immunity (`IDEA-TH-06`).
- **Hosting, Operations, Tenancy & Sovereignty:**
  - `#6276`, `#6284`, `#6285`, `#6286` (_Hosted worlds v1–v4 design line_), `#10697` (_basement-cluster deployment pack_), `#13744` (_restore drills + drill-status alarm_), `#13748` (_lifecycle automation + per-world limits_) — link Shape 3/4 Portability Matrix (§2.3), `LimitNOFILE=65536` (`IDEA-TH-05`), and 1-Year/5-Year operational reflection findings.
  - `#15480` (_authoritative hosted account/binding registry_), `#15538` (_per-tenant D1 event log & blobs_), `#3899` (_world lifecycle & migration_), `#5528` & `#9935` (_jurisdiction-partitioned world blobs_) — link verified Cloudflare D1/DO ceilings (`10 GB`, single-threaded D1, `1,000 req/s` DO) and Shape 4 evacuation requirements (`IDEA-TH-08`).

### New GitHub Issues to File

Deduplicated against all 109 live open `app/id` issues (zero overlap with existing trackers):

1. **`feat(id): packaged ticket-based friend hosting flow (id share / id join + QR + dumb-relay fallback)`**
   - **Inventory IDs:** `IDEA-0455`, `IDEA-TH-10`
   - **Labels:** `app/id`, `kind/feature`, `priority/high`, `effort/m`
   - **Dependencies:** `iroh-tickets` (pinned in `Cargo.toml`), `id_core::qr`, Track D pre-flight (`IDEA-0447`)
   - **Evidence:** Today's 4-step, 2-terminal manual flow in `pkgs/id/book/reference/cli-worlds.md:17-55` blocks Shape 2 adoption; zero open issue tracks `IDEA-0455`.
   - **Acceptance Criteria:** (a) Single `id share <world>` command (and Web/TUI action) emits `id://ticket/<base32>` bundling `EndpointAddr`, `world_id`, `manifest_digest`, and Ed25519-signed attenuated capability + ISO-18004 QR; (b) `id join <ticket>` runs pre-flight check and connects directly over QUIC with zero central auth/storage/namespace dependency; (c) Symmetric×Symmetric NAT falls back transparently to configured/public dumb `iroh-relay` (ciphertext-only) with live path badge, while `--no-relay` fails closed with NAT diagnosis; (d) `id world revoke` immediately rejects revoked ticket nonces locally; (e) E2E test passes across loopback + emulated Sym×Sym NAT lab (`#795`).

2. **`perf(id-worlds): Wasmtime PoolingAllocationConfig, CoW memory images, and turn-based instance hibernation`**
   - **Inventory IDs:** `IDEA-TH-04` (unblocks `#13088`, `#15056`)
   - **Labels:** `app/id`, `kind/performance`, `priority/high`, `effort/l`
   - **Dependencies:** `#15577` (`PR #15797`)
   - **Evidence:** `crates/id-worlds/src/sandbox.rs:153-160,585-592` uses Wasmtime's default on-demand allocator (`4–8 GiB` VA reservation + `8–16 MiB` physical linear memory per active world = `80–160 GiB` RSS & `40–80 TiB` VA at 100×).
   - **Acceptance Criteria:** (a) `sandbox_engine()` supports `PoolingAllocationConfig` + `memory_init_cow(true)` + shared `InstancePre` + configurable guard sizes; (b) Idle turn-based worlds hibernate linear memory via `plaza_snapshot` while preserving live client sessions; (c) `world_bench` `wasm_pool_churn` proves `10,000` active turn-based worlds on `256` pooled slots stay `< 4.5 GiB` RSS, `< 64 GiB` VA, `< 10,000` VMAs, with wake-from-hibernation p99 `< 15 ms` and byte-identical state hash parity.

3. **`perf(id-worlds): waiter-coalescing zero-loss group commit and O(1)-memory streaming journal compaction`**
   - **Inventory IDs:** `IDEA-TH-02` (unblocks `#557`, `#13088`)
   - **Labels:** `app/id`, `kind/performance`, `priority/high`, `effort/l`
   - **Dependencies:** `IDEA-0014`
   - **Evidence:** `world_store.rs:62,135` unbatched append+`fsync` = `5,180 µs` (`≈193/s`), `Batched` mode carries a 63-event crash-loss window, and `100k`-entry compaction spikes RSS by `+89.36 MiB` (`#13087`).
   - **Acceptance Criteria:** (a) Shared host-level group-commit flusher coalesces concurrent appends onto one `fdatasync` and acknowledges only post-sync; (b) `group_commit_durability` achieves `≥ 5,000` durable appends/s on NVMe at p99 `< 15 ms` with `0` lost acknowledged entries across 50 `SIGKILL` crash-reopen trials; (c) Streaming compaction bounds peak RSS to `< 16 MiB` at `2k`, `100k`, and `1M` entries with byte-identical replay hashes.

4. **`perf(id-store): capability-cohort query coalescing and delta fan-out for live graph subscriptions`**
   - **Inventory IDs:** `IDEA-TH-01`
   - **Labels:** `app/id`, `kind/performance`, `priority/normal`, `effort/l`
   - **Dependencies:** `IDEA-0003`, `IDEA-0014`, `#805` _(closed/landed baseline, `IDEA-0226`)_
   - **Evidence:** `graph_index.rs` (3× `redb` SPO/POS/OSP tables) + `stream_subscribe.rs` per-caller re-evaluation faces an $O(U \times E)$ CPU cliff (`~10 cores` for 1 hot world at `1,000` users × `100 ev/s` `[Speculation]`).
   - **Acceptance Criteria:** (a) Live subscribers sharing `(query_ast_hash, capability_cohort_hash)` share one delta evaluation; (b) Configurable tick coalescing (`50–100 ms` feeds, immediate games) works identically over local in-process broadcast rings (Shapes 1–2) and NATS/Redpanda adapters (Shape 4); (c) `graph_live_sub` meets p99 `< 50 ms` interactive / `< 250 ms` feed at `1,000` subscribers with `0` cross-cohort capability leaks.

5. **`perf(id-events): weak-key-guarded Ed25519 batch verification and signed latest_id journal checkpoints`**
   - **Inventory IDs:** `IDEA-TH-03`
   - **Labels:** `app/id`, `kind/performance`, `kind/security`, `priority/high`, `effort/m`
   - **Dependencies:** `IDEA-0006`, `IDEA-0449`
   - **Evidence:** Serial `ed25519-dalek` `verify_strict` takes `41.3 s` for `1M` entries; `verify_batch` skips `is_weak()` and exhibits ~21% weak-key non-determinism unless keys are pre-filtered (`ed25519-dalek` v3 README L158–164).
   - **Acceptance Criteria:** (a) All verifying keys pass `VerifyingKey::is_weak()` rejection on admission before batching; (b) `verify_batch/64..256` with bisected fallback on failure cuts cold replay CPU by `≥ 2×` single-core (`≥ 8×` parallel); (c) Signed `latest_id` checkpoint anchors cut `1M`-entry verified cold join p99 to `< 50 ms`; (d) Adversarial weak-key + forged-entry fixtures fail deterministically `100/100` runs.

6. **`feat(id-sync): thundering-herd-proof namespace resolution (signed snapshots, jittered leases, negative LRU, offline petnames)`**
   - **Inventory IDs:** `IDEA-TH-06`
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`, `effort/m`
   - **Dependencies:** `IDEA-0009`, `IDEA-0019`, `#6277` _(`#10712` closed `2026-12-02`)_
   - **Evidence:** Synchronized TTL expiry on popular names (`"chess"`) creates `10k/s` miss storms; upstream outages must never break local petname resolution.
   - **Acceptance Criteria:** (a) Signed immutable curator snapshots distribute over `iroh-blobs` / CDN; (b) Resolvers apply `±20%` jittered lease refresh, hub singleflight coalescing, and `≤ 16 MiB` bounded negative LRU; (c) During simulated upstream blackhole, `100%` of cached local petnames resolve with explicit staleness badges; (d) `namespace_herd_blackhole` keeps origin QPS `≤ 50 req/s` under `10,000 res/s` storm.

7. **`feat(id-cli): whole-node id backup/restore, online redb compaction, and stale serve-lock recovery`**
   - **Inventory IDs:** `IDEA-TH-07`, `IDEA-TH-05`
   - **Labels:** `app/id`, `kind/feature`, `priority/high`, `effort/m`
   - **Dependencies:** `#13744`
   - **Evidence:** `operations/backup-and-restore.md:3,52,81` explicitly marks whole-node backup/restore and stale `.iroh-serve.lock` recovery unshipped; uncompacted `redb` bloats `6.1×` (`cberner/redb` benchmarks).
   - **Acceptance Criteria:** (a) `id backup <OUT>` / `id restore <IN>` atomically archive and verify all non-derivable node state (`.iroh-store`, keys, `events.redb`, `groups.jsonl`, registry, worlds) with hash manifest; (b) Periodic online `redb` compaction bounds disk bloat `< 1.5×` live size; (c) Stale `.iroh-serve.lock` after `SIGKILL` is safely detected via OS `flock`/PID liveness and recovered cleanly; (d) `id serve` enforces/warns on low `RLIMIT_NOFILE` and pools idle `FileJournal` FDs.

8. **`feat(id): 4-shape world graduation/evacuation (id world migrate / evacuate) and hosted-worker POST /v1/import parity`**
   - **Inventory IDs:** `IDEA-TH-08`, `IDEA-TH-09`
   - **Labels:** `app/id`, `kind/feature`, `priority/high`, `effort/l`
   - **Dependencies:** `IDEA-0021`, `#3404` _(closed/landed control plane; live migration `#3899`)_, `#15480`
   - **Evidence:** `operations/backup-and-restore.md:143` confirms `hosted-worker` has `GET /v1/export` with **no import/restore route**; `federation.md:57` records the `BLAKE3` vs `SHA-256` blob hash mismatch; zero-lock-in exit is mandatory before Shape 4 launch.
   - **Acceptance Criteria:** (a) `hosted-worker` implements verified `POST /v1/import` symmetric with `GET /v1/export` and unified BLAKE3 indexing; (b) `id world migrate` and `id world evacuate` move a world + complete BLAKE3 blob closure across all 4 hosting shapes with pre-activation replay-hash parity check and signed `WorldMoved` petname notice; (c) Round-trip Shape 1 → 3 → 4 → 1 fixture produces byte-identical state hashes and zero dangling blob references.

9. **`docs(id): five-year archive compatibility policy, key-recovery drill, and standing reflection checklist`**
   - **Inventory IDs:** `IDEA-TH-11`, `IDEA-TH-12`
   - **Labels:** `app/id`, `kind/design`, `priority/normal`, `effort/m`
   - **Dependencies:** `#13710`, `#7938`, `#8546`, `#13744`
   - **Evidence:** Track H 2-year/5-year reflection (§3.3–§3.4) identifies lost-laptop key recovery, mobile selective blob sync, and 5-year ABI compatibility shims as make-or-break durability requirements.
   - **Acceptance Criteria:** (a) Written ABI deprecation/compatibility-shim policy guaranteeing archived `plaza_v1`/`web_v1` Wasm worlds remain replayable across major runtime upgrades; (b) Executable lost-device keyset rotation & world-ownership recovery drill; (c) Standing 3m/1y/2y/5y reflection template linked from `pkgs/id/book/research/research-idea-inventory.md` for Phase 4 concepts.

---

## Verification & Citation Audit

- **Repository Grounding (Strictly Read-Only via GitHub API, Zero Local Touches):**
  - `developing-today/code` `main` inspected `2026-12-02` (`pkgs/id/Cargo.toml`, `pkgs/id/crates/id-worlds/Cargo.toml`, `pkgs/id/crates/id-worlds/src/{sandbox.rs,world_hub.rs,world_store.rs,world/mod.rs,world/spill_controller.rs}`, `pkgs/id/crates/id-store/src/{store.rs,graph_index.rs,stream_subscribe.rs,namespace_registry.rs}`, `pkgs/id/crates/id-core/src/swarm.rs`, `pkgs/id/book/research/{idea-inventory.toml,scale.md,research-measurement.md,research-operations.md,federation.md}`, `pkgs/id/book/design/{scale-hardening.md,hosted-editions.md,sync-fileops.md,residency-jurisdiction.md}`, `pkgs/id/book/operations/{services.md,backup-and-restore.md}`, `pkgs/id/book/reference/{cli-serve.md,cli-worlds.md,worker-poc.md,d1-journal-poc.md}`, `doc/2026-11-23T07-53-00Z_design_scale_perf_stress_v1/`, `doc/2026-11-16_design_id6283_hosted_worlds_v1.md`, `doc/2026-10-30T19-35-00Z_investigation_hot_world_sharding/`).
  - Live GitHub Issues inspected (`26` batched GraphQL issues + all `109` open `app/id` issues): `#557`, `#794`, `#795`, `#2261`, `#2262`, `#5685`, `#5893`, `#6276`, `#6281`, `#6304`–`#6307`, `#7572`–`#7574`, `#10697`, `#13084`, `#13087`, `#13088`, `#13744`, `#13748`, `#15056`, `#15480`, `#15538`, `#15577`, `#16266`, `#18437`.
- **Verified External Primary Sources (Live-Fetched `2026-12-02`):**
  1. `cberner/redb` README benchmarks — <https://github.com/cberner/redb/blob/master/README.md>
  2. SQLite Write-Ahead Logging — <https://www.sqlite.org/wal.html>
  3. `ed25519-dalek` v3 Benchmarks & Weak-Key Batch Caveat — <https://github.com/dalek-cryptography/curve25519-dalek/blob/main/ed25519-dalek/README.md>
  4. Wasmtime Fast Execution, Fast Instantiation & `PoolingAllocationConfig` — <https://github.com/bytecodealliance/wasmtime/blob/main/docs/examples-fast-execution.md>, <https://github.com/bytecodealliance/wasmtime/blob/main/docs/examples-fast-instantiation.md>, <https://docs.wasmtime.dev/api/wasmtime/struct.PoolingAllocationConfig.html>
  5. `iroh`, `iroh-blobs`, `iroh-tickets`, `iroh-relay` — <https://github.com/n0-computer/iroh>, <https://github.com/n0-computer/iroh-blobs>, <https://github.com/n0-computer/iroh-tickets>, <https://github.com/n0-computer/iroh/blob/main/iroh-relay/README.md>, <https://www.iroh.computer/docs/concepts/relay>
  6. Tailscale NAT Traversal & DERP — <https://tailscale.com/blog/how-nat-traversal-works>
  7. Cloudflare Workers, Durable Objects, D1 Limits & R2 Pricing — <https://developers.cloudflare.com/workers/platform/limits/>, <https://developers.cloudflare.com/durable-objects/platform/limits/>, <https://developers.cloudflare.com/d1/platform/limits/>, <https://developers.cloudflare.com/r2/pricing/>
  8. Backblaze B2 Pricing — <https://www.backblaze.com/cloud-storage/pricing>
  9. AWS S3 Standard & Data Transfer OUT Pricing (US East N. Virginia JSON) — <https://aws.amazon.com/s3/pricing/>, <https://b0.p.awsstatic.com/pricing/2.0/meteredUnitMaps/s3/USD/current/s3.json>, <https://b0.p.awsstatic.com/pricing/2.0/meteredUnitMaps/datatransfer/USD/current/datatransfer.json>
  10. Redpanda Architecture & OpenMessaging Benchmark — <https://docs.redpanda.com/current/get-started/architecture/>, <https://www.redpanda.com/blog/redpanda-vs-kafka-performance-benchmark>
  11. NATS Core & JetStream — <https://nats.io/about/>, <https://docs.nats.io/nats-concepts/jetstream>
