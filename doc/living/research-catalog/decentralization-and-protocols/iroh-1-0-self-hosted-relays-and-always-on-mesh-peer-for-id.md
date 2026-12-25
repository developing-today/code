---
slug: iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id
title: "Designing Iroh 1.0 Self-Hosted Regional Relays & Always-On Mesh Peers for id"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md
  - iroh-1-0-blobs-connection-pool-and-hash-acl-for-id.md
  - iroh-blobs-090-irpc-upgrade-plan-for-id.md
  - iroh-pkarr-opt-in-discovery-and-lan-ip-filtering-for-id-starter.md
  - iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026.md
---

# Designing `Iroh 1.0` Self-Hosted Regional Relays & Always-On Mesh Peers for `id`

## Summary

With **`Iroh 1.0`** (released June 15, 2026) freezing both its wire protocol and Rust API alongside **`noq`** QUIC stabilization, `id` can deploy a durable, self-hosted P2P transport topology without depending on `n0`'s rate-limited public relays. Two operational realities shape `id`'s deployment architecture: (1) **browser Wasm endpoints (`iroh-web`) are strictly relay-only over WebSocket** (browsers cannot open raw UDP sockets or hole-punch even on a LAN), making self-hosted regional `iroh-relay` servers mandatory for production web traffic; and (2) **asynchronous offline devices still need an always-on store-and-forward mesh peer** to converge when a laptop and phone are never online simultaneously. Combining authenticated regional `iroh-relay` nodes (`ClientBuilder::auth_token`, `ClientRateLimit`), a self-hosted `iroh-dns-server`, and always-on `Fleet` sync peers with explicit device-key revocation via `EndpointHooks` gives `id` predictable latency, zero public-relay bottlenecks, and clean lost-device recovery.

## Architecture & Evolution

- **`Iroh 1.0` Workspace & Stabilized Primitives (`n0-computer/iroh`, `1.0.0-rc.0` → `1.0+`)**:
  - Four core crates form the self-hosting stack: `iroh` (endpoint + `QNT` QUIC-NAT-Traversal), `iroh-relay` (the exact relay server/client code `n0` runs in production), `iroh-base` (`EndpointId`, `RelayUrl`), and `iroh-dns-server` (DNS/Pkarr address lookup server).
  - **Connection Auth & Inspection (`EndpointHooks`)**: `Iroh 1.0` added lifecycle callbacks (`EndpointHooks`) so an always-on `id` mesh peer can authenticate incoming `EndpointId`s against a revocation/capability list before admitting sync traffic (`iroh.computer/roadmap`).
  - **Race-Free Path Observability**: `Connection::paths()` returns a borrowed `PathList<'_>` with infallible `Path::stats()`, while `Connection::path_events()` streams `Opened` / `Selected` / `Closed` / `Lagged` events—letting `id` clients detect relay fallback vs. direct UDP hole-punching deterministically (`iroh.computer/blog/iroh-1-0-0-rc-0`).
  - **Self-Hosted Relay Hardening (`1.0` APIs)**: `iroh-relay` replaced arbitrary upgrade query params with `ClientBuilder::auth_token` (`#4205`), added `ClientRateLimit::new` (`#4226`) and `AcmeConfig::letsencrypt` / `reloading_resolver` (`#4166`), and tightened `iroh-dns-server` into `#[non_exhaustive]` `StoreConfig` and explicit `DnsConfig::new` (`#4160`, `#4226`).
  - **Per-Endpoint Metrics & `iroh doctor`**: Metrics moved from global singletons to per-endpoint collectors, paired with standalone `iroh doctor` CLI connectivity diagnostics.

## Mechanics, Protocols & Topology Design

| Tier / Component                  | Role in `id` Mesh                                                                               | Hosting Target                                                  | Protocol & Hardening Controls                                                                   |
| :-------------------------------- | :---------------------------------------------------------------------------------------------- | :-------------------------------------------------------------- | :---------------------------------------------------------------------------------------------- |
| **Regional `iroh-relay`**         | Stateless E2EE fallback relay + mandatory WebSocket bridge for Wasm browsers + QNT/STUN assist  | Bare-metal `Fleet` / GCP VM (public IPv4+IPv6, UDP+TCP 443)     | `ClientBuilder::auth_token` (`#4205`), `ClientRateLimit`, Let's Encrypt ACME (`#4166`), TLS 1.3 |
| **Self-Hosted `iroh-dns-server`** | Signed Pkarr/DNS address lookup for `EndpointId`s without leaking LAN IPs to public DHT         | Co-located with regional `iroh-relay` (`Fleet` / GCP)           | Explicit `DnsConfig::new`, `StoreConfig`, `RateLimitConfig`, strict non-RFC1918 filtering       |
| **Always-On `id` Mesh Peer**      | Store-and-forward replica holding encrypted `iroh-blobs` + CRDT/Keyhive ops for offline devices | Homelab `Talos` Threadripper (`Fleet`) + optional cloud standby | `EndpointHooks` device-revocation ACL, `iroh-blobs >= 0.105.0` (`observe` disabled), ZFS/NVMe   |
| **Cold Encrypted Archive**        | Off-site durability for encrypted blob chunks & snapshots                                       | Cloudflare R2 (via S3 API, never direct `iroh-relay`)           | Client-side E2EE (`Keyhive` / BLAKE3-verified chunks); zero plaintext in cloud                  |

### Device-Key Custody, Rotation & Revocation Model

1. **Decouple Human Identity from `EndpointId`**: Never treat a device's 32-byte Ed25519 `EndpointId` as a permanent user identity. Each user owns a root identity (or `Keyhive` user-proxy group) that delegates time-bounded or revocable capability tokens to per-device `EndpointId`s.
2. **Hardware-Backed Key Custody**: Store the device's `EndpointId` secret key in OS keystores (macOS Keychain, Android Keystore, Linux TPM/libsecret) and never sync the raw transport private key across devices.
3. **Lost-Device Revocation**: On device loss, publish a signed revocation event to the user's capability graph and propagate the revoked `EndpointId` to:
   - The always-on `id` mesh peer's **`EndpointHooks`** admission filter (immediately severing new connections and blocking sync pulls).
   - The self-hosted **`iroh-relay`** `auth_token` issuer (rotating or invalidating the compromised device's relay token so it cannot consume relay bandwidth).
   - The workspace E2EE layer (`Keyhive` `BeeKEM` / `OpenMLS`) to trigger Post-Compromise Security (PCS) rekeying for future writes.

## Benchmarks, Performance & Operational Constraints

- **Direct vs. Relayed Traffic Split**: `Iroh 1.0` reports `~90%` direct UDP hole-punch success (`~95%` of total traffic direct) for native endpoints, while `100%` of browser Wasm endpoints (`@daviroo/iroh-web`) traverse the relay over WebSockets.
- **Relay & Always-On Peer Sizing (Engineering Estimates)**:
  - **`iroh-relay` (Stateless Packet Forwarder)**: Memory scales linearly with concurrent connected clients (tens of KB per idle WebSocket/QUIC control session) and CPU/bandwidth scale with relayed throughput. A single `2 vCPU / 2–4 GB RAM` regional VM with `1 Gbps` egress comfortably handles thousands of concurrent idle devices and hundreds of Mbps of relayed WebSocket/TLS traffic; deploy at least 2 regional relays (e.g., US-Central/East + EU/US-West) for failover.
  - **Always-On `id` Mesh Peer**: RAM is bounded by `iroh-blobs` `redb` cache + active connection pool (`1–2 GB` baseline for personal/team meshes), while NVMe storage scales with pinned workspace blob volume.
- **Cloudflare Workers Limitation**: Cloudflare Workers/Pages cannot host a standard `iroh-relay` because `iroh-relay` requires raw UDP sockets (for QNT/STUN/QUIC address discovery) and long-lived stateful bidirectional relay routing. Host `iroh-relay` on GCP VMs or bare-metal `Fleet` nodes with public IPs, and reserve Cloudflare for static web shells, DNS, and R2 cold blob storage.

## Design Trade-Offs & Failure Modes

- **Relay WebSocket DoS & Timeout Hardening**: Self-hosted relays exposed on public port `443` face slowloris and WebSocket close-frame exhaustion attacks (cf. `iroh 1.4.2` WebSocket close DoS hardening `GHSA-9cgq-f6jg-g7w6`). Enforce `ClientRateLimit`, `auth_token` gating for private `Fleet`/`id` relays, and stay current on `iroh >= 1.4.2` patches.
- **Single-Relay Bottleneck for Browser Clients**: Because Wasm clients cannot hole-punch even on the same LAN, routing two co-located browser tabs through a distant cloud relay adds full WAN RTT. Running a LAN-reachable homelab `iroh-relay` (advertised via split-horizon DNS or local relay config) keeps homelab browser sync fast.
- **Public Relay Leakage**: Default `iroh` builders fall back to `n0`'s public relays unless explicitly overridden via `RelayMode::Custom`. Production `id` builds must explicitly configure `id`'s regional `RelayMap` so metadata and private-deployment traffic do not silently hit third-party dev relays.
- **Always-On Peer as Metadata Aggregator**: Even though payloads are E2EE, an always-on store-and-forward peer sees _which_ `EndpointId`s sync and _when_; hosting the always-on peer on the user's own `Fleet` Threadripper cluster keeps that metadata strictly self-hosted.

## Cross-Platform, Wasm & Android Implications

- **Native (Linux, macOS, Windows, Android, iOS)**: Full `QNT` UDP hole-punching with seamless fallback to self-hosted `iroh-relay` on port `443` when behind symmetric NAT or corporate UDP blocks; official Rust, Kotlin, Swift, Python, and Node.js bindings freeze cleanly under `1.x` semver.
- **Browser / Wasm**: Strictly WebSocket-relayed over HTTPS (`localhost` or TLS secure context required per `@daviroo/iroh-web`), with `ReadableStream`/`WritableStream` mapping to QUIC streams. Always provision a nearby self-hosted `iroh-relay` before shipping browser `id` clients.
- **Android**: Use `Connection::path_events()` to observe Wi-Fi ↔ cellular path switches and avoid aggressive keepalive polling during Android Doze.

## Concrete Relevance to `developing-today/code`

- **`id`**: Deploy a private `RelayMode::Custom` topology backed by self-hosted `iroh-relay` (with `auth_token` + `ClientRateLimit`) + `iroh-dns-server` + an always-on `Fleet` store-and-forward peer enforcing lost-device revocation via `EndpointHooks`.
- **`Fleet`**: Run the primary always-on `id` mesh peer on the 3-node Talos Threadripper cluster (ZFS/NVMe storage) and regional public `iroh-relay` edge nodes on GCP VMs (using GCP credits) for low-latency global + browser WebSocket reachability.
- **`Launchpad`, `Super` & `ROC Arcade`**: Serve `ROC Arcade` and `Super` browser shells over HTTPS pointing at `id`'s self-hosted regional `iroh-relay` endpoints so Wasm clients can sync save states and fetch blobs without hitting `n0`'s rate-limited dev relays.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Iroh 1.0` June 15, 2026 release, `noq` QUIC stabilization, `Connection::paths()` / `Connection::path_events()`, `EndpointHooks`, per-endpoint metrics, `iroh doctor`, `ClientBuilder::auth_token` (`#4205`), `ClientRateLimit::new` (`#4226`), `AcmeConfig::letsencrypt` (`#4166`), and `iroh-dns-server` `StoreConfig`/`DnsConfig::new` (`#4160`, `#4226`) are verified from `iroh.computer/roadmap`, `iroh.computer/blog/iroh-1-0-0-rc-0`, and `github.com/n0-computer/iroh`. Browser Wasm relay-only WebSocket behavior (no UDP, no hole punching, secure context required, rate-limited `n0` dev relays) is verified from `@daviroo/iroh-web` (Dec 16, 2026).
- **Vendor / Reported Metrics**: `~90%` direct hole-punch rate, `~95%` direct traffic share, and `200M+` monthly public-relay endpoints are reported from `n0`/Iroh 1.0 release coverage.
- **Speculation / Sizing Estimates**: The `2 vCPU / 2–4 GB RAM` regional `iroh-relay` sizing and `1–2 GB RAM` always-on peer baseline are engineering estimates to be validated under real `id` + browser WebSocket load tests.

## Primary Citations

- [n0 / Iroh — `iroh 1.0` Roadmap (`EndpointHooks`, Per-Endpoint Metrics, `iroh doctor`)](https://www.iroh.computer/roadmap)
- [n0 / Iroh — `iroh 1.0.0-rc.0` Release Notes (`noq`, `path_events`, `auth_token`, `ClientRateLimit`, May 11, 2026)](https://www.iroh.computer/blog/iroh-1-0-0-rc-0)
- [GitHub — `n0-computer/iroh` Workspace (`iroh`, `iroh-relay`, `iroh-base`, `iroh-dns-server`)](https://github.com/n0-computer/iroh)
- [npm — `@daviroo/iroh-web`: Browser Wasm Relay-Only WebSocket Constraints (Dec 16, 2026)](https://npm.io/package/@daviroo/iroh-web)

## Related Research Catalog Entries

- [`Iroh 1.0` (June 15, 2026): Wire & Semver API Freeze & `QNT`](iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
- [`Iroh 1.0` Blobs Connection Pool & Hash ACL for `id`](iroh-1-0-blobs-connection-pool-and-hash-acl-for-id.md)
- [`iroh-blobs` `0.90`–`0.105` & `irpc` Upgrade Plan for `id`](iroh-blobs-090-irpc-upgrade-plan-for-id.md)
- [`Iroh` Pkarr Opt-In Discovery & LAN IP Filtering for `id`](iroh-pkarr-opt-in-discovery-and-lan-ip-filtering-for-id-starter.md)
- [`iroh 1.4.2` Relay WebSocket Close DoS (`GHSA-9cgq-f6jg-g7w6`) & Hardening (2026)](iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026.md)
