# Linux `io_uring`, Rust Completion Runtimes & Android/Container Seccomp Constraints

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b016-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

Linux **`io_uring`** eliminates syscall and context-switch overhead by exchanging asynchronous I/O submission queue entries (SQEs) and completion queue entries (CQEs) through shared memory rings with the kernel—approaching SPDK's performance without abandoning the kernel VFS or TCP/IP stack ([io_uring, SPDK & Kernel Bypass Wars](https://muratkarslioglu.com/blog/io-uring-spdk-kernel-bypass/)). Yet adopting `io_uring` in Rust services or cross-platform apps faces two hard realities: **ownership-based async cancellation semantics** that break standard `tokio::io::AsyncRead` traits, and **widespread seccomp disabling** across Android, ChromeOS, Docker, and Kubernetes.

## Verified Architecture, Rust Runtimes & Security Limits

### 1. Core `io_uring` Capabilities

- **Multishot Receive & Provided Buffer Rings** (Linux 6.0+): A single `io_uring_prep_recv` multishot submission posts repeated completions using kernel-managed buffer pools (per-pool rather than per-connection allocation), while Linux 6.15+ adds zero-copy receive (`zcrx`) on NICs supporting header/data split and flow steering ([High-Velocity Ingress & `io_uring`](https://instawebhook.com/blog/high-velocity-webhook-engineering-low-level-ingress-dynamic-flow-control-and-mul)).

### 2. Rust Completion-Based Runtime Landscape & The Cancellation Problem

- **Why `AsyncRead(&mut [u8])` Is Unsound with `io_uring`**: Dropping a Rust `Future` stops user-space polling immediately, _not_ in-flight kernel DMA/writes into a borrowed slice—causing use-after-free unless buffers are **owned** (`async fn read(buf: Vec<u8>) -> (io::Result<usize>, Vec<u8>)`). This incompatibility with Tokio's readiness-based `AsyncRead`/`AsyncWrite` traits is the primary barrier to ecosystem-wide adoption ([io_uring, SPDK & Kernel Bypass Wars](https://muratkarslioglu.com/blog/io-uring-spdk-kernel-bypass/)).
- **Runtime Choices**:
  - **`glommio`** (Datadog): Thread-per-core cooperative `io_uring` runtime for Linux storage/server workloads.
  - **`monoio`** (ByteDance): Thread-per-core `io_uring`/epoll runtime powering Monolake gateways (reported ~3× Tokio peak throughput on 16 cores in ByteDance benchmarks).
  - **`compio`**: Cross-platform completion-based Rust runtime abstracting `io_uring` (Linux), `IOCP` (Windows), and `kqueue` (macOS/FreeBSD) behind one API ([HN `compio` discussion](https://news.ycombinator.com/item?id=46073817)).
  - **`tokio-uring`**: Runs an `io_uring` loop beside Tokio's `epoll` reactor; generally viewed as experimental/not production-ready compared to `glommio`/`monoio`/`compio`.

### 3. Production Security & Seccomp Restrictions

Following Google's June 2023 disclosure that **60% of 2022 kernel bug-bounty exploits targeted `io_uring`** (~$1M in payouts), major platforms locked it down ([io_uring, SPDK & Kernel Bypass Wars](https://muratkarslioglu.com/blog/io-uring-spdk-kernel-bypass/)):

- **Android**: `seccomp-bpf` blocks `io_uring` for apps.
- **ChromeOS & Google Prod**: Disabled.
- **Docker 25.0.0+ & `containerd`**: Blocked by default seccomp profiles; Kubernetes pods requiring `io_uring` must explicitly grant it in a custom seccomp profile (or hosts may disable it globally via `kernel.io_uring_disabled` sysctl).

## Concrete Relevance to `Fleet`, Homelab & Android

- **Dedicated Bare-Metal / Storage Nodes**: Use `io_uring` (`compio`/`monoio` or `ROCKSDB_USE_IO_URING=1`) on controlled bare-metal/Talos storage nodes where seccomp is explicitly tuned.
- **Portable Apps & Default Containers**: Always maintain a clean `epoll`/`kqueue`/blocking-pool fallback so Android apps and default-seccomp containers never crash at startup on `EPERM`/`ENOSYS` ([Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)).

## Related Catalog Entries

- [Memory Allocators: `mimalloc`, `jemalloc`, `rpmalloc` & Zig Allocators (Starter Draft)](../topics-concepts/memory-allocators-mimalloc-jemalloc-rpmalloc-rust-zig.md)
- [Low-Overhead Profiling: `samply`, `perf` & Tracy (Starter Draft)](../software-tools/samply-perf-tracy-low-overhead-profiling.md)
- [Latency Ladder](../crosscutting/latency-ladder.md)
- [Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Sources

- [Murat Karslioglu — io_uring, SPDK, and the Kernel Bypass Wars (Apr 4, 2026)](https://muratkarslioglu.com/blog/io-uring-spdk-kernel-bypass/)
- [InstaWebhook — Low-Level Ingress & `io_uring` Multishot/zcrx (Oct 29, 2026)](https://instawebhook.com/blog/high-velocity-webhook-engineering-low-level-ingress-dynamic-flow-control-and-mul)
- [Hacker News — `compio` & `io_uring` seccomp discussion (Nov 27, 2025)](https://news.ycombinator.com/item?id=46073817)
