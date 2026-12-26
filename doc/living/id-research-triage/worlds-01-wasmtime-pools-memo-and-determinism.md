# Research-Inventory Triage — Worlds & Runtime Part 1: Wasmtime Pools, Memoization, & Determinism

- **Snapshot commit**: `d1e7f23763b0c44ba2925e671ee868f507f3840c`
- **Generated (UTC)**: `2026-12-09T21:49:10Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 11 un-issued `worlds-and-runtime` + `operations` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0265`, `IDEA-0269`, `IDEA-0276`, `IDEA-0278`, `IDEA-0279`, `IDEA-0553`, `IDEA-0616`, `IDEA-0617`, `IDEA-0624`, `IDEA-0625`, `IDEA-0627`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21453`, `#21542`, `#12596`) and `pkgs/id/crates/id-worlds/src/` (`sandbox.rs:153-167`, `world_cache.rs:64-260`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (11 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                                                                   |
| ----------- | ---- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0265` | 3    | **Clustered -> Packet W1-D** | Keep Roc model state inside a per-world guest instance rather than host-side structures.                                                                                                  |
| `IDEA-0269` | 3    | **Clustered -> Packet W1-D** | Record compiler version/digest with each installed Roc module in source-only installs (`examples/roc-world/README.md:165`).                                                               |
| `IDEA-0276` | 3    | **Clustered -> Packet W1-C** | Visible-state guest cost experiment (verify render fuel depends on visible state rather than history length).                                                                             |
| `IDEA-0278` | 3    | **Clustered -> Packet W1-D** | World-VM Wasm portability contract for the hosted Worker edition.                                                                                                                         |
| `IDEA-0279` | 3    | **Clustered -> Packet W1-D** | Zig guest SDK F12.7 conformance run (`examples/zig-sdk/README.md:14`, follow-up on `#12596`).                                                                                             |
| `IDEA-0553` | 3    | **Clustered -> Packet W1-C** | Croquet TeaTime-style stateless input-reflector mode for deterministic pure / journal-pure (L1–L3) multiplayer worlds.                                                                    |
| `IDEA-0616` | 2    | **Clustered -> Packet W1-A** | Strict Deterministic Wasmtime Engine Pool (`DeterminismProfile::StrictV1`, `memory_init_cow=false`, NaN canonicalization, x86-64 vs ARM64 equality).                                      |
| `IDEA-0617` | 2    | **Clustered -> Packet W1-B** | Content-ID runtime execution memoization cache (`RuntimeMemoCache`) across L1–L6 with Nix CA early cutoff and singleflight deduplication.                                                 |
| `IDEA-0624` | 3    | **Clustered -> Packet W1-B** | Level 3 (`JournalPure`) nondeterminism capture interceptor (`time.now`, `time.tick`, `random.u64`, `players`, numeric kernels) + periodic signed checkpoint memoization.                  |
| `IDEA-0625` | 3    | **Clustered -> Packet W1-A** | Purity, Wasmtime NaN-canonicalization, and Content-ID memoization benchmark suite in `world_bench`.                                                                                       |
| `IDEA-0627` | 2    | **Clustered -> Packet W1-A** | Pooled Hub Wasmtime Engine (`RuntimeProfile::PooledHubV1`: `PoolingAllocationConfig`, `memory_init_cow=true`, `InstancePre`, turn-based hibernation for 10,000 worlds in `<4.5 GiB` RSS). |

## 2. Issue-Ready Packets

### Packet W1-A: Dual Wasmtime engine pools (`StrictV1` + `PooledHubV1`) and purity/memoization benchmark suite

- **Proposed title**: `feat(id-worlds): split Wasmtime engine pools (DeterminismProfile::StrictV1 vs RuntimeProfile::PooledHubV1) and add purity/memoization benchmarks`
- **Covers**: `IDEA-0616`, `IDEA-0627`, `IDEA-0625`
- **Problem statement**: `id-worlds/src/sandbox.rs:153-167` needs two strictly separated engine pools keyed by distinct `MODULE_CACHE_SALT`/`runtime_profile_id`: (1) `StrictV1` (`cranelift_nan_canonicalization=true`, `wasm_relaxed_simd=false`, `memory_init_cow=false`, `wasm_threads=false`) for certified L1/L2/L3/L6 cross-arch determinism, and (2) `PooledHubV1` (`PoolingAllocationConfig`, `memory_init_cow=true`, shared `InstancePre`, 32 MiB guard pages, turn-based hibernation) multiplexing 10,000 open hub worlds onto 128–256 slots (`<4.5 GiB` RSS), paired with `world_bench` overhead/speedup benchmarks.
- **Dedupe evidence**: Checked `#21453` (ID-PCAP-v1 capture/replay) and `#21542` (ECS execution); neither splits `StrictV1` vs `PooledHubV1` Wasmtime pools.
- **Acceptance sketch**:
  1. Implement `StrictV1` and `PooledHubV1` engine pools in `sandbox.rs` with distinct cache salts and cross-arch byte/fuel-equality fixtures.
  2. Add `world_bench` benchmarks covering StrictV1 NaN/CoW overhead, 10k-world pooled RSS, and L1/L2/L3 memoization speedups.

### Packet W1-B: Content-ID `RuntimeMemoCache` (L1–L6) and L3 `JournalPure` nondeterminism interceptor

- **Proposed title**: `feat(id-worlds): implement Content-ID RuntimeMemoCache (L1-L6) and L3 JournalPure nondeterminism capture interceptor`
- **Covers**: `IDEA-0617`, `IDEA-0624`
- **Problem statement**: `world_cache.rs:64-260` caches compilation only; adding domain-separated BLAKE3 runtime memoization across L1–L6 (with `fuel_spent <= caller_fuel_limit` sharing and singleflight dedup) plus the L3 `JournalPure` host interceptor (`time.now`, `time.tick`, `random.u64`, `players`, replay live-effect blocking with `JournalDivergenceError`, periodic signed checkpoints) enables O(K) cold joins and massive fan-out reuse.
- **Dedupe evidence**: Checked `#21453` (L6 ID-PCAP-v1); `RuntimeMemoCache` across L1–L6 and the L3 `JournalPure` interceptor are un-issued.
- **Acceptance sketch**:
  1. Extend `world_cache.rs` with `RuntimeMemoCache` (L1–L6 keys, singleflight dedup, fuel-bound sharing).
  2. Wire L3 nondeterminism capture and replay-mode live-effect refusal (`JournalDivergenceError`) with periodic signed checkpoints.

### Packet W1-C: Croquet TeaTime stateless input-reflector mode and visible-state guest cost experiment

- **Proposed title**: `feat(id-worlds): prototype Croquet TeaTime stateless input-reflector mode for L1-L3 worlds and visible-state fuel experiment`
- **Covers**: `IDEA-0553`, `IDEA-0276`
- **Problem statement**: Deterministic pure/journal-pure multiplayer worlds (L1–L3, no hidden server secrets) can slash hub compute via a stateless input-reflector/sequencer mode where peers execute locally with snapshot+tail late join, and we need the visible-state vs history-length render-fuel experiment to validate guest cost scaling.
- **Dedupe evidence**: Checked open `id-worlds` issues; neither input-reflector mode nor the visible-state fuel experiment is filed.
- **Acceptance sketch**:
  1. Prototype stateless input-reflector sequencer + local peer execution with snapshot-plus-tail late join for L1–L3 worlds.
  2. Run the visible-state vs history-length render-fuel experiment and record results in `research-measurement.md`.

### Packet W1-D: Guest-owned Roc model state, compiler provenance metadata, Worker Wasm portability contract, and Zig SDK conformance

- **Proposed title**: `feat(id-worlds): enforce guest-owned Roc model state, record compiler digest, publish Worker Wasm contract, and run Zig SDK F12.7 conformance`
- **Covers**: `IDEA-0265`, `IDEA-0269`, `IDEA-0278`, `IDEA-0279`
- **Problem statement**: Four small guest-runtime hygiene items remain un-issued: keeping Roc model state inside per-world guest instances, recording compiler version/digest with source-only installs (`examples/roc-world/README.md:165`), publishing the hosted Worker Wasm portability contract, and running the Zig guest SDK F12.7 conformance suite (`#12596`).
- **Dedupe evidence**: Checked open issues; none of these four concrete follow-ups have standalone open tickets.
- **Acceptance sketch**:
  1. Record compiler version/digest in module install metadata and run Zig SDK F12.7 conformance in CI.
  2. Publish the hosted Worker Wasm portability contract and audit guest-owned model state isolation.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0265` | 3 | **Clustered -> Packet W1-D** | Keep Roc model state inside a per-world guest instance rather than host-side structures. |
     | `IDEA-0269` | 3 | **Clustered -> Packet W1-D** | Record compiler version/digest with each installed Roc module in source-only installs (`examples/roc-world/README.md:165`). |
     | `IDEA-0276` | 3 | **Clustered -> Packet W1-C** | Visible-state guest cost experiment (verify render fuel depends on visible state rather than history length). |
     | `IDEA-0278` | 3 | **Clustered -> Packet W1-D** | World-VM Wasm portability contract for the hosted Worker edition. |
     | `IDEA-0279` | 3 | **Clustered -> Packet W1-D** | Zig guest SDK F12.7 conformance run (`examples/zig-sdk/README.md:14`, follow-up on `#12596`). |
     | `IDEA-0553` | 3 | **Clustered -> Packet W1-C** | Croquet TeaTime-style stateless input-reflector mode for deterministic pure / journal-pure (L1–L3) multiplayer worlds. |
     | `IDEA-0616` | 2 | **Clustered -> Packet W1-A** | Strict Deterministic Wasmtime Engine Pool (`DeterminismProfile::StrictV1`, `memory_init_cow=false`, NaN canonicalization, x86-64 vs ARM64 equality). |
     | `IDEA-0617` | 2 | **Clustered -> Packet W1-B** | Content-ID runtime execution memoization cache (`RuntimeMemoCache`) across L1–L6 with Nix CA early cutoff and singleflight deduplication. |
     | `IDEA-0624` | 3 | **Clustered -> Packet W1-B** | Level 3 (`JournalPure`) nondeterminism capture interceptor (`time.now`, `time.tick`, `random.u64`, `players`, numeric kernels) + periodic signed checkpoint memoization. |
     | `IDEA-0625` | 3 | **Clustered -> Packet W1-A** | Purity, Wasmtime NaN-canonicalization, and Content-ID memoization benchmark suite in `world_bench`. |
     | `IDEA-0627` | 2 | **Clustered -> Packet W1-A** | Pooled Hub Wasmtime Engine (`RuntimeProfile::PooledHubV1`: `PoolingAllocationConfig`, `memory_init_cow=true`, `InstancePre`, turn-based hibernation for 10,000 worlds in `<4.5 GiB` RSS). |
