# Latency Ladder (`100ms → 10ms → <1ms`), Tail Latency & Coordinated Omission

- **Status:** `Deep Research Complete`
- **Category:** `crosscutting`
- **Tracking Issue(s):** `#27692`, `#28444`, `#27667`, `#20785`
- **Related Entries:** [`samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md`](../languages-apps-runtimes/samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md), [`mold-30-rust-rewrite-vs-lld-and-wild-high-speed-linkers-2026.md`](../languages-and-runtimes/mold-30-rust-rewrite-vs-lld-and-wild-high-speed-linkers-2026.md), [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md), [`cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md), [`ux-mobile-accessibility.md`](ux-mobile-accessibility.md)
- **Last Updated:** `2026-12-29`

## 1. Overview

The **Latency Ladder** is a quantitative engineering discipline treating response latency as concrete orders-of-magnitude rungs: any measured operation hitting **100 ms** (human perception threshold for sluggishness) triggers a tracked issue and an architectural path to **10 ms** (fluid interactive/network-local budget), and ideally **< 1 ms** for local/cached reads and hot inner loops—while strictly separating **irreducible physical network RTT** from **local compute, serialization, and storage time**.

This refresh upgrades the baseline entry with tail-latency amplification math (_"The Tail at Scale"_), **Coordinated Omission** pitfalls in load generators, high-dynamic-range histogram structures (**HdrHistogram**, **DDSketch**), and browser/Wasm/Android frame-budget constraints.

## 2. Architecture / Mechanics / Specification

### 2.1 Reference Hardware & Perception Ladder (Order-of-Magnitude Anchors)

Grounded in Jeff Dean / Peter Norvig's latency hierarchy and interactive UI budgets:

- **Sub-microsecond (`< 1 µs`)**: L1 cache (~1 ns), L2 (~4 ns), L3 (~15–40 ns), main DRAM (~60–100 ns), uncontended mutex lock/unlock (~15–25 ns).
- **Sub-millisecond (`1 µs – 1 ms`)**: NVMe 4 KiB random read (~50–150 µs), local loopback RPC (~20–100 µs), SQLite/redb warm point lookup (~5–100 µs), BLAKE3 hash of 1 MiB on AVX2/AVX-512 (~200–400 µs).
- **Frame-budget rung (`1 ms – 16.67 ms`)**: **120 Hz mobile/desktop frame = 8.33 ms**; **60 Hz frame = 16.67 ms** (leaving only ~4–10 ms for game/app simulation + serialization + canvas/WebGL draw after compositor overhead).
- **Interactive perception rung (`10 ms – 100 ms`)**: Cross-region US RTT (~30–70 ms, speed-of-light in fiber ~200 km/ms round-trip = ~10 ms per 1,000 km), human perception of instant response (~100 ms).

### 2.2 Tail-Latency Amplification ("The Tail at Scale")

In Dean & Barroso's _"The Tail at Scale"_ (CACM 2013), if a single request fans out to $N$ independent backend shards or peers, each with a 99th-percentile slow probability $p = 0.01$, the probability that _at least one_ sub-request hits the tail is:

$$P(\text{slow}) = 1 - (1 - p)^N$$

At $N = 10$ shards, ~9.6% of user requests hit the tail; at $N = 100$ peers/shards, **63.4% of all user requests** experience p99 tail latency. Mitigations include **hedged requests** (issuing a secondary read after p95 delay), **tied requests**, **request batching** (eliminating per-message framing overhead), and **local-first optimistic reads** so network RTT is removed from the critical path.

### 2.3 Coordinated Omission & Accurate Percentile Recording

**Coordinated Omission** (coined by Gil Tene) occurs when a closed-loop benchmark client waits for response $i$ before sending request $i+1$: if the server stalls for 500 ms, the client sends _zero_ requests during that stall, recording only **one** 500 ms outlier instead of the hundreds of queued requests real users would have experienced—making p99 look artificially clean ([ClickHouse Engineering, Jul 2026](https://clickhouse.com/resources/engineering/percentiles-vs-averages)).

**Mandatory Measurement Rules:**

1. **Open-loop load generation (or intended-send-time correction)**: Schedule requests at a target arrival rate independent of response completion, or record `actual_finish - intended_send` to account for stalled intervals.
2. **Never average percentiles**: You cannot mathematically average p99 values across shards or runs; merge underlying histograms instead.
3. **Use mergeable, bounded-error histograms**:
   - **HdrHistogram** (Gil Tene): Fixed-precision logarithmic buckets with exact significant-digit error bounds across nanoseconds to hours; zero allocation on record; standard in JVM/Rust (`hdrhistogram` crate).
   - **DDSketch** (Masson et al., VLDB 2019): Relative-error quantile sketch with tiny memory footprint and exact mergeability across distributed nodes (used in Datadog / OpenTelemetry).
4. **Full reporting tuple**: Always report `p50`, `p95`, `p99`, `p99.9`, `max`, sample count $N$, cold vs warm split, CPU utilization, RSS, and byte throughput.

### 2.4 Cross-Platform, Wasm & Android Implications

- **Browser / Wasm (`requestAnimationFrame`)**: Single-threaded main-thread stalls (GC pauses, synchronous IndexedDB/localStorage, large JSON parse, unbatched DOM mutations) blow the **16.67 ms (60 Hz)** or **8.33 ms (120 Hz)** frame budget. Offload heavy crypto/sync/SQLite/Wasm compute to Web Workers or SharedArrayBuffer rings where COOP/COEP headers permit.
- **Android WebView (`:launchpad`)**: Touch-to-photon latency adds Android SurfaceFlinger/Choreographer vsync queuing (~16–33 ms); keep JS/Wasm input handling `< 4 ms` p99 so portrait/landscape arcade controls feel crisp.
- **Edge Workers (`workerd`)**: Separate cold-start isolate/Wasm instantiation from warm handler CPU time, and separate Durable Object intra-region RTT from client-to-edge RTT.

## 3. State of the Art & Prior Art

- **Jeff Dean & Peter Norvig** — _Latency Numbers Every Programmer Should Know_ (hardware hierarchy intuition).
- **Jeffrey Dean & Luiz André Barroso** — _"The Tail at Scale"_ (Communications of the ACM, Feb 2013) — fan-out amplification and hedged requests.
- **Gil Tene** — _"How NOT to Measure Latency"_ & **HdrHistogram** — Coordinated Omission diagnosis and high-dynamic-range latency recording.
- **Charles Masson, Jee E. Rim, Homin K. Lee** — _DDSketch: A Fast and Fully-Mergeable Quantile Sketch with Relative-Error Guarantees_ (VLDB 2019).

### Key Trade-Offs & Verified Failure Modes

1. **Closed-Loop Benchmarks Masking Stalls (Verified)**: Standard `criterion` loops measure single-operation service time, not queuing/tail behavior under realistic arrival rates; use open-loop harnesses for RPC, sync, and room-delivery paths.
2. **Mean/Median Blindness (Verified)**: Optimizing mean latency while ignoring GC/fsync/compaction pauses leaves p99 unchanged—yet users and fan-out callers feel p99.
3. **Batching vs Latency Trade-Off (Verified)**: Aggressive batching maximizes throughput (e.g., Super room fan-out) but adds a floor of `batch_window / 2` latency; tune adaptive flush thresholds (flush immediately when idle, batch only under backpressure).

## 4. Related Entities for Recursive Discovery

- [`samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md`](../languages-apps-runtimes/samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md) — Hardware PMU counters, TMA, Roofline, and `samply`/`perf` attribution.
- [`mold-30-rust-rewrite-vs-lld-and-wild-high-speed-linkers-2026.md`](../languages-and-runtimes/mold-30-rust-rewrite-vs-lld-and-wild-high-speed-linkers-2026.md) — Developer-loop build latency ladder.
- `hdrhistogram-ddsketch` (queued) — Deep comparison of HdrHistogram vs DDSketch vs t-digest for distributed telemetry and OpenTelemetry histograms.
- `client-side-prediction-rollback` (queued) — GGPO/lockstep rollback netcode for masking physical RTT in multiplayer arcade games.

## Supplemental: Relevance to `developing-today/code`

- **`#27692` (`id-store` graph range latency)**: Verified 40-byte graph range p95 `11.987 ms` (target `< 1 ms` warm). Next step: profile warm vs cold range scans with `[profile.profiling]` + `samply` and record HdrHistogram `p50`/`p95`/`p99`/`p99.9` distributions.
- **Super room peer delivery (`#28444`)**: Baseline measured `681.5 ms` p95 at 96 guests pre-batching (classic fan-out + per-message framing amplification); batched run evidence is audited in Wave 3 and should be verified with open-loop load generation to rule out Coordinated Omission.
- **ROC Arcade (`doc/roc-arcade-program/`)**: Every arcade game loop should budget `< 4 ms` p99 simulation + render per frame on mid-tier Android WebView to stay safely inside both 60 Hz (`16.67 ms`) and 120 Hz (`8.33 ms`) frames.
