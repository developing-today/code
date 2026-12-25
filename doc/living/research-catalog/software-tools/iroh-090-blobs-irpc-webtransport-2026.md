---
slug: iroh-090-blobs-irpc-webtransport-2026
title: "Iroh 0.90 to 1.7.0, iroh-blobs irpc 1.0 Rewrite & web-transport-iroh Status (2025–2026)"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - nats-211-212-jetstream-ttl-atomic-counters-2026.md
  - iroh.md
  - ../protocols-standards/irpc-iroh-local-remote-rpc-framing.md
  - ../protocols-standards/iroh-blobs-gossip-docs-protocol-stack.md
---

# Iroh `0.90` to `1.7.0`, `iroh-blobs` `irpc 1.0` Rewrite & `web-transport-iroh` Status (2025–2026)

- **Status**: `r2` (researched)
- **Lane**: Decentralization & Protocols (`decentralization-and-protocols`)
- **Last Verified**: `2026-12-25`
- **Tracking**: `Refs #20785`

## 1. Executive Summary & Epistemic Classification

Between the `0.90` canary series and December 2026, **`iroh`** crossed its `1.0` stability milestone and reached **`v1.7.0`** (December 10, 2026), migrating its QUIC core to **`noq 1.7.0`**, enabling post-quantum **`X25519MLKEM768`** key exchange by default, and shipping **relay protocol v3** plus stream affinity and batch datagram APIs ([`n0-computer/iroh` Releases](https://github.com/n0-computer/iroh/releases)). In parallel, **`iroh-blobs`** advanced to **`0.105.0`** (November 13, 2026) on top of **`irpc 1.0`** with crash-consistency controls and formal protocol state-machine checks ([`iroh-blobs` CHANGELOG](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)), while **`n0-computer/web-transport-iroh`** was archived on March 31, 2026 (`0.2.2`) and **moved into the `moq-dev/web-transport` monorepo**, where it continues active development as **`web-transport-iroh v0.9.0`** (November 22, 2026) ([`n0-computer/web-transport-iroh`](https://github.com/n0-computer/web-transport-iroh), [`moq-dev/web-transport`](https://github.com/moq-dev/web-transport), [`web-transport-iroh` on crates.io](https://crates.io/crates/web-transport-iroh)).

| Epistemic Tier | Statements Grounded in This Review |
| :------------- | :--------------------------------- |
| **Verified Facts** | `n0-computer/iroh` shipped `v1.0.3` (Jul 20, 2026) through **`v1.7.0`** (Dec 10, 2026), adding default post-quantum `X25519MLKEM768` (`#4757`, `#4760`, `#4765`), `noq 1.7.0` (`#4764`), relay protocol v3 binding handshake to relay URL (`v1.6.0`), `noq::SendStream::set_affinity` (`#4654`, `v1.5.0`), `X-Iroh-Endpoint-Id` deprecating `X-Iroh-NodeId` (`#4586`, `v1.4.0`), immediate LAN-only address updates (`#4605`, `v1.4.0`), batch datagram send/recv (`#4547`, `v1.3.0`), and `RelayStatus::auth_denied_reason` (`#4501`, `v1.2.0`) ([`n0-computer/iroh` Releases](https://github.com/n0-computer/iroh/releases)). `n0-computer/iroh-blobs` `0.105.0` (Nov 13, 2026) upgraded to **`irpc 1.0`** (`#335`), added `proto::rules` state machines (`#342`), `Store::from_client` (`#259`), streaming tag listings (`#344`), and `CrashConsistency::ProcessCrash` / `PowerLoss` (`#353`, `#352`); its README still flags the post-`0.90` line as not yet declared production-quality compared to legacy `0.35` ([`n0-computer/iroh-blobs`](https://github.com/n0-computer/iroh-blobs), [`iroh-blobs` CHANGELOG](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)). `n0-computer/web-transport-iroh` was archived Mar 31, 2026 (commit `30474d3`, final standalone `0.2.2`) and moved to `moq-dev/web-transport`, publishing `web-transport-iroh 0.9.0` (Nov 22, 2026) ([`n0-computer/web-transport-iroh`](https://github.com/n0-computer/web-transport-iroh), [`web-transport-iroh` on crates.io](https://crates.io/crates/web-transport-iroh)). |
| **Vendor / Ecosystem Claims** | `moq-dev/web-transport` positions `web-transport-iroh` alongside `web-transport-quinn`, `web-transport-noq`, `web-transport-quiche`, `web-transport-wasm`, `qmux`, and `web-transport-ffi` (UniFFI for Python/Kotlin/Swift) behind a single `web-transport-trait` abstraction ([`moq-dev/web-transport`](https://github.com/moq-dev/web-transport)). `iroh-share` (`0.1.13+`) has already adopted `irpc 1.0` and `iroh-blobs 0.105` in production-facing desktop/NAS builds ([`n0-computer/iroh-share` Releases](https://github.com/n0-computer/iroh-share/releases)). |
| **Speculation & Open Questions** | Exact BLAKE3 Bao multi-peer throughput overhead of `iroh-blobs 0.105` (`irpc 1.0`) vs. HTTP/3 CDN or `iroh-blobs 0.35` for Nix NAR binary caches and ROC Arcade asset bundles remains unbenchmarked in this repository. Timing of `iroh-blobs 1.0` (removing the pre-production README warning) is not yet fixed. |

## 2. Architecture, Protocol Evolution & State Models

### 2.1 Iroh `1.0` → `1.7.0` Core Transport & Relay Evolution

| Version (2026) | Key Protocol / Transport Changes | Operational Impact |
| :------------- | :------------------------------- | :----------------- |
| **`v1.0.3` (Jul 20)** | Semver `1.0` stability checks (`#4401`); empty-ALPN connection rejection (`#4427`); `pkarr` resolver in `n0` preset (`#4412`); `noq 1.1.0` | Establishes stable `1.x` `Endpoint` / `Router` API surface and drops `vergen` build-script friction |
| **`v1.1.0`–`v1.2.0` (Aug–Sep)** | Relay connection metrics (`#4477`), rate-limit notifications (`#4455`), `RelayStatus::auth_denied_reason` (`#4501`), `n0-dns-resolver` configurable fallback nameservers (`#4419`), `n0-mainline` (`#4470`) | Operators gain structured auth-denial diagnostics and custom DNS fallback instead of hardcoded resolvers |
| **`v1.3.0`–`v1.4.2` (Sep–Nov)** | Batch datagram send/recv (`#4547`), `X-Iroh-Endpoint-Id` header (`#4586`), immediate LAN-only local address advertisement without relay probe (`#4605`), sparse LRU caches (`#4574`), bounded `pending_open_paths` (`#4551`), 30 s `/generate_204` captive-portal timeout (`#4614`), unified HTTP proxy handling (`#4591`/`#4592`/`#4595`), `rustls`/`tokio` RUSTSEC fixes (`#4606`, `v1.4.2`) | Fixes idle relay memory bloat, eliminates relay-probe stalls on air-gapped/LAN-only meshes, and hardens relay/DNS servers |
| **`v1.5.0` (Nov 18)** | `noq::SendStream::set_affinity` (`#4654`), path wait helpers (`#4672`), relay URL path prefix preservation (`#4617`) | Enables multipath/path-pinned stream placement and reverse-proxying relays under non-root URL paths |
| **`v1.6.0` (Dec 2)** | **Relay protocol v3** binding handshake to relay URL (`d8673c6`), `noq 1.6.0`, `RandomState` endpoint map keying (`#4729`), drop datagrams on full relay queue rather than stalling all relays (`3bdc1a4`), IPv6 `/64` pkarr rate limiting (`cc3fee5`) | Prevents cross-relay URL confusion attacks, stops single-relay backpressure head-of-line stalls, and hardens `iroh-dns-server` |
| **`v1.7.0` (Dec 10)** | **Post-quantum `X25519MLKEM768` enabled by default** (`#4757`, `#4760`, `#4765`), `tls-ring-ml-kem`, `aws-lc-rs` preferred over `ring`, `noq 1.7.0` (`#4764`), `Connection::handshake_completed()` fails on incomplete 0-RTT (`#4742`) | Out-of-the-box hybrid PQ-TLS across endpoints, relays, and DNS servers with safer 0-RTT completion semantics |

### 2.2 `iroh-blobs 0.105` & `irpc 1.0` Architecture

The `0.90` → `0.105.0` rewrite decoupled blob storage from transport by routing all store operations (local in-process channels or remote QUIC streams) through **`irpc 1.0`** ([`iroh-blobs` CHANGELOG](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)):

- **BLAKE3 Verified Streaming (Bao)**: Blobs are addressed by 32-byte BLAKE3 hashes; collections are `HashSeq` blobs (multiples of 32 bytes). Requesters open a QUIC stream specifying hash + chunk ranges, and providers stream Bao-verified chunks on the same stream ([`n0-computer/iroh-blobs`](https://github.com/n0-computer/iroh-blobs)).
- **Formal Protocol State Machines (`proto::rules`)**: `0.105.0` checks `irpc` stream protocol rules via explicit state machines (`#342`) and exposes `Store::from_client` (`#259`) so custom storage backends (e.g., object-store or SQLite-backed blobs) plug directly into the `iroh-blobs` protocol.
- **Crash Consistency & GC Hardening**: `fs-store` now separates `CrashConsistency::ProcessCrash` (`#353`) from `CrashConsistency::PowerLoss` (`#352`, syncing data files only when power-loss durability is requested) and syncs imported blobs before marking them complete (`#351`). `0.104.1` closed two critical GC races: swapping mark-phase enumeration order to eliminate a TOCTOU sweep bug (`#248`) and capturing the protect set *after* marking so live blobs written mid-GC are never swept (`#240`).

### 2.3 `web-transport-iroh` Relocation to `moq-dev/web-transport`

Archiving `n0-computer/web-transport-iroh` on March 31, 2026 did **not** kill WebTransport-over-Iroh—it consolidated it into **`moq-dev/web-transport`**, where `web-transport-iroh v0.9.0` (Nov 22, 2026) implements `web-transport-trait` on top of Iroh connections/streams alongside `web-transport-noq`, `web-transport-quinn`, `web-transport-quiche`, `web-transport-wasm`, and `qmux` ([`moq-dev/web-transport`](https://github.com/moq-dev/web-transport), [`web-transport-iroh` on crates.io](https://crates.io/crates/web-transport-iroh)). In `v0.9.0`, `H3Request::respond` / `reject` carry structured `proto::ConnectResponse` headers (`ConnectError::ErrorStatus(Box<ConnectResponse>)`), and `CapsuleError(String)` was added as a public enum variant.

## 3. Trade-Offs, Failure Modes & Operational Pitfalls

1. **Unauthenticated Push Vulnerability Pattern**: `iroh-share`'s `0.1.9` security advisory revealed that accepting `iroh-blobs` push requests from arbitrary reachable peers allowed unauthorized blob writes into a daemon's store ([`n0-computer/iroh-share` Releases](https://github.com/n0-computer/iroh-share/releases)). Always gate `BlobsProtocol` push handlers with explicit peer-ID allowlists or capability tokens, and note `0.105.0`'s stricter provider event-mask defaults (`#271`, observe disabled by default).
2. **`iroh-blobs` Pre-`1.0` Churn vs. `iroh 1.7` Stability**: While core `iroh 1.x` enforces semver stability, `iroh-blobs 0.105.0` still ships breaking API changes (`Store::from_client`, streaming tag listings, `irpc 1.0`, empty-hash client handling) and retains a non-production README caveat. Pin exact minor versions in `Cargo.toml` and wrap `iroh-blobs` behind an internal trait boundary.
3. **Relay & DNS DoS Surfaces**: Deploying self-hosted `iroh-relay` or `iroh-dns-server` on versions prior to `v1.4.0`–`v1.6.0` risks unbounded `pending_open_paths` growth, leaky idle `/generate_204` sockets, and cross-relay backpressure stalls. Run **`v1.7.0+`** binaries and enforce IPv6 `/64` pkarr rate limits plus `RelayStatus::auth_denied_reason`.
4. **0-RTT Handshake & PQ Key Exchange Overhead**: Default `X25519MLKEM768` in `v1.7.0` increases ClientHello/ServerHello sizes (~1.2 KB+ key share), which can trigger extra anti-amplification round trips on tight-MTU cellular links if path MTU discovery is constrained; always check `Connection::handshake_completed()` (`#4742`) before trusting 0-RTT state.

## 4. Benchmarks, Performance & Cross-Platform Implications

- **Wasm32 & Browser Clients**: `iroh-blobs 0.104.1` fixed browser main-thread stalls during `mem-store` import hashing (`#323`). Because browsers cannot open raw UDP/QUIC P2P sockets directly, browser clients either connect through `iroh-relay` over WebSockets or speak **`web-transport-wasm`** against an edge node running **`moq-dev/web-transport`** (`web-transport-iroh` / `web-transport-noq`).
- **Android & Mobile**: `iroh 1.x` runs continuous Android CI (`#4413`, `#4421`, `#4535`), and `moq-dev/web-transport` ships cross-compiled UniFFI Kotlin/Swift bindings (`dev.moq:web-transport` / XCFramework) via `rs/web-transport-ffi` ([`moq-dev/web-transport`](https://github.com/moq-dev/web-transport)). Note `iroh-share#30`: Android identity storage must avoid filesystem hard links.
- **LAN / Air-Gapped Performance**: `iroh v1.4.0` (`#4605`) removes relay-probe blocking on local-only networks, making Iroh viable for offline/LAN-first `id` sync and local homelab clusters without external relay dependencies.

## 5. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id`**: Upgrade core `iroh` dependencies to **`v1.7.0`** to gain default post-quantum `X25519MLKEM768`, relay protocol v3, immediate LAN-only address updates (`#4605`), and `noq::SendStream::set_affinity` (`#4654`). Keep `iroh-blobs` (`0.105.0` / `irpc 1.0`) behind an internal blob-store trait with explicit push-authorization allowlists and `CrashConsistency::ProcessCrash` (switching to `PowerLoss` only for critical metadata commits).
- **Roc**: Model `iroh-blobs` `proto::rules` transfer states and `RelayStatus::auth_denied_reason` error variants in Roc's pure domain layer so ROC Arcade asset downloads (via Bao chunked streaming) handle partial verification, resume, and auth failures deterministically.
- **Launchpad**: Adopt `iroh v1.4.0+` LAN-only address discovery and `v1.2.0+` `RelayStatus::auth_denied_reason` + resolver metrics (`#4543`) in Launchpad's peer diagnostics panel so local-network pairing works offline and relay auth failures surface human-readable causes.
- **Super**: Benchmark `iroh-blobs 0.105` (`irpc 1.0`) Bao multi-peer streaming against Cloudflare R2 / Nix binary cache HTTP/3 downloads inside Super's telemetry suite before migrating Nix NAR or ROC Arcade asset distribution to P2P-first delivery.
- **Fleet**: Deploy **`iroh-relay v1.7.0`** and **`iroh-dns-server v1.7.0`** on `fleet` edge nodes (using `v1.5.0` path-prefix support `#4617` behind reverse proxies where needed), and use `moq-dev/web-transport` (`web-transport-iroh v0.9.0`) if bridging browser WebTransport sessions onto `fleet`'s Iroh mesh.

## 6. Related Catalog Entries

- [NATS 2.11–2.12 JetStream TTL & Atomic Counters (2026)](./nats-211-212-jetstream-ttl-atomic-counters-2026.md)
- [Iroh Core Architecture & Transport](./iroh.md)
- [`irpc`: Iroh Local & Remote RPC Framing](../protocols-standards/irpc-iroh-local-remote-rpc-framing.md)
- [Iroh Blobs, Gossip & Docs Protocol Stack](../protocols-standards/iroh-blobs-gossip-docs-protocol-stack.md)

## 7. Primary Citations

- [`n0-computer/iroh` Releases (`v1.0.3` through `v1.7.0`, Jul–Dec 2026)](https://github.com/n0-computer/iroh/releases)
- [`n0-computer/iroh-blobs` Repository & README](https://github.com/n0-computer/iroh-blobs)
- [`n0-computer/iroh-blobs` `CHANGELOG.md` (`0.104.1`–`0.105.0`, `irpc 1.0`)](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)
- [`n0-computer/web-transport-iroh` (Archived Mar 31, 2026; moved to `moq-dev/web-transport`)](https://github.com/n0-computer/web-transport-iroh)
- [`moq-dev/web-transport` — Rust WebTransport Workspace (`web-transport-iroh`, `web-transport-noq`, `web-transport-ffi`)](https://github.com/moq-dev/web-transport)
- [`web-transport-iroh v0.9.0` on crates.io (Nov 22, 2026)](https://crates.io/crates/web-transport-iroh)
- [`n0-computer/iroh-share` Releases (`0.1.9`–`0.1.15`, `irpc 1.0` & push security fix)](https://github.com/n0-computer/iroh-share/releases)
