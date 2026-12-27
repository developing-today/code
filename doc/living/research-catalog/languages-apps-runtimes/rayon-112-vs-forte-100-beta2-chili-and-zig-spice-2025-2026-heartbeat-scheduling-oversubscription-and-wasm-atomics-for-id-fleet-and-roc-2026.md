# Rayon (`1.11`–`1.12.0`) vs. Heartbeat Scheduling (`forte` `1.0.0-beta.2`, `chili`, Zig `spice`, and `par-core`/`par-iter`, 2025–2026): Low-Overhead Work Stealing, Thread-Pool Oversubscription, and `wasm-bindgen-rayon` (`1.3.0`) for `id`, `Fleet`, and `Roc`

- **Catalog lane**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status**: Living research note (baseline anchored December 26, 2026)
- **Tracking**: `Refs #20785`
- **Primary targets**:
  - [`rayon`](https://github.com/rayon-rs/rayon) `1.11.0` / `rayon-core 1.13.0` (August 12, 2025) & `1.12.0` (April 13, 2026) ([RELEASES.md](https://github.com/rayon-rs/rayon/blob/main/RELEASES.md))
  - [`forte`](https://github.com/NthTensor/Forte) `1.0.0-beta.2` (November 2026) ([Lib.rs](https://lib.rs/crates/forte); [crates.io dependencies](https://crates.io/crates/forte/dependencies))
  - [`chili`](https://lib.rs/crates/forte) (`0.2.x`, Rust port of Zig's `spice`), [`par-core` / `par-iter`](https://lib.rs/crates/par-iter) (`2.0.0`, SWC's switchable parallel iterator fork) ([kdy1 blog](https://kdy1.dev/2025-3-26-par-core-and-par-iter))
  - [`wasm-bindgen-rayon`](https://github.com/RReverser/wasm-bindgen-rayon) (`1.2`–`1.3.0`, 2025–2026)

## Executive Summary

**Rayon** remains Rust's default data-parallelism library for turning sequential iterators into data-race-free parallel loops, shipping `rayon 1.11.0` / `rayon-core 1.13.0` (August 12, 2025) and `rayon 1.12.0` (April 13, 2026) with MSRV `1.80`, `ParallelSlice::par_array_windows`, `max_num_threads()`, Stacked Borrows / provenance fixes discovered by `cargo miri`, and a soundness fix for parallel `Range<char>` across the `0xE000` surrogate boundary ([rayon RELEASES.md](https://github.com/rayon-rs/rayon/blob/main/RELEASES.md)).

However, across 2025–2026, real-world Rust systems (compilers like SWC, game engines like Bevy, and hybrid async+compute services) exposed two structural limits of classic eager Chase-Lev work stealing:

1. **Fine-grained task & synchronization overhead**: Eagerly pushing every recursive split onto a shared work-stealing deque penalizes shallow or microsecond-scale tasks (such as AST minification, ECS system graphs, or fine-grained tree walks). This drove adoption of **Heartbeat Scheduling** (from CMU's Acar/Rainey et al. [Heartbeat Scheduling](https://www.andrew.cmu.edu/user/mrainey/heartbeat/heartbeat.html)), popularized in Zig by **`spice`** (_"Fine-grained parallelism with sub-nanosecond overhead in Zig"_), ported to Rust as **`chili`** (`0.2.x`), wrapped in SWC's switchable **`par-core` / `par-iter` (`2.0.0`)**, and evolved into **`forte` (`1.0.0-beta.2`, November 2026)**—a unified parallel **and** async work scheduler combining heartbeat scheduling with lazy 16-job batch promotion ([NthTensor/Forte](https://github.com/NthTensor/Forte); [kdy1.dev](https://kdy1.dev/2025-3-26-par-core-and-par-iter)).
2. **Thread-pool oversubscription in multi-runtime processes**: Services in `developing-today/code` (`id`, `Fleet`, `Launchpad`, and `Roc` host runtimes) frequently combine an async I/O runtime (`tokio`), data-parallel CPU passes (`rayon` / `forte`), and linear-algebra or native kernels (`faer`, `colmat`/`threadteam-rs`, `OpenBLAS`). Running multiple uncoordinated global thread pools spawns $2\times$–$3\times$ the host core count, causing context-switch storms, L2/L3 cache thrashing, and tail-latency spikes.

For `developing-today/code`, the pragmatic 2026 rule is: keep **`rayon 1.12`** for coarse-to-medium data-parallel iterators behind an explicit, sized `ThreadPool` (never the unbounded global pool inside `tokio` servers), adopt **`par-core`/`par-iter`** or **`forte`** where fine-grained recursive/AST/ECS parallelism or unified async+compute scheduling dominates, and keep **`wasm-bindgen-rayon 1.3.0`** gated behind runtime `wasm-feature-detect` for COOP/COEP-isolated browser builds.

## Rayon `1.11.0`–`1.12.0` (`rayon-core 1.13.0`): 2025–2026 Changes & Soundness Hardening

| Release                                  | Date         | Notable Changes & Soundness Fixes                                                                                                                                                                                                                                   | Source                                                                 |
| ---------------------------------------- | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| **`rayon 1.11.0` / `rayon-core 1.13.0`** | Aug 12, 2025 | Bumped MSRV to Rust `1.80`; renamed `iter::repeatn` to `iter::repeat_n` (matching `std`); enforced a soft thread-pool cap exposed via `max_num_threads()`; fixed multiple Stacked Borrows and pointer-provenance issues caught by `cargo miri`                      | [RELEASES.md](https://github.com/rayon-rs/rayon/blob/main/RELEASES.md) |
| **`rayon 1.12.0`**                       | Apr 13, 2026 | Added `ParallelSlice::par_array_windows` (const-length `&[T; N]` windows); fixed an unsound bug in parallel `Range<char>` when the end bound is `0xE000` (just past the UTF-16 surrogate boundary), which previously could unsafely construct invalid `char` values | [RELEASES.md](https://github.com/rayon-rs/rayon/blob/main/RELEASES.md) |

### Classic Rayon Trade-Offs & Hidden Pitfalls

- **Strengths**: Zero-ceremony `par_iter()` ergonomics, battle-tested data-race freedom, implicit sequential fallback on `wasm32` targets when threading is not enabled, and strong support for heterogeneous workloads via adaptive splitting ([rayon-rs/rayon](https://github.com/rayon-rs/rayon)).
- **`*_init` closure frequency pitfall**: Practitioners profiling Rayon (`map_init` / `for_each_init`) note that the init closure runs per _job split_, not once per worker thread (e.g., hundreds of invocations across ~1,500 items on 10 cores); true per-worker scratch buffers require explicit thread-local storage (`thread_local` crate or pool-scoped state) rather than relying on `map_init` alone.
- **No continuation stealing**: Because Rayon runs on OS threads rather than stackless continuations, blocking inside a Rayon task (e.g., `std::sync::Mutex` contention or synchronous I/O) stalls the worker thread unless decoupled from the async executor.
- **Fine-grained overhead**: For microsecond tasks or tight `with_max_len(1)` splits, Rayon's deque pushes, atomic synchronization, and job-wrapper allocation can make parallel execution slower than a custom or heartbeat-scheduled loop.

## Heartbeat Scheduling: CMU Theory, Zig `spice`, Rust `chili`, `par-core`/`par-iter`, and `forte`

### How Heartbeat Scheduling Works

Classic work stealing pays a synchronization tax on _every_ potential fork point (`join(a, b)`), even when all workers are already busy. **Heartbeat Scheduling** ([CMU Heartbeat Scheduling](https://www.andrew.cmu.edu/user/mrainey/heartbeat/heartbeat.html)) inverts this cost model:

- Workers execute recursive fork-join branches **sequentially on their local stack** by default, touching zero shared atomics on the hot path.
- Only when a periodic **heartbeat** fires (or a worker's shared queue signals starvation) does a worker promote a deferred task onto a shared stealing structure.
- As a result, synchronization overhead is **strictly upper-bounded per time slice**, regardless of how finely the programmer writes recursive splits.

### Ecosystem Comparison (2025–2026)

| Runtime / Library           | Language & Latest Observed Version  | Scheduling Model                            | Async Support                              | Key Design Characteristics & Constraints                                                                                                                                                                                                                                                                                                                      |
| --------------------------- | ----------------------------------- | ------------------------------------------- | ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`rayon` / `rayon-core`**  | Rust `1.12.0` / `1.13.0` (Apr 2026) | Eager Chase-Lev work stealing               | No (OS threads; bridge via `oneshot`)      | Richest `ParallelIterator` ecosystem; `max_num_threads()` soft cap; implicit sequential Wasm fallback; Miri provenance-hardened ([RELEASES.md](https://github.com/rayon-rs/rayon/blob/main/RELEASES.md))                                                                                                                                                      |
| **`forte`**                 | Rust `1.0.0-beta.2` (Nov 2026)      | **Lazy Heartbeat Scheduling**               | **Yes** (`async-task` + `Future` spawning) | `const`-constructed static resizable `ThreadPool::new()`; **32-thread cap** per pool; `st3` lock-free bounded LIFO queue + `atomic-wait` futexes; promotes spawns in **batches of 16**; supports `worker.join`, `spawn`, and `forte::scope` ([NthTensor/Forte](https://github.com/NthTensor/Forte); [crates.io](https://crates.io/crates/forte/dependencies)) |
| **`chili`**                 | Rust `0.2.x` (2025–2026)            | Heartbeat scheduling (port of Zig `spice`)  | No                                         | Ultra-low-overhead `Scope::join` primitive; no built-in parallel iterators (pair with `par-iter`)                                                                                                                                                                                                                                                             |
| **`par-core` / `par-iter`** | Rust `2.0.0` (2025–2026)            | Pluggable (`rayon`, `chili`, or sequential) | No                                         | SWC's Rayon fork allowing libraries (`swc_ecma_transforms_base`) to switch backends or compile out parallelism on Wasm via Cargo features ([kdy1.dev](https://kdy1.dev/2025-3-26-par-core-and-par-iter); [Lib.rs](https://lib.rs/crates/par-iter))                                                                                                            |
| **`spice`**                 | Zig (`judofyr/spice`)               | Heartbeat scheduling                        | No                                         | Sub-nanosecond fork-join overhead in Zig; directly relevant reference for Roc's Zig compiler passes                                                                                                                                                                                                                                                           |

### Why `forte`'s Lazy Heartbeat Design Matters

Developed primarily for the Bevy ecosystem as a lower-overhead, lower-latency alternative to `rayon-core` (and optional `tokio`-like async executor), **`forte`** adds three notable refinements over raw heartbeat scheduling ([NthTensor/Forte](https://github.com/NthTensor/Forte)):

1. **No spin-stealing waste**: Because local work is promoted into shared queues at a capped frequency, idle workers do not burn CPU spinning in tight steal loops; they park cleanly via `atomic-wait` (cross-platform futex).
2. **Queue occupancy as backpressure**: An empty `st3` shared queue signals potential worker starvation (promote more work), while a full shared queue signals full pool saturation (suppress synchronization until drained).
3. **16-job spawn batching**: Newly spawned tasks stay thread-local until promoted in batches of 16, keeping short-lived tasks L1-cache-hot and reducing tail-end over-sharing.

**Verified limitation to watch**: `forte` currently caps participation at **32 threads per pool** (including both worker threads and external blocking callers) and is at `1.0.0-beta.2` as of November 2026—ideal for desktop/mobile/workstation apps (`Launchpad`, `Roc` compiler, games) and 16–32-vCPU nodes, but unsuitable as a single pool on 64–128-core Threadripper/EPYC servers without sharding or waiting for a higher thread cap.

## WebAssembly & Cross-Platform Implications (`wasm-bindgen-rayon 1.3.0`)

On `wasm32-unknown-unknown`, standard `rayon` silently falls back to sequential execution so crates compile without feature-flag gymnastics. Enabling real multi-core parallelism in the browser requires **`wasm-bindgen-rayon`** (`1.2`–`1.3.0`, tested with `nightly-2025-11-15` and verified unchanged on `1.3.0` in late-2026 Wasm stacks) ([RReverser/wasm-bindgen-rayon](https://github.com/RReverser/wasm-bindgen-rayon); [IFC-Lite Wasm Wide Arithmetic](https://ifclite.dev/docs/architecture/wasm-wide-arithmetic/)):

- **Browser security prerequisite**: Real Wasm threads require `SharedArrayBuffer`, which browsers gate behind **Cross-Origin Isolation** (`Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp`). Any `Launchpad` or `id` web surface embedding third-party iframes without CORP headers cannot enable COOP/COEP globally and must isolate Wasm-threaded views or fall back to single-threaded execution via `wasm-feature-detect`.
- **Toolchain & linker flags**: Requires nightly Rust (`rust-src`), `--target web` (so `WebAssembly.Module` can be shared across Web Workers), and explicit flags (`-C target-feature=+atomics,+bulk-memory`, `--shared-memory`, `--import-memory`, `--export=__wasm_init_tls`).
- **Library portability pattern**: Following SWC's **`par-core` / `par-iter`** pattern lets shared `id` / `Roc` crates compile cleanly to `wasm32-wasip2` / `wasm32-unknown-unknown` (sequential) while switching to `rayon` or `chili` on native targets.

## Architectural Relevance & Recommendations for `developing-today/code`

1. **Prevent thread-pool oversubscription across `tokio`, `rayon`, and `faer`/`OpenBLAS` in `id` & `Fleet`**:
   - Never call `rayon::par_iter()` on the implicit global thread pool inside a `tokio` worker thread. Construct an explicit `rayon::ThreadPoolBuilder` sized to a budgeted CPU quota (leaving headroom for `tokio` I/O workers and caller-owned BLAS teams like `colmat`/`threadteam-rs`) and dispatch CPU-bound batches via `pool.spawn` + a `tokio::sync::oneshot` channel.
   - Measure real contention with `tracy` / `perfetto` and `divan` / `codspeed` before tuning chunk sizes or switching schedulers.
2. **Evaluate `forte` / `chili` (and Zig `spice`) for fine-grained recursive workloads**:
   - In **`Roc`'s Zig compiler** and **`Launchpad`** UI/graph workloads where tasks are microsecond-scale and deeply recursive, heartbeat scheduling (`spice` in Zig, `chili` or `forte` in Rust) avoids Rayon's per-split atomic tax.
   - Respect `forte`'s **32-thread pool limit** on high-core-count Linux/homelab hosts (`Threadripper`)—keep `rayon 1.12` (with `max_num_threads()`) for >32-core batch compute.
3. **Adopt feature-gated parallelism (`par-core` pattern) in shared `id` crates targeting both native and Wasm/Android**:
   - Exposing a `parallel` Cargo feature that defaults to sequential on `wasm32` avoids pulling nightly `+atomics` or COOP/COEP requirements into every Cloudflare Workers / `workerd` or browser bundle, while still enabling full multi-core throughput on native Linux, macOS, and Android.

## Related Catalog Notes

- [Tokio 1.48–1.55.0 (2025–2026): `LocalRuntime`, `wasm32-wasip2`, `io_uring`, LIFO Revert, Waker Panic Hardening & LTS Policy for `id` and `Fleet`](./tokio-148-to-1550-2025-2026-localruntime-wasm32-wasip2-io-uring-lifo-revert-waker-panic-hardening-and-lts-policy-for-id-and-fleet-2026.md)
- [`colmat` 0.3.6 & `threadteam-rs` (Dec 2026): Caller-Owned Thread Teams & LAPACK 3.12 Validation vs. `faer` and OpenBLAS](./colmat-036-and-threadteam-rs-dec-2026-caller-owned-thread-teams-lapack-312-validation-vs-faer-and-openblas-2026.md)
- [`faer` 0.24.4 vs. OpenBLAS 0.3.33 (2025–2026): Pure-Rust SIMD Linear Algebra Microkernels & Hermetic Nix/Wasm Builds](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
- [Miri Tree Borrows & BorrowSanitizer (2025–2026): Rust Aliasing Provenance & Cross-Language FFI UB Detection](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
- [Divan & CodSpeed (2025–2026): Rust Benchmarking, CPU Instrumentation, Walltime & CI Noise](./divan-and-codspeed-2025-2026-rust-benchmarking-cpu-instrumentation-walltime-and-ci-noise-2026.md)
- [Tracy 0.13.1 & Rust `tracy-client` / `tracing-tracy`: Feature Flags & Security Boundaries vs. Perfetto and Samply](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md)
