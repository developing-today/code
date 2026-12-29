# Research Supplement: Lock-Free Ring Buffers, Bounded Channels, and Load Shedding (Track D: D46-D48)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track D (D46 cache-line padding and Acquire/Release memory ordering in SPSC/MPSC ring buffers, D47 bounded channel backpressure vs. unbounded queue OOM cliffs in Tokio and crossbeam, D48 load shedding and drop-oldest vs. reject-new policies for ID sync and event pipelines)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID coordinates concurrent WebSocket fanout, file-watcher events, background indexing, and peer sync queues inside a single Rust process. Picking the wrong queue primitive or leaving channels unbounded turns brief downstream slowdowns into memory exhaustion and tail-latency collapse:

1. How do cache-line padding (`CachePadded`) and Acquire/Release atomics prevent false sharing and memory-ordering bugs in lock-free ring buffers?
2. Why do bounded Tokio and `crossbeam-channel` queues outperform unbounded channels under bursty overload?
3. When should an overloaded ID pipeline block (backpressure), drop oldest (telemetry/presence), or reject new requests immediately (load shedding)?

## 2. Primary Source Findings

### 2.1 Cache-Line Padding and Acquire/Release Ordering (D46)

On modern multi-core CPUs, hardware cache coherency transfers memory in 64-byte (or 128-byte on Apple Silicon / ARM64) cache lines. Placing a producer's `head` index and a consumer's `tail` index in the same cache line causes **false sharing**: every producer write invalidates the consumer's cache line, collapsing throughput. Wrapping hot atomic indices in `crossbeam_utils::CachePadded` aligns them to 128-byte boundaries (see [crossbeam-utils CachePadded Documentation](https://docs.rs/crossbeam-utils/latest/crossbeam_utils/struct.CachePadded.html)).

For correctness without heavy `SeqCst` fences on every operation, the Rustonomicon specifies pairing `Ordering::Release` on the producer's index store with `Ordering::Acquire` on the consumer's index load so all slot payload writes happen-before the consumer reads them (see [The Rustonomicon: Atomics and Memory Ordering](https://doc.rust-lang.org/nomicon/atomics.html)).

### 2.2 Bounded Channels vs. Unbounded OOM Cliffs (D47)

Both `tokio::sync::mpsc::channel(capacity)` and `crossbeam_channel::bounded(cap)` enforce an explicit in-memory ceiling, applying async or blocking backpressure when consumers fall behind (see [Tokio mpsc Channel Documentation](https://docs.rs/tokio/latest/tokio/sync/mpsc/index.html) and [crossbeam-channel Documentation](https://docs.rs/crossbeam-channel/latest/crossbeam_channel/)).

- **Unbounded queue hazard**: `unbounded_channel()` hides slow-consumer bugs during normal load and then crashes the entire node with an OOM kill during a burst or network partition. Reserve unbounded channels strictly for low-volume control/shutdown signals where capacity is structurally bounded by actor count.
- **Permit reservation (`reserve`)**: Tokio's two-phase `tx.reserve().await` guarantees cancellation safety -- a dropped future before `send` never loses a message or leaks queue capacity.

### 2.3 Load Shedding and Queue-Full Policies (D48)

When incoming request rate exceeds service capacity, queuing indefinitely increases queueing delay until every request times out -- doing useless work for clients that already gave up (goodput collapse). AWS Builders' Library recommends shedding excess load early at the ingress edge (returning `503 Service Unavailable` / `429 Too Many Requests` with `Retry-After`) while prioritizing health checks and active-session completions (see [AWS Builders' Library: Using Load Shedding to Avoid Overload](https://aws.amazon.com/builders-library/using-load-shedding-to-avoid-overload/)).

## 3. Design Implications for ID

| Pipeline Type                     | Queue Primitive & Policy                                              | Guardrail                                                                     |
| :-------------------------------- | :-------------------------------------------------------------------- | :---------------------------------------------------------------------------- |
| Durable writes / indexing         | Bounded `tokio::sync::mpsc` + `reserve().await` backpressure          | Never use unbounded channels for user-driven write streams                    |
| Live presence / cursor broadcasts | `tokio::sync::broadcast` or `watch` (drop-oldest / latest-value wins) | Slow WebSocket clients lag and resync rather than stalling all peers          |
| HTTP / RPC ingress                | Bounded concurrency limit + fast `503`/`429` load shedding            | Keep `/healthz` and `/readyz` outside the sheddable concurrency pool          |
| Hot lock-free counters            | `CachePadded<AtomicUsize>` with `Acquire`/`Release`                   | Prefer vetted crates (`crossbeam`, `tokio`) over hand-rolled `unsafe` atomics |

## 4. Open Questions and Follow-Up Hooks

- Which internal channels in `pkgs/id` currently use `unbounded_channel()` and should be converted to explicit bounded capacities with lag/drop metrics?
- Should slow WebSocket subscribers that lag past a configured ring buffer size receive an explicit "resync required" frame rather than silent message loss?

## 5. Primary Sources

1. [The Rustonomicon: Atomics and Memory Ordering](https://doc.rust-lang.org/nomicon/atomics.html)
2. [crossbeam-utils `CachePadded` Documentation](https://docs.rs/crossbeam-utils/latest/crossbeam_utils/struct.CachePadded.html)
3. [Tokio `mpsc` Channel Documentation](https://docs.rs/tokio/latest/tokio/sync/mpsc/index.html)
4. [crossbeam-channel Crate Documentation](https://docs.rs/crossbeam-channel/latest/crossbeam_channel/)
5. [AWS Builders' Library: Using Load Shedding to Avoid Overload](https://aws.amazon.com/builders-library/using-load-shedding-to-avoid-overload/)
   | Pipeline Type | Queue Primitive & Policy | Guardrail |
   | :--- | :--- | :--- |
   | Durable writes / indexing | Bounded `tokio::sync::mpsc` + `reserve().await` backpressure | Never use unbounded channels for user-driven write streams |
   | Live presence / cursor broadcasts | `tokio::sync::broadcast` or `watch` (drop-oldest / latest-value wins) | Slow WebSocket clients lag and resync rather than stalling all peers |
   | HTTP / RPC ingress | Bounded concurrency limit + fast `503`/`429` load shedding | Keep `/healthz` and `/readyz` outside the sheddable concurrency pool |
   | Hot lock-free counters | `CachePadded<AtomicUsize>` with `Acquire`/`Release` | Prefer vetted crates (`crossbeam`, `tokio`) over hand-rolled `unsafe` atomics |
