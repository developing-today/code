# Rust `io_uring` Thread-Per-Core Runtimes: `compio` (`v0.19`–`v0.20-beta.2`) vs. `monoio` & `tokio` (Late 2026)

- **Slug**: `rust-io-uring-compio-vs-monoio-and-tokio-late-2026`
- **Category**: Rust Async Runtimes & Performance Engineering
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Compio `v0.20` `io-compat-tokio` & Thread-Per-Core Tail-Latency Eval Starter](./compio-v020-tokio-compat-and-thread-per-core-fleet-eval-starter.md)
  - [Roc New Zig Compiler & Host ABI (2026)](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md)
  - [OpenBLAS 0.3.29–0.3.32 Refresh](./openblas-0329-to-0332-wasm128-arm64-sve-and-gcc15-fixes-2026-refresh.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Completion-based, thread-per-core Rust runtimes matured decisively in 2026, led by **`compio`** (`v0.19.2` Aug 18, 2026; **`v0.20.0-beta.2`** Dec 2026), which runs natively on Linux **`io_uring`** and Windows **IOCP** (plus kqueue/polling fallbacks) while adding **`io-compat-tokio`** so existing `h2`, `tonic`, and `tokio-rustls` crates run directly on `compio` streams ([compio-rs/compio Releases](https://github.com/compio-rs/compio/releases)). In production, Apache Iggy's two-year migration from `tokio` -> `monoio` -> `glommio` -> **`compio` + `io_uring` + shared-nothing thread-per-core** delivered modest throughput gains (10%–25% when `fsync`-bound at 1,000 MB/s) but dramatic tail-latency reductions: **23%–60% lower P95/P99** and **57%–92% lower P9999** ([RobustMQ Analysis, Mar 2026](https://robustmq.com/en/Blogs/57)).

## 2. Architecture & Late-2026 Capabilities (`compio v0.18` → `v0.20.0-beta.2`)

- **Completion vs. Readiness Model**: Unlike `tokio`'s readiness-based `epoll` loop (register fd -> wait for readiness -> issue syscall), `io_uring` / IOCP accepts submitted operation descriptors + owned buffers into a submission ring and posts results into a completion ring—eliminating redundant syscalls and cross-core work-stealing lock contention.
- **Why Apache Iggy Picked `compio` Over `monoio` and `glommio`** ([RobustMQ](https://robustmq.com/en/Blogs/57)):
  - **`monoio` (ByteDance)**: Validated the `io_uring` direction in H2 2024, but had an incomplete `io_uring` feature set and limited community maintenance outside ByteDance.
  - **`glommio`**: Technically mature, but upstream maintenance had stalled.
  - **`compio`**: Active cross-platform maintenance (`io_uring` + Windows IOCP + kqueue), Rust Edition 2024 (`v0.17.0+`), and clean architectural decoupling.
- **Headline `compio v0.19`–`v0.20.0-beta.2` Features** ([compio Releases](https://github.com/compio-rs/compio/releases)):
  - **`io-compat-tokio` (`#1120`)**: Implements `tokio::io::AsyncRead`, `AsyncBufRead`, and `AsyncWrite` on compat adapters, `PollFd`, and `TlsStream` so `h2`, `tonic`, and `tokio-rustls` work out of the box.
  - **Async Closures (`#1115`)**: `Dispatcher::dispatch` accepts `AsyncFnOnce` directly.
  - **UDP GSO/GRO & `compio-quic` (`#1050`, `#1125`, `#1162`)**: `UdpSocket::set_gro`, `max_gso_segments`, `SendStream::poll_stopped`, and `Connection::min_rtt`.
  - **Advanced `io_uring` Ops**: Multishot I/O (`ReadMulti`, `RecvMulti`, `AcceptMulti`), zero-copy `SendZc`/`SendMsgZc`, `io-uring-cqe32` (`Extra::big_cqe`), `NO_IOWAIT`, `SQPOLL` CPU affinity, `single_issuer` + deferred task run, `compio-actor`, and `tokio-console` integration (`#[compio::main(console)]`).
  - **Cancellation & Drop Safety (`#1104`)**: `Proactor` is strictly `!Send`; on drop, `ProactorBuilder::drop_timeout` (default 5s) cancels and waits for in-flight ops—intentionally **leaking** still-in-flight buffers past the timeout rather than freeing memory under the kernel (preventing use-after-free).

## 3. Benchmarks, Trade-Offs & Failure Modes

- **Tail Latency vs. Migration Cost**: Apache Iggy's Feb 2026 AWS 1,000 MB/s `fsync` benchmark cut P95/P99 by 23%–60% and P9999 by 57%–92%, but required a **two-year architectural rewrite** (consistent-hashed connection/storage sharding per pinned core, owned-buffer APIs, no `Send` across cores) ([RobustMQ](https://robustmq.com/en/Blogs/57)).
- **Zero-Copy Caveat**: `compio`'s own `v0.19.0` migration guide warns that `send_zerocopy` (`SendZc`) is **not always faster** than `send` due to completion-notification overhead on small payloads—always profile first.
- **Buffer Ownership Ergonomics**: Completion-based I/O requires passing owned buffers (`IoBuf`/`IoBufMut`, now `dyn`-compatible in `v0.20-beta.1`, with `as_uninit`/`copy_within` marked `unsafe` in `beta.2`), which complicates libraries expecting `&mut [u8]`.

## 4. Cross-Platform, Wasm & Android Implications

- **Linux / Windows / macOS / Android**: `compio` natively spans Linux (`io_uring` + polling fallback + kernel-version detection), Windows (IOCP + opt-in `windows-gro`), macOS/BSD (`kqueue`), and Android (`compio-fs` Linux/Android `splice` support).
- **Wasm**: Not applicable for browser Wasm (no `io_uring`/IOCP); keep core protocol/state logic runtime-agnostic so Wasm and `compio` share the same sans-I/O core.

## 5. Concrete Relevance to `developing-today/code`

- **`fleet` / `super` High-Throughput Storage & Messaging Services**: Stay on `tokio` for standard control-plane APIs, but evaluate `compio v0.20` (leveraging `io-compat-tokio` for `tonic`/`h2`/`tokio-rustls` and `compio-quic` with UDP GSO/GRO) for tail-latency-sensitive data-plane relays, log brokers, or disk-heavy `fsync` engines.
- **Sans-I/O Discipline**: Keep `id` protocol crates sans-I/O so they work cleanly on `tokio`, `compio`, Android, and Wasm without rewriting state machines.

## 6. Verification & Epistemic Notes

- **Verified Facts**: All `compio v0.16.1` through `v0.20.0-beta.2` features, PR numbers, `ProactorBuilder::drop_timeout`, `io-compat-tokio`, and UDP GSO/GRO details are verified directly from `compio-rs/compio` GitHub Releases; Apache Iggy's migration phases and Feb 2026 AWS tail-latency numbers are verified from RobustMQ's March 28, 2026 technical analysis.
