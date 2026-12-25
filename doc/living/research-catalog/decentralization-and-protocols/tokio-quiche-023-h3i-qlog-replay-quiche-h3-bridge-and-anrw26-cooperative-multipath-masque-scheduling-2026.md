# Cloudflare `tokio-quiche` (`v0.23.0`), `h3i` Qlog Replay Testing, `quiche-h3` Bridge, and ANRW '26 Cooperative Multipath MASQUE Scheduling (2026)

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`lane2-b077`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `id`, `Fleet`, `Launchpad`, Cloudflare / Nix
- **Related catalog notes**:
  - [Cloudflare `quiche` 0.26–0.30.2: BoringSSL 5 Post-Quantum, Zero-Copy Datagrams, and FFI Hardening (2026)](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
  - [Cloudflare Pingora 0.9.0 + `quiche` 0.30.2 Rust Edge Proxy for `Fleet` and Homelab (2026)](./cloudflare-pingora-090-plus-quiche-0302-rust-edge-proxy-for-fleet-and-homelab-2026.md)
  - [MASQUE CONNECT-UDP (RFC 9298), CONNECT-IP (RFC 9484), and HTTP/3 Tunneling (2026)](./masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026.md)
  - [HTTP/3, MASQUE, Cloudflare Privacy Proxy/Mesh, and Envoy Hardening (Late 2026 Refresh)](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)
  - [RFC 10069 Multiple Paths for QUIC (2026): Path IDs, Per-Path PN Spaces, 96-Bit AEAD Nonces, and Mobile Handoff](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
  - [QUIC GSO, GRO, ECN, and Multipath Tuning in Rust (Starter)](./quic-gso-gro-ecn-and-multipath-tuning-in-rust-starter.md)

## Executive Summary

While Cloudflare's `quiche` crate intentionally remains a **sans-I/O** QUIC and HTTP/3 state machine, 2025–2026 filled the async Rust runtime and testing gap around it:

1. **`tokio-quiche` (`v0.23.0` on crates.io, BSD-2-Clause)**: Open-sourced on November 6, 2025 ([Cloudflare Blog](https://blog.cloudflare.com/async-quic-and-http-3-made-easy-tokio-quiche-is-now-open-source/); [`tokio-quiche` v0.23.0](https://crates.io/crates/tokio-quiche/0.23.0/code)), `tokio-quiche` binds `quiche::Connection` and `quiche::h3::Connection` onto Tokio's async runtime using an **actor-per-connection model** (`listen()` spawns a Tokio task per QUIC connection, interspersing `quiche` I/O with `ApplicationOverQuic` callbacks or the built-in `H3Driver` / `ServerH3Driver`). It already powers **Cloudflare WARP's MASQUE client** (replacing WireGuard tunnels with QUIC-based tunnels) and the async engine inside `h3i`.
2. **`h3i` (`cloudflare/quiche/h3i`)**: An interactive CLI and sync/async Rust testing library (`--features async` backed by `tokio-quiche`) that constructs arbitrary legal or malformed HTTP/3 frames (`headers`, `headers_no_pseudo`, `data`, `connection_close`, `flush_packets`, `wait`), asserts decoded `H3iFrame` results via `ConnectionSummary` and `StreamMap`, and **records/replays sessions as `.sqlog` qlog files** (`--qlog-input`; [`h3i/README.md`](https://github.com/cloudflare/quiche/blob/master/h3i/README.md)).
3. **`quiche-h3` (crates.io, Sep 2026)**: A third-party bridge wrapping `tokio-quiche`'s `ApplicationOverQuic` into `hyperium/h3`'s `h3::quic::Connection<Bytes>` trait — making `quiche` usable as a drop-in transport for **`tonic-h3` (gRPC over HTTP/3)** while avoiding lossy error mapping and `.await`-inside-callback deadlocks ([`quiche-h3`](https://crates.io/crates/quiche-h3)).
4. **Cooperative Multipath MASQUE Scheduling (ACM/IRTF ANRW '26, July 20, 2026)**: Petri et al. (TUM) demonstrated that static multipath schedulers (Round Robin, Lowest RTT First) degrade badly under heterogeneous client-proxy links, and showed how repurposing HTTP/3's **Extensible Prioritization Scheme (`u=0..7`, `i`, plus `sched=eps-aware-ecf`)** lets a MASQUE client dynamically select a stream-aware proxy scheduler without involving the origin server ([ANRW '26 Paper](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/petri-anrw2026-u-and-i.pdf); [IETF 126 Slides](https://datatracker.ietf.org/meeting/126/materials/slides-126-anrw-transport-and-media-u-and-i-00)).

## 1. `tokio-quiche` Architecture & Ecosystem Trade-Offs

| Component | Design Mechanism | Key Trade-Offs & Operational Gotchas |
| --- | --- | --- |
| **`tokio-quiche` (`v0.23.0`)** | Actor-per-connection over Tokio UDP sockets (`ApplicationOverQuic`, `H3Driver`, `ServerH3Driver`, UDP GRO/GSO, Tokio task coop budgeting). | Production-proven at millions of RPS and in WARP MASQUE, but **inherits BoringSSL** (C/C++ build dependency via `boring` crate, MSRV 1.88 in `quiche`) and is a low-level building block rather than a batteries-included HTTP server. Track advisories closely: Nov 2026 vulnerability roundups flagged `CVE-2026-109091..109096` on `crates.io/tokio-quiche` ([Corgea Nov 2026 roundup](https://corgea.com/research/cve-2026-95860-112307-125110-125121-102943-125742-node-opcua-sqlparse-compose-lint-rack-dagu-7zip-november-2026)). |
| **`quiche-h3` bridge** | Single-task `QuicheDriver` (`ApplicationOverQuic`) is sole owner of `quiche::Connection`; never `.await`s in synchronous callbacks (`try_send` / `try_reserve`), pairing bounded byte/accept channels with an unbounded control channel and race-free sticky terminal cells ([`quiche-h3`](https://crates.io/crates/quiche-h3)). | Unlocks `hyperium/h3` and `tonic-h3` (gRPC over H3) on top of `quiche`, with a `tests/ci_compat.rs` compile-time surface guard so upstream `tokio-quiche` minor bumps fail fast instead of silently mismapping `RESET_STREAM` / `STOP_SENDING` codes. |
| **Pingora HTTP/3 status** | Upstream `cloudflare/pingora` still tracks native HTTP/3 as a long-term goal ([`pingora#95`](https://github.com/cloudflare/pingora/issues/95)); community NixOS proxies combine Pingora with `quinn` or `quiche` prototypes. | For `Fleet` edge proxies on NixOS, either terminate HTTP/3 at Cloudflare Edge/Tunnel or run a dedicated `tokio-quiche` / `quinn` listener rather than waiting for native Pingora H3. |

## 2. `h3i`: Adversarial HTTP/3 & Qlog Record/Replay Harness

Unlike normal HTTP/3 clients, [`h3i`](https://github.com/cloudflare/quiche/blob/master/h3i/README.md) is explicitly designed for **protocol conformance, fuzzing, and regression replay** (inspired by `h2i`, `h2spec`, and `h3spec`):

- **Arbitrary frame ordering**: Queue legal or illegal HTTP/3 frames (`headers`, `headers_no_pseudo`, `data`, `wait`, `flush_packets`, `connection_close`) on any stream ID and execute them deterministically.
- **Qlog record & replay**: Automatically logs every action to `<timestamp>-qlog.sqlog` using a custom qlog extension over QUIC/HTTP3 schemas, and replays recordings against any target server with `--qlog-input`.
- **Programmatic assertions**: Rust integration tests inspect `ConnectionSummary` (path stats, close reason, peer vs. local error) and `StreamMap` (`H3iFrame::Headers` decoded without QPACK boilerplate).

## 3. ANRW '26: Cooperative Multipath MASQUE Scheduling (`u`, `i`, `sched`)

In *u and i: Cooperative Multipath MASQUE Scheduling with HTTP/3 Prioritization* (ANRW '26, July 20, 2026; [PDF](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/petri-anrw2026-u-and-i.pdf)), Petri et al. evaluated bare-metal multihomed client–proxy–server topologies (two physically separate links, 9 × 1 MB flows, Cloudflare `quiche` origin server, open-source MASQUE implementation **Nada**):

- **Homogeneous vs. heterogeneous links**: Static Round Robin works on homogeneous paths but **severely degrades on heterogeneous paths** by forcing packets onto a slower link instead of waiting for the faster path to reopen (earliest completion first / ECF).
- **Dynamic client–proxy signaling via EPS**: Extending HTTP/3's Extensible Prioritization Scheme (`u=0` highest urgency to `u=7` lowest, `i` incremental multiplexing; note `quiche` serves non-incremental responses before incremental ones) with a connection-level `sched` parameter (e.g., `u=0,i,sched=eps-aware-ecf`) lets a mobile or multihomed client switch proxy path schedulers on the fly without touching origin servers.

## 4. Concrete Relevance to `id`, `Fleet`, `Launchpad`, and Cloudflare/Nix

1. **Use `h3i` as a CI regression harness for HTTP/3 & edge proxies**: Record real failure cases (e.g., `content_length_mismatch`, late `PRIORITY_UPDATE`, stream resets) as `.sqlog` fixtures and replay them in Nix CI against any `Fleet` or `Launchpad` HTTP/3 frontend.
2. **Adopt `quiche-h3`'s channel + sticky-terminal-cell pattern for sans-I/O Rust bridges**: Separating bounded data channels from an unbounded control channel + typed sticky terminal cells (with never-awaiting driver callbacks) is a clean pattern for our own Rust/Iroh/QUIC actors in `id` and `Fleet`.
3. **Evaluate `tokio-quiche` vs. `quinn`/`noq` honestly**: Keep `quinn`/`noq` (pure Rust / `rustls`) as the default for `id` P2P/Android/Nix builds where BoringSSL C++ cross-compilation is friction, and reserve `tokio-quiche` (with strict `Cargo.lock` CVE monitoring) for Cloudflare-aligned Linux edge gateways or WARP/MASQUE interop.
4. **Track EPS-guided multipath scheduling for mobile `id` relays**: As RFC 10069 Multipath QUIC and MASQUE mature, signaling flow urgency (`u`, `i`) and heterogeneity-aware path scheduling (`ecf`) avoids Wi-Fi/cellular head-of-line stalls on Android.

## References

1. [Cloudflare Blog — *Async QUIC and HTTP/3 made easy: `tokio-quiche` is now open-source* (Nov 6, 2025)](https://blog.cloudflare.com/async-quic-and-http-3-made-easy-tokio-quiche-is-now-open-source/)
2. [`tokio-quiche` v0.23.0 — crates.io Source & API Docs](https://crates.io/crates/tokio-quiche/0.23.0/code)
3. [`cloudflare/quiche` — `h3i/README.md` (Interactive CLI, Library & Qlog Replay)](https://github.com/cloudflare/quiche/blob/master/h3i/README.md)
4. [`cloudflare/quiche` — `AGENTS.md` (Workspace Structure & FFI/Counter Invariants)](https://github.com/cloudflare/quiche/blob/master/AGENTS.md)
5. [`quiche-h3` — crates.io (`tokio-quiche` to `hyperium/h3` / `tonic-h3` Bridge, Sep 2026)](https://crates.io/crates/quiche-h3)
6. [`cloudflare/pingora` Issue #95 — HTTP/3 & QUIC Support Status](https://github.com/cloudflare/pingora/issues/95)
7. [Petri et al. (TUM), ACM/IRTF ANRW '26 — *u and i: Cooperative Multipath MASQUE Scheduling with HTTP/3 Prioritization* (July 20, 2026)](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/petri-anrw2026-u-and-i.pdf)
8. [IETF 126 ANRW Slides — *Cooperative Multipath MASQUE Scheduling with HTTP/3 Prioritization* (July 2026)](https://datatracker.ietf.org/meeting/126/materials/slides-126-anrw-transport-and-media-u-and-i-00)
9. [Corgea Nov 2026 Advisory Roundup — `crates.io/tokio-quiche` `CVE-2026-109091..109096`](https://corgea.com/research/cve-2026-95860-112307-125110-125121-102943-125742-node-opcua-sqlparse-compose-lint-rack-dagu-7zip-november-2026)
