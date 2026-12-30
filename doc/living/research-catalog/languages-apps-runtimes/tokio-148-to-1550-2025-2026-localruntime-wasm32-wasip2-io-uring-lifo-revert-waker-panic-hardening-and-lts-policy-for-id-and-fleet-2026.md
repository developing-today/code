# Tokio (`1.48`–`1.55.0`, 2025–Dec 2026): `LocalRuntime`, `wasm32-wasip2` Networking vs. `wstd`, Unstable `io_uring` CQE/Lock Hardening, LIFO Slot-Stealing Revert, `1.54.2` Waker Panic Safety & LTS Policy for `id` and `Fleet`

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Batch**: `research-library-lane3-b094-v1`
- **Researched**: 2026-12-26
- **Scope**: Rust async runtime architecture, work-stealing scheduling, `LocalRuntime`, `wasm32-wasip2` WASI 0.2 networking, unstable `io_uring` filesystem/ring hardening, panic-during-waker safety, and LTS/MSRV governance
- **Tracking**: `Refs #20785`

## Executive Summary

By December 2026, **Tokio `1.55.0`** (published December 20, 2026) remains the backbone async runtime for `developing-today/code` (`id`, `Fleet`, `Super`, `Iroh`, and `async-nats`). Between `1.48.0` (October 2025) and `1.55.0` (December 2026), Tokio shipped five operationally consequential shifts that directly affect our Rust services, Wasm components, and mobile/desktop apps:

1. **Stabilized `LocalRuntime` (`1.51.0`)**: Makes `!Send` single-threaded task execution a first-class runtime flavor without manual `LocalSet` boilerplate—ideal for thread-per-core workers, GUI/FFI threads, and `Rc`/`RefCell`-backed local-first state in `id`.
2. **`wasm32-wasip2` networking support (`1.51.0`) with sharp boundaries**: Enables `sync`, `macros`, `rt`, `time`, `io-util`, and raw TCP `net` inside WASI 0.2 components, while explicitly _not_ bridging `wasi:http/incoming-handler`, `tokio::fs`, DNS (`lookup_host`), multi-threading, or signals—making `wstd` (or `wstd` + `tokio` with `features = ["sync"]`) the right choice for HTTP-export Wasm components.
3. **Production scheduler & panic-safety hardening (`1.52.2`, `1.54.2`)**: Reverted `1.51.0`'s LIFO slot-stealing change (`#7431` → reverted in `#8100`) after real-world performance regressions (`#8065`), added a **`task schedule latency` metric** (`#7986`), and closed a cluster of **panicking-waker / double-panic** state corruption bugs in `1.54.2` (Dec 11, 2026).
4. **Gradual `io_uring` maturation behind Cargo features (`1.48` → `1.54.2`)**: Moved `io_uring` and `taskdump` from `--cfg tokio_unstable` flags to Cargo features, added `fs::open`/`write`/`rename`/`try_exists`, fixed cancelled open fd leaks (`#7983`), flushed CQE overflows (`#8277`), and moved cancelled `io_uring` resource release outside the ring lock (`#8785`).
5. **MSRV jump to Rust `1.85` (`1.54+`) and explicit LTS tracks**: `1.51.x` (LTS until **March 2027**, MSRV `1.71`) and `1.53.x` (LTS until **September 2027**, MSRV `1.71`) remain the pinned stability lanes while `1.54+` advances MSRV to Rust `1.85`.

---

## Release, MSRV & LTS Governance Matrix (December 2026)

Tokio maintains a rolling 6-month MSRV policy (only bumped on minor releases) and supports designated LTS minor branches with backported bugfixes for at least 12 months ([crates.io/crates/tokio](https://crates.io/crates/tokio); [Tokio GitHub](https://github.com/tokio-rs/tokio)).

| Release Track           | Status (Dec 2026)                 | Support / EOL       | MSRV       | Recommended Usage in `developing-today/code`                                  |
| ----------------------- | --------------------------------- | ------------------- | ---------- | ----------------------------------------------------------------------------- |
| **`1.43.x` / `1.47.x`** | EOL                               | Mar 2026 / Sep 2026 | `1.70`     | Upgrade immediately; no longer receives backports                             |
| **`1.51.x` LTS**        | Active LTS (`1.51.6+`)            | **March 2027**      | `1.71`     | Legacy MSRV-pinned crates only (`~1.51`)                                      |
| **`1.53.x` LTS**        | Active LTS (`1.53.1+`)            | **September 2027**  | `1.71`     | Conservative LTS floor if pre-`1.85` MSRV is needed (`~1.53`)                 |
| **`1.54.2` → `1.55.0`** | **Current Latest** (Dec 20, 2026) | Rolling minor       | **`1.85`** | **Default target** for `id`, `Fleet`, and `Super` (repo tracks Rust `1.100+`) |

---

## Release Evolution (`1.48.0` through `1.55.0`)

| Version               | Date               | Key Capabilities, Fixes & Regressions                                                                                                                                                                                                                                                                                                                                                              |
| --------------------- | ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`1.48.0`**          | Oct 14, 2025       | Switched `taskdump` and `io_uring` from `--cfg` flags to Cargo features (`#7655`, `#7621`); added `io_uring` support for `fs::write` (`#7567`), `File::open` (`#7617`), and `OpenOptions` (`#7321`); added `local` runtime flavor to macros (`#7375`, `#7597`).                                                                                                                                    |
| **`1.51.0` (LTS)**    | Early 2026         | Stabilized **`LocalRuntime`** (`#7557`); added **`wasm32-wasip2` networking support** (`#7933`); added `tokio::runtime::worker_index()` (`#7921`) and runtime names (`#7924`); introduced LIFO slot stealing (`#7431`, later reverted).                                                                                                                                                            |
| **`1.51.1`**          | Apr 8, 2026        | Fixed `io_uring` fd leak when cancelling open ops (`#7983`), surfaced Linux UDP `SO_ERROR` on `recv` (`#8001`), fixed semaphore reopen after `forget` (`#8021`).                                                                                                                                                                                                                                   |
| **`1.52.0`–`1.52.2`** | Apr 14–May 4, 2026 | **`1.52.2` reverted LIFO slot stealing (`#8100`)** due to performance regression (`#8065`); added `AioSource::register_borrowed` for I/O safety (`#7992`); fixed `mpsc` `len()` underflow (`#8062`), `OwnedPermit::release()` receiver wakeup (`#8075`), `RwLock` `max_readers != 0` (`#8076`).                                                                                                    |
| **`1.53.x` (LTS)**    | Mid 2026           | Last minor branch on MSRV `1.71`; designated LTS through September 2027.                                                                                                                                                                                                                                                                                                                           |
| **`1.54.0`–`1.54.1`** | Oct 19–21, 2026    | **Bumped MSRV to Rust `1.85`**; added **`task schedule latency` metric** (`#7986`) and `From<OwnedFd>`/`From<OwnedHandle>` for `File` (`#8266`); unstable `io_uring` added `fs::try_exists` (`#8080`), `fs::rename` (`#7800`), and **CQE overflow flushing** (`#8277`); `1.54.1` reverted timer runtime-handle removal (`#8692`).                                                                  |
| **`1.54.2`**          | Dec 11, 2026       | **Waker & double-panic hardening**: abort if dropping a caught panic payload panics (`#8869`), handle panicking join/LocalSet wakers (`#8867`, `#8870`), preserve `current_thread` driver when a waker panics during park (`#8880`), keep `JOIN_WAKER` consistent (`#8868`); unstable `io_uring` releases cancelled resources outside the ring lock (`#8785`) and fixes shutdown errors (`#8634`). |
| **`1.55.0`**          | Dec 20, 2026       | Latest stable release (`edition = "2021"`, `rust-version = "1.85"`), incorporating all `1.54.2` hardening.                                                                                                                                                                                                                                                                                         |

_Sources: [Tokio CHANGELOG.md](https://github.com/tokio-rs/tokio/blob/master/tokio/CHANGELOG.md), [Tokio GitHub Releases](https://github.com/tokio-rs/tokio/releases), [Tokio Cargo.toml](https://github.com/tokio-rs/tokio/blob/master/tokio/Cargo.toml), [LibHunt Tokio Changelog](https://rust.libhunt.com/tokio-rs-tokio-changelog?page=2)._

---

## Deep Dive: Four Key Architectural Trade-Offs

### 1. Work-Stealing LIFO Slot Revert & Tail-Latency Observability

Tokio's multi-threaded scheduler uses a per-worker **LIFO slot** to keep producer-consumer task handoffs hot in L1/L2 CPU cache. In `1.51.0`, Tokio allowed idle workers to steal directly from another worker's LIFO slot (`#7431`), but production benchmarks exposed measurable throughput/latency regressions (`#8065`), leading to a clean revert in `1.52.2` (`#8100`). Combined with the new **`task schedule latency` metric** (`#7986` in `1.54.0`), `Fleet` services can now directly measure queue delay between task wake and poll—separating genuine CPU saturation from cooperative starvation (missing `.await` yields or blocking calls on async workers).

### 2. Stabilized `LocalRuntime` vs. `current_thread` + `LocalSet`

Prior to `1.51.0`, running `!Send` futures required manually nesting a `LocalSet` inside a `current_thread` runtime and keeping `LocalSet::run_until` active—a recurring source of deadlocks and missed wakes when integrating with C/JNI/UI event loops or `Rc`-based local-first stores. `LocalRuntime` (`#7557`) plus macro support (`#7375`) makes `!Send` task spawning native on a dedicated thread, simplifying thread-per-core designs and FFI-bound threads without forcing `Arc<Mutex<T>>` across every internal data structure.

### 3. `wasm32-wasip2` Networking vs. `wstd` (WASI 0.2 Component Model)

Since `1.51.0` (`#7933`), Tokio compiles to `wasm32-wasip2` (Tier 2 since Rust `1.82`), but its scope is intentionally narrower than native OS targets ([wasmCloud Rust Wasm Guide, Jul 14, 2026](https://wasmcloud.com/docs/wash/developer-guide/language-support/rust/)):

| Capability on `wasm32-wasip2`                           | Tokio `1.51+`                              | `wstd` (`0.6+`)                      | Guidance for `id` / `Fleet` Wasm Components                                            |
| ------------------------------------------------------- | ------------------------------------------ | ------------------------------------ | -------------------------------------------------------------------------------------- |
| **Raw TCP listeners & outbound TCP**                    | Supported (`net`, `rt`, `io-util`, `time`) | Supported (`wstd::net`)              | Use **Tokio** when porting existing TCP services/protocols                             |
| **`wasi:http/incoming-handler` exports**                | **Not bridged**                            | **Supported** (`wstd` / `wstd-axum`) | Use **`wstd`** for HTTP-export Wasm components                                         |
| **Sync primitives (`Mutex`, `mpsc`, `oneshot`)**        | Supported (`features = ["sync"]`)          | Minimal                              | Safe to pair `wstd` + `tokio = { features = ["sync"] }` without polluting WASI imports |
| **`fs`, `lookup_host` DNS, `rt-multi-thread`, signals** | **Not supported**                          | WASI FS only / single-threaded       | Use WIT/WASI interfaces directly; verify with `wasm-tools component wit`               |

### 4. Unstable `io_uring` vs. Pure Completion-I/O Runtimes (`compio` / `monoio`)

Tokio's built-in `io_uring` support (now toggled via Cargo features rather than `--cfg` flags since `1.48.0`) focuses on offloading blocking filesystem operations (`File::open`, `write`, `rename`, `try_exists`) and hardening ring lifecycle edge cases (fd-leak fix `#7983`, CQE overflow flush `#8277`, lock-free cancelled resource release `#8785`). However, Tokio's core network reactor remains readiness-based (`epoll`/`kqueue`/`IOCP`). For workloads requiring end-to-end completion-based I/O and thread-per-core zero-copy buffers, see [Rust Completion I/O 2026 (`compio` vs. `monoio` vs. `tokio-uring`)](./rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md).

---

## Concrete Recommendations for `developing-today/code`

1. **Standardize Workspace Floor on `tokio >= 1.54.2` (prefer `1.55.0`)**: Our workspace already targets modern Rust (`1.100+`), so the `1.85` MSRV bump in `1.54+` is a non-issue—and `1.54.2`/`1.55.0` delivers the critical **panicking-waker / double-panic** fixes (`#8867`–`#8880`), the **`1.52.2` LIFO revert**, and the **`task schedule latency` metric**.
2. **Export `task schedule latency` & `worker_index()` in `Fleet` Telemetry**: Wire Tokio's `1.54` task schedule latency metric into `Fleet` Prometheus/Perfetto diagnostics to catch blocking-on-async regressions before they cause tail-latency spikes in `id-sync`, `Iroh`, or `NATS` consumers.
3. **Adopt `LocalRuntime` for `!Send` Thread-Pinned Subsystems**: Use `LocalRuntime` in `id` desktop/Android FFI worker threads and local-first SQLite/CRDT single-writer loops where `Send` bounds add unnecessary `Arc`/`Mutex` contention.
4. **Keep `wstd` for HTTP Wasm Components, Passive `tokio/sync` Only Where Needed**: When compiling WASI 0.2 components for `Fleet` or `Roc` host plugins, use `wstd` for `wasi:http/incoming-handler` and only pull `tokio` with `default-features = false, features = ["sync"]` (or `net`/`rt` specifically for raw-TCP components), verifying the resolved WIT world via `wasm-tools component wit`.

---

## Related Research Catalog Documents

- [Rust Completion I/O (2026): `compio`, `monoio`, `tokio-uring`, Thread-per-Core Tail Latency & HTTP Arena Trade-Offs](./rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md)
- [Rust `io_uring`: `compio` vs. `monoio` and `tokio` (Late 2026)](./rust-io-uring-compio-vs-monoio-and-tokio-late-2026.md)
- [WASI `0.3.3`: Cooperative Threading, HTTP Filter World & Rust `1.100` Tier-2 `wasm32-wasip3` (2026)](./wasi-033-cooperative-threading-http-filter-world-and-rust-1100-tier2-wasm32-wasip3-2026.md)
- [Rust Wasm Component Targets (`wasm32-none-component`, `wasm32-webp2`) vs. `wasm-bindgen` for `id` and `Roc` (2026)](./rust-wasm-component-targets-wasm32-none-component-and-wasm32-webp2-vs-wasm-bindgen-for-id-and-roc-2026.md)
- [Rust `1.101` (Dec 2026) Release Audit: Stabilizations, ABI, Cargo & Migration for `id`, `Fleet` and `Roc`](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)
- [Perfetto `v59`: Android/Linux Tracing, Rust SDK & PerfettoSQL (2026)](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)

---

## Primary Sources

- [Tokio Official CHANGELOG (`1.48.0`–`1.55.0`)](https://github.com/tokio-rs/tokio/blob/master/tokio/CHANGELOG.md)
- [Tokio GitHub Releases](https://github.com/tokio-rs/tokio/releases)
- [Tokio `crates.io` Package Page (MSRV & LTS Policy, Dec 20, 2026)](https://crates.io/crates/tokio)
- [Tokio `Cargo.toml` (`1.55.0`, `rust-version = "1.85"`)](https://github.com/tokio-rs/tokio/blob/master/tokio/Cargo.toml)
- [Tokio `v1.51.0` Release Discussion (`#8006`)](https://github.com/tokio-rs/tokio/discussions/8006)
- [wasmCloud — Rust Language Guide for WebAssembly (`wasm32-wasip2`, `tokio 1.51+` vs. `wstd`, Jul 14, 2026)](https://wasmcloud.com/docs/wash/developer-guide/language-support/rust/)
- [Docs.rs — Tokio `CHANGELOG.md` Mirror](https://docs.rs/crate/tokio/latest/source/CHANGELOG.md)
