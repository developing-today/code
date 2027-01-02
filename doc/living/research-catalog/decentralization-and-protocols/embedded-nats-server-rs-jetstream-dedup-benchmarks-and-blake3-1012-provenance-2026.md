# Embedded NATS in Rust (`embedded_nats_server.rs`), JetStream Deduplication Benchmarks, and `blake3` 1.0.12 Provenance (Dec 2026)

- **Lane:** Research Library Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Series:** `research-library-lane2-b240-v1` (`Refs #20785`)
- **Researched:** 2027-01-01
- **Next refresh:** 2027-04-01
- **Status:** Starter draft / deep research note (producer-complete, statically audited, `compiled_by_producer: false`)
- **Primary sources:**
  - [NATS Monthly — December 2026 (Synadia)](https://www.synadia.com/newsletter/nats-monthly-december-2026)
  - [Trogon Stack GitHub organization (`embedded_nats_server.rs`)](https://github.com/TrogonStack)
  - [About NATS (Dec 15, 2026 release policy announcement)](https://nats.io/about/)
  - [blake3 on PyPI (v1.0.12, Dec 6, 2026)](https://pypi.org/project/blake3/)
  - [Iroh 1.6.0 announcement](https://www.iroh.computer/)

## Scope & Key Findings

This note captures three December 2026 ecosystem developments across NATS operational tooling and BLAKE3 distribution that complement existing `nats-server 2.15.4` post-quantum (`ML-DSA`) and `blake3` Rust core notes:

1. **In-process Rust NATS server (`TrogonStack/embedded_nats_server.rs`):** Links `nats-server` directly into a Rust process as a static library (Apache-2.0), removing external sidecar/process orchestration for integration tests, local-first desktop nodes, and single-binary `Fleet` tools.
2. **Verified JetStream crash-recovery & pull-queue benchmarks:** Empirical December 2026 measurements quantify both why Core NATS is unsafe for stateful pipelines and how `Nats-Msg-Id` deduplication eliminates duplicate deliveries during abrupt worker crashes.
3. **`blake3` 1.0.12 Python distribution (Dec 6, 2026):** Ships **99 wheels with full PyPI PEP 740 provenance metadata**, including free-threaded CPython `3.14` (`cp314t`) and `3.15` (`cp315t`) builds across Linux (`glibc`/`musl`, `x86_64`, `riscv64`, `s390x`), macOS (`arm64`, `x86_64`), and Windows (`amd64`, `win32`, `arm64`).

## NATS Operational Patterns (December 2026)

### 1. Embedded Static-Library Runtime & Release Policy Shift

- **`TrogonStack/embedded_nats_server.rs`** (Apache-2.0, highlighted in Dec 2026 NATS Monthly): embeds `nats-server` directly inside Rust binaries via static linking. _Trade-off:_ eliminates child-process startup/port management and simplifies deterministic CI harnesses, at the cost of coupling Go-derived C-ABI static library build steps (and binary size) into Cargo builds.
- **Release policy change effective Jan 15, 2027:** Public patches for NATS Server (Apache-2.0) land only in the current minor release, with a 30-day transition window after each new minor release; extended patches for prior minor versions move under Synadia Enterprise for NATS.
- **Admin UI licensing boundaries:**
  - `codewithnithish/NATSRadar`: developer management console and observability UI for NATS/JetStream.
  - `thesoftwaremasons/streamhelm`: web UI with live subject traffic, alert rules, and cluster topology — **AGPL-3.0** (treat carefully before bundling into internal/hosted `Fleet` control planes).

### 2. Crash-Loss & Pull-Queue Benchmarks (Reported in Dec 2026 NATS Monthly)

- **Flink TaskManager kill test (18,000-message run, Naci Simsek / Ververica):**
  - Core NATS: **8,951 messages lost**.
  - JetStream (no dedup ID): **0 lost**, **886 duplicates**.
  - JetStream + `Nats-Msg-Id`: **0 lost**, **0 duplicates**.
- **Shared JetStream pull queue for embedding inference (Daniel Svonava / SIE):** Switching workers from gateway-pushed assignment to pulling from a shared JetStream queue **doubled effective GPU utilization** (vendor/practitioner report; validate against local queue latency targets).
- **Large-scale Rust + JetStream migration (FOSDEM 2027 preview, Tu Do Anh):** Per-object tasks in Rust on NATS JetStream reported migrating **32 TB and 56 million objects across 16 Ceph bucket migrations** (scheduled presentation: Jan 31, 2027).

## `blake3` 1.0.12 (PyPI) & Supply-Chain Baseline

- **Full provenance attestation:** All **99 files** uploaded to PyPI on Dec 6, 2026 carry verified provenance metadata — making `blake3 1.0.12` a strong baseline compared to Python packages lacking attestation.
- **Free-threaded Python readiness:** Native wheels cover `cp314t` and `cp315t` (no-GIL builds) across `manylinux`, `musllinux`, macOS, and Windows, enabling parallel BLAKE3 content-addressing pipelines in Python tooling without GIL contention.

## Cross-Platform, Wasm & Android Implications

- **Embedded NATS (`embedded_nats_server.rs`):** Static-linking `nats-server` targets native desktop/server hosts (Linux/macOS/Windows); it is not suited for browser Wasm sandboxes or lightweight Android app binaries, where `async-nats` over WebSockets or Iroh QUIC relays remain preferable.
- **Idempotent publishing (`Nats-Msg-Id`):** Applies uniformly across native Rust, Wasm/browser clients, and Android clients; essential wherever mobile/edge connections drop mid-flight before ack receipt.

## Relevance to `developing-today/code` (`id`, `Fleet`, `Super`, `Nix`)

- **`Fleet` CI & local dev harnesses:** Evaluate `TrogonStack/embedded_nats_server.rs` (Apache-2.0) to collapse multi-service NATS test fixtures into a single Cargo test binary (checking Nix cross-compilation feasibility for Go/static-lib build inputs).
- **Mandatory `Nats-Msg-Id` lint/convention:** For any `Fleet` or `Super` JetStream producer where duplicate side effects are non-idempotent, require deterministic `Nats-Msg-Id` headers and audit redelivery caps (noting the Dec 2026 report of an opt-in JetStream driver missing a redelivery cap).
- **Upgrade cadence:** Plan `Fleet` Nix pins for NATS Server against the **Jan 15, 2027** 30-day transition window for minor-release security patches.
- **Python verification tooling:** Pin `blake3==1.0.12` where Python tooling hashes archives or verifies content-addressed artifacts to benefit from verified PEP 740 provenance and `cp314t`/`cp315t` wheels.

## Cross-Links (Sibling Articles in `decentralization-and-protocols/`)

- [NATS Server 2.15.4: Post-Quantum ML-DSA-44/X-Wing, Auth Callout, JetStream Durability & Jan 2027 Release Policy](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md)
- [async-nats 0.45 to 0.53, orbit-rs, Cargo Feature Unification & 2027 NATS Release Policy](./async-nats-045-to-053-orbit-rs-cargo-feature-unification-and-2027-nats-release-policy-for-fleet-and-super-2026.md)
- [NATS 2.15 JetStream Object Store vs. Iroh Blobs 0.105 Verified Streaming](./nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026.md)
- [BLAKE3 1.8.9, NATS Server 2.15.4 ML-DSA/X-Wing & Automerge 3.6 Refresh](./blake3-189-nats-server-2154-ml-dsa-xwing-and-automerge-36-samod-refresh-2026.md)

## Follow-Up Queue Items

- Inspect `TrogonStack/embedded_nats_server.rs` build script and Nix packaging compatibility (Go static library vs. pure Rust).
- Review FOSDEM 2027 slides/code for _Per-Object tasks on NATS JetStream_ (Jan 31, 2027) for `Fleet` S3/R2 bucket migration patterns.
