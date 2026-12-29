---
slug: compio-io-uring-thread-per-core-eval-for-fleet-and-atlas
title: "Evaluating compio Thread-per-Core io_uring for fsync-Heavy Fleet & Atlas Storage Engines"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md
  - aya-016-pure-rust-ebpf-probes-for-fleet-observability-on-linux-and-talos-starter.md
  - cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md
---

# Evaluating `compio` Thread-per-Core `io_uring` for `fsync`-Heavy `Fleet` & `Atlas` Storage Engines

## Executive Summary

Adopting **`compio` + Linux `io_uring` with a shared-nothing thread-per-core design** delivers dramatic tail-latency reductions on `fsync`-heavy append-only storage engines—demonstrated by Apache Iggy's 2024–2026 migration (`-92%` P9999 latency and `+18%` `fsync` throughput at 1,000 MB/s target load)—but **should not replace `Tokio` wholesale** across `Fleet` and `Atlas`. On low-connection or stateless HTTP/1.1 request/response services, `Tokio` (`epoll`) still outperforms `io_uring` by up to `+42%` (`HttpArena`, Dec 19, 2026), and `compio`'s owned-buffer (`BufResult`) + `!Send` programming model breaks drop-in compatibility with the `axum`/`tonic` ecosystem.

**Recommendation for `Fleet` & `Atlas`**: Enforce a strict **dual-runtime workload split**—isolate `compio` + `io_uring` strictly to dedicated, CPU-pinned append-only `fsync` log/storage engine partitions, keep all `axum`/`tonic` HTTP/gRPC control planes on `Tokio`, and deploy an explicit **Talos Linux custom `seccompProfile` (`Localhost`)** permitting `io_uring_setup`, `io_uring_enter`, and `io_uring_register` only for the storage daemon pods while keeping `io_uring` blocked for untrusted workloads.

---

## Architecture, Runtime Model & Workload Split

### Key Question 1: Workload Split (`compio` Storage Engine vs. `Tokio` Control Plane)

`Tokio` (readiness-based `epoll` + work-stealing thread pool) suffers two structural bottlenecks on `fsync`-heavy storage engines: (1) POSIX `fsync()`/`pwrite()` must be offloaded to `spawn_blocking` thread pools that saturate under high concurrent write bursts, and (2) work-stealing causes cross-core cache-line bouncing and scheduling-queue wait jitter (directly observed in both Apache Iggy and RobustMQ's `set_last_applied` Raft apply path).

`compio` solves this via **completion-based I/O (`io_uring` on Linux, `IOCP` on Windows)** paired with **thread-per-core shared-nothing execution**: each worker thread is pinned via CPU affinity to one physical core, owns a dedicated `io_uring` submission/completion ring, and handles a consistent-hashed slice of storage partitions with zero cross-thread locks.

| Plane / Component                                              | Recommended Runtime                | Rationale                                                                                                                        | Bridge Pattern                                                                                                                        |
| :------------------------------------------------------------- | :--------------------------------- | :------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------ |
| **Append-Only WAL / Segment Storage (`Atlas` / `Fleet`)**      | **`compio` (`io_uring` / `IOCP`)** | Eliminates `spawn_blocking` pool exhaustion & work-stealing jitter on `fsync` paths; 57%–92% P9999 latency drop under saturation | Pin 1 thread per physical NVMe/storage core; own fixed-capacity aligned buffers                                                       |
| **HTTP / gRPC Control Plane (`axum`, `tonic`, OIDC, Metrics)** | **`Tokio` (`epoll`)**              | `+42%` faster on stateless HTTP/1.1 (`HttpArena`); full compatibility with `hyper`, `tower`, `axum`, `tonic`, OpenTelemetry      | Run on separate control-plane cores; communicate with storage shards via bounded lock-free SPSC/MPSC queues or local Unix/TCP sockets |
| **Low-Connection / Edge CLI Daemons (`id`, `Launchpad`)**      | **`Tokio` (`epoll`)**              | `monoio` benchmarks confirm `epoll` has lower latency and overhead on single-core, low-connection workloads                      | Avoid `compio` complexity where disk `fsync` concurrency is not the bottleneck                                                        |

### Key Question 2: Kernel & Container Policy (`io_uring` Seccomp & Talos Linux on Threadripper Cluster)

`io_uring` is a stateful kernel subsystem accessed through three syscalls: **`io_uring_setup`**, **`io_uring_enter`**, and **`io_uring_register`**. Because `io_uring` has been a frequent source of Linux kernel privilege-escalation CVEs, Google's `gVisor` disables it by default, and Kubernetes `v1.33+` / CIS hardening guidance explicitly recommends blocking `io_uring` for general workloads via `seccomp`.

For the **Talos Linux Threadripper homelab cluster**:

1. **Default Hardening for General Pods**: Keep `machine.kubelet.defaultRuntimeSeccompProfileEnabled: true` (`RuntimeDefault`) and deploy a hardened default profile that explicitly returns `SCMP_ACT_ERRNO` on `io_uring_setup`, `io_uring_enter`, and `io_uring_register` for non-storage workloads.
2. **Scoped Allowlist for `compio` Storage Pods**: Provision a dedicated Talos `machine.seccompProfiles` entry (stored on-node at `/var/lib/kubelet/seccomp/profiles/fleet-compio-iouring.json`) that allows `io_uring_setup`, `io_uring_enter`, and `io_uring_register` while denying `ptrace`, `mount`, and unnecessary privileged syscalls, then bind it exclusively to `Fleet`/`Atlas` storage StatefulSets via `securityContext.seccompProfile: { type: Localhost, localhostProfile: profiles/fleet-compio-iouring.json }`.
3. **Audit & Verification Pipeline on Talos**: Validate the profile in staging using Talos's `SCMP_ACT_LOG` audit profile + `talosctl -n <node-ip> dmesg --follow --tail` and `talosctl -n <node-ip> get seccompprofiles`, verifying `Seccomp: 2` in `/proc/1/status` and confirming `io_uring` ring creation succeeds without `EPERM`.

---

## History, Evolution & Ecosystem Trajectory

- **Apache Iggy's Four-Phase Runtime Migration (2024–2026)**:
  1. _H1 2024 (`Tokio`)_: Hit scheduling-queue and blocking-pool ceilings around `10–12 GB/s` sequential reads and severe tail-latency spikes under `fsync`.
  2. _H2 2024 (`monoio` PoC)_: Proved thread-per-core `io_uring` eliminated scheduling jitter.
  3. _H2 2024 (`Glommio`)_: Technically mature, but rejected because upstream maintenance had stalled.
  4. _2025–2026 (`compio`)_: Selected for active maintenance, architectural decoupling, and cross-platform `io_uring` (Linux) + `IOCP` (Windows) support; Apache Iggy graduated to a Top-Level Apache Project in August 2026 and shipped `v0.9.0` (Sep 18, 2026) with Viewstamped Replication (VSR) clustering on `compio`.
- **Two-Year Migration Cost Warning**: RobustMQ's March 2026 analysis emphasizes that Apache Iggy's migration took **two years** because moving to completion-based I/O is a full-stack rewrite (runtime, network layer, and owned-buffer storage layer), not a drop-in executor swap.

---

## Benchmarks, Trade-Offs & Failure Modes

### Verified Performance Profile

| Benchmark / Scenario                | Metric           | `Tokio` (`epoll`)       | `compio` / `io_uring`  | Delta               |
| :---------------------------------- | :--------------- | :---------------------- | :--------------------- | :------------------ |
| **Iggy: 8 producers × 8 streams**   | P999 / P9999     | `2.36 ms` / `34.00 ms`  | `1.81 ms` / `6.51 ms`  | `-23%` / `-81%`     |
| **Iggy: 16 producers × 16 streams** | P99 / P9999      | `3.01 ms` / `86.30 ms`  | `2.05 ms` / `7.17 ms`  | `-32%` / `-92%`     |
| **Iggy: 32 producers × 32 streams** | P95 / P99        | `3.77 ms` / `4.52 ms`   | `1.62 ms` / `1.82 ms`  | `-57%` / `-60%`     |
| **Iggy: 16 partitions + `fsync`**   | Throughput / P95 | `843 MB/s` / `18.00 ms` | `992 MB/s` / `9.98 ms` | `+18%` / `-45%`     |
| **HttpArena HTTP/1.1 (Dec 2026)**   | Composite Score  | `3612` (`tokio`)        | `2545` (`tokio-uring`) | `Tokio` wins `+42%` |

### Failure Modes & Operational Risks

1. **Cancellation Safety & Owned-Buffer Leaks**: Unlike `epoll` where dropping a `Future` cancels readiness interest cleanly, an in-flight `io_uring` operation still owns the userspace buffer until the kernel posts a completion event; `compio` enforces owned `BufResult` types, meaning naive async cancellation can cause buffer retention or unexpected late writes.
2. **Threadripper NUMA & Core-Pinning Misconfiguration**: Pinning `compio` shards without respecting Threadripper CCX/NUMA topology or Kubernetes `Guaranteed` QoS CPU Manager (`static` policy) causes cross-NUMA memory stalls that erase `io_uring` gains.
3. **Kernel Security Surface**: Enabling `io_uring` cluster-wide weakens container isolation because `io_uring` executes in kernel context across shared rings; always restrict it via Talos `Localhost` seccomp profiles and `runAsNonRoot: true`.

---

## Cross-Platform, Wasm & Android Implications

- **Linux (`x86_64`/`arm64`) & Windows**: `compio` abstracts `io_uring` (Linux) and `IOCP` (Windows) plus `kqueue` fallback on macOS, enabling local developer parity without `#ifdef` forks.
- **Wasm & Android**: `io_uring` is **not available in browsers (`wasm32`)** and is heavily restricted by Android's SELinux/seccomp sandbox on consumer devices. `id`'s mobile/Wasm clients must stay on standard async abstractions (`Tokio`/Wasm futures), restricting `compio` strictly to server-side `Fleet`/`Atlas` Linux storage daemons.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Documentation & Published Benchmarks)

- Apache Iggy migrated from `Tokio` (`H1 2024`) through `monoio` and `Glommio` (rejected due to stalled maintenance) to `compio` (`io_uring`/`IOCP`) with shared-nothing CPU-pinned thread-per-core sharding, achieving `23%`–`60%` P95/P99 drops, `57%`–`92%` P9999 drops, and `843 -> 992 MB/s` (`+18%`) `fsync` throughput (`18.00 ms -> 9.98 ms` P95) ([RobustMQ Blog #57](https://robustmq.com/en/Blogs/57), [Apache Iggy Blog](https://iggy.apache.org/blogs/2025/11/17/websocket-io-uring/)).
- Apache Iggy graduated to a Top-Level Apache Project in August 2026 and released `v0.9.0` on September 18, 2026 with VSR clustering; it currently lacks Kafka-style key-based log compaction ([SoftwareMill](https://softwaremill.com/apache-kafka-vs-apache-iggy-same-log-different-engine/)).
- `HttpArena` (Dec 19, 2026) measured `tokio` (`3612`) outperforming `tokio-uring` (`2545`) by `+42%` on HTTP/1.1, and `monoio`'s benchmarks confirm `Tokio` wins on single-core low-connection workloads ([HttpArena](https://http-arena.com/frameworks/tokio-uring/), [monoio benchmark.md](https://github.com/bytedance/monoio/blob/master/docs/en/benchmark.md)).
- Talos Linux supports custom per-node seccomp profiles via `machine.seccompProfiles` mounted at `/var/lib/kubelet/seccomp/profiles/<name>.json` and referenced via `seccompProfile.type: Localhost` ([Talos Seccomp Docs](https://docs.siderolabs.com/kubernetes-guides/security/seccomp-profiles), [OneUptime Talos Seccomp Guide](https://oneuptime.com/blog/post/2026-03-03-set-up-seccomp-profiles-on-talos-linux/view)); `io_uring` uses `io_uring_setup`, `io_uring_enter`, and `io_uring_register` and is recommended to be blocked via seccomp for workloads that do not require it ([Syscalls in Kubernetes](https://dev.to/piyushjajoo/syscalls-in-kubernetes-the-invisible-layer-that-runs-everything-3f1p)).

### Vendor Claims

- Apache Iggy's authors report that `compio`'s architectural decoupling allowed implementing native completion-based WebSocket and storage paths without fighting Tokio's work-stealing scheduler ([Apache Iggy Blog](https://iggy.apache.org/blogs/2025/11/17/websocket-io-uring/)).

### Speculation & Open Engineering Questions

- **Exact `Atlas` / `Fleet` Tail-Latency Crossover**: Whether `Atlas`'s current write-ahead log write rate on NVMe RAID/DRBD in the Threadripper homelab is high enough to justify `compio`'s ecosystem split over a tuned `Tokio` + `fdatasync` group-commit batcher should be confirmed with a microbenchmark before committing to a rewrite.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Fleet & Atlas (Primary Targets)**: Keep control planes (`axum`/`tonic`) on `Tokio`; prototype a `compio` `io_uring` storage shard only for append-only `fsync`-saturated log/WAL engines, deployed on Talos Linux with `Guaranteed` QoS CPU pinning and a dedicated `Localhost` seccomp allowlist for `io_uring_*`.
- **Launchpad**: Add a `gungraun`/criterion tail-latency harness comparing `Tokio` group-commit vs. `compio` `io_uring` on NVMe before greenlighting any production runtime migration.
- **`id`, Super & Roc**: Stay on `Tokio` / standard portable runtimes; `io_uring` does not apply to Wasm or consumer Android clients.

---

## Bidirectional Cross-Links

- [Completion-Based Async I/O in Rust (2025–2026): `compio`, `monoio`, `tokio-uring` & `Glommio`](rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md)
- [Aya 0.16 Pure-Rust eBPF Probes for Fleet Observability on Linux & Talos](aya-016-pure-rust-ebpf-probes-for-fleet-observability-on-linux-and-talos-starter.md)
- [Cargo PGO & BOLT Release Pipeline with Gungraun Gates for `id` & `Fleet` (2026)](cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)

## Primary Citations

- [RobustMQ Blog — Tokio Scheduling Jitter & `io_uring`: Apache Iggy's Migration to `compio` (Mar 28, 2026)](https://robustmq.com/en/Blogs/57)
- [Apache Iggy Blog — Building WebSocket Protocol using `io_uring` & `compio` (Nov 17, 2025)](https://iggy.apache.org/blogs/2025/11/17/websocket-io-uring/)
- [SoftwareMill — Apache Kafka vs. Apache Iggy `0.9.0` (Sep 2, 2026)](https://softwaremill.com/apache-kafka-vs-apache-iggy-same-log-different-engine/)
- [HttpArena — `tokio-uring` vs. `tokio` HTTP/1.1 Benchmark (Dec 19, 2026)](https://http-arena.com/frameworks/tokio-uring/)
- [GitHub — `bytedance/monoio` `benchmark.md`](https://github.com/bytedance/monoio/blob/master/docs/en/benchmark.md)
- [Sidero Labs — Talos Linux Seccomp Profiles Documentation](https://docs.siderolabs.com/kubernetes-guides/security/seccomp-profiles)
- [OneUptime — How to Set Up Seccomp Profiles on Talos Linux (Mar 3, 2026)](https://oneuptime.com/blog/post/2026-03-03-set-up-seccomp-profiles-on-talos-linux/view)
- [Dev.to — Syscalls in Kubernetes & `io_uring` Seccomp Hardening (Mar 19, 2026)](https://dev.to/piyushjajoo/syscalls-in-kubernetes-the-invisible-layer-that-runs-everything-3f1p)
