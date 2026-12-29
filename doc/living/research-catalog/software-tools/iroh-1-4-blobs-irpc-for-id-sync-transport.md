---
slug: iroh-1-4-blobs-irpc-for-id-sync-transport
title: "Adopting iroh 1.4 + irpc 1.0 + iroh-blobs for id Peer-to-Peer Sync & Verified Artifact Streaming"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - iroh-1-0-to-1-4-noq-quic-blake3-verified-streaming-irpc-2026.md
  - bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md
  - blake3-182-and-bao-tree-verified-streaming-chunk-groups-2026.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# Adopting `iroh 1.4` + `irpc 1.0` + `iroh-blobs` for `id` Peer-to-Peer Sync & Verified Artifact Streaming

## Executive Summary

**`iroh 1.4.0`** (Oct 2026), **`irpc 1.0`** (Nov 2026), and **`iroh-blobs`** form a production-proven, opinionated Rust peer-to-peer transport stack built around **Ed25519 `EndpointId`s**, **TLS 1.3 Raw Public Keys (RFC 7250)** over **QUIC (`noq`)**, **ALPN protocol multiplexing**, and **BLAKE3/Bao verified streaming**. Replacing IPFS/libp2p abstractions with this narrow primitive set gives `id` direct hole-punched device-to-device sync across Linux, macOS, Windows, and Android plus deterministic content-addressed Nix/artifact streaming—provided two operational controls are strictly enforced: **(1) fail-closed `EndpointHooks` + ALPN capability allowlists** (preventing unauthorized blob pushes like the Oct 2, 2026 `iroh-blobs` event-mask vulnerability), and **(2) self-hosted `iroh-relay` nodes on NixOS/Fleet** with WebPKI TLS and Prometheus per-endpoint metrics.

**Recommendation for `id` & `Fleet`**: Standardize `id`'s peer-to-peer transport on `iroh 1.4+` + `irpc 1.0` with fail-closed `EndpointHooks` and explicit per-ALPN peer allowlists, pin patched `iroh-blobs` (tracking the `0.35` conservative production line until `0.104+` stabilizes), and run dedicated self-hosted `iroh-relay` instances on NixOS/`Fleet` so `id` never depends on third-party public relays.

---

## Architecture, Protocol Layers & Security Hardening

| Layer                    | Crate / Component                            | Wire & Auth Mechanism                                                                         | Role in `id` & `Fleet`                                                           |
| :----------------------- | :------------------------------------------- | :-------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------- |
| **Endpoint & Transport** | `iroh 1.4.0` (`noq` QUIC)                    | TLS 1.3 Raw Public Keys (`RFC 7250`) mutual Ed25519 auth; QUIC hole-punching + relay fallback | Dial-by-`EndpointId` peer mesh across desktop, Android, and Fleet servers        |
| **Connection Gate**      | `EndpointHooks` + `Router` ALPN dispatch     | Per-connection lifecycle callbacks inspecting peer `EndpointId` and negotiated ALPN           | Fail-closed peer allowlisting before any `iroh-blobs` or `irpc` handler executes |
| **Control & RPC**        | `irpc 1.0`                                   | Cancellation-safe multiplexed streaming RPC over QUIC streams with stable `1.0` wire format   | Workspace metadata sync, pairing handshakes, and capability token exchange       |
| **Verified Bulk Data**   | `iroh-blobs` (`BLAKE3` + `HashSeq`)          | 32-byte BLAKE3 content addressing; `HashSeq` blob lists for directories/archives              | Resumable, chunk-verified transfer of attachments, game cartridges, and Nix NARs |
| **Relay & Discovery**    | `iroh-relay` + `iroh-dns-server` (Pkarr/DoH) | Standard WebPKI TLS + encrypted WebSocket relay fallback when UDP hole-punching fails         | Unthrottled private relay & endpoint discovery hosted on NixOS/`Fleet`           |

### Key Question 1: ALPN AuthZ Hardening (`EndpointHooks` & `iroh-blobs` Push Prevention)

The **October 2, 2026 `iroh-blobs` security advisory** demonstrated a concrete failure mode: an event-mask bug allowed any remote peer to push arbitrary blobs into a provider's local store. Even after patching the crate, `id` must enforce defense-in-depth at three boundaries:

1. **Connection-Level Gate (`EndpointHooks`)**: Register `iroh`'s `EndpointHooks` on every `Endpoint` so incoming connections are inspected against the authenticated remote `EndpointId` (verified cryptographically via TLS 1.3 RFC 7250 Raw Public Keys) before allocating protocol handlers. Reject unknown `EndpointId`s immediately unless connecting on an explicit, rate-limited pairing ALPN.
2. **Protocol-Level ALPN Separation**:
   - Separate read-only public/ticket fetch ALPNs from mutating sync/push ALPNs (`id/blobs-read/v1` vs. `id/irpc-sync/v1`).
   - Disable inbound `iroh-blobs` push by default on every `id` node and `Fleet` cache peer; require receivers to pull explicitly by verified 32-byte BLAKE3 hash (or signed `HashSeq` share ticket delivered over an authenticated `irpc` control stream).
3. **Device Pairing & Scoped Tickets**: Follow the proven `iroh-blobs` ticket + pairing model: exchange short pairing codes over a dedicated control ALPN where each device signs connection-bound keying material with its Ed25519 device secret, then store trusted `EndpointId`s in `id`'s local allowlist.

### Key Question 2: Self-Hosted `iroh-relay` Packaging on NixOS / `Fleet`

Relying on public `n0` relays introduces latency variance, rate limits, and third-party availability dependencies. Deploying a self-hosted `iroh-relay` on NixOS/`Fleet` keeps relayed traffic inside `developing-today` infrastructure:

1. **TLS & Reverse Proxy Topology**:
   - Direct peer-to-peer links use QUIC + RFC 7250 RPK, whereas `iroh-relay` control/fallback connections use **standard WebPKI TLS over HTTPS/WebSocket** (plus optional STUN/UDP on port `3478` for NAT discovery).
   - Terminate WebPKI TLS directly in `iroh-relay` (via ACME/Let's Encrypt or `cert-manager` certs) or behind a WebSocket-capable TLS proxy (Cloudflare Tunnel / Envoy Gateway on port `443`), keeping UDP `3478` exposed directly on the public/Tailscale IP for STUN.
   - Because relayed traffic is end-to-end encrypted inside the peers' QUIC sessions (the relay only forwards opaque QUIC packets over an encrypted WebSocket), even a compromised relay cannot decrypt `id` payloads.
2. **Declarative NixOS Module & Observability**:
   - Package `iroh-relay` as a hardened `systemd` unit (`DynamicUser=true`, `CapabilityBoundingSet=`, `NoNewPrivileges=true`, `ProtectSystem=strict`, `ReadOnlyPaths=/`).
   - Expose `iroh-relay`'s Prometheus metrics endpoint strictly on the private Tailscale/cluster interface (never public internet) and scrape alongside `iroh 1.0+`'s **per-endpoint metrics** to track direct-vs-relayed connection ratio, hole-punch success rate, and relay bandwidth saturation.

---

## History, Evolution & Ecosystem Trajectory

- **IPFS Pivot → `iroh 1.0` (Jul 2026) → `1.4.0` (Oct 13, 2026)**: Driven by DeltaChat's real-world mobile backup transfer constraints, `n0-computer` dropped libp2p/multiaddr/multihash in favor of Ed25519 + QUIC (`noq`, `0.97`) + QUIC Multipath (`0.96`) + BLAKE3.
- **Protocol Modularization (`1.0` Roadmap)**: `iroh-blobs`, `iroh-gossip`, and `iroh-docs` were extracted into standalone repositories; `irpc 1.0` stabilized the streaming RPC wire format on November 3, 2026.
- **Cross-Language Interop**: Clean-room ports like `go-iroh` (Dec 2026) target wire compatibility with Rust `iroh` via RFC 7250 RPK + QUIC + `iroh-relay`, validating the stability of Iroh's wire specification.

---

## Trade-Offs, Failure Modes & Performance Characteristics

| Dimension                            | Strength                                                                                  | Failure Mode / Mitigation                                                                                                    |
| :----------------------------------- | :---------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------- |
| **Throughput & Resumability**        | Near-line-rate QUIC + BLAKE3 Bao chunk verification; instant resume on flaky mobile links | Large `HashSeq` transfers on symmetric NATs fall back to `iroh-relay`; self-host relays near users to avoid bottlenecks      |
| **Cryptographic Agility**            | Single Ed25519 + BLAKE3 stack eliminates negotiation bugs and shrinks mobile binaries     | Hard-coded primitives mean future post-quantum migration requires new endpoint/key types                                     |
| **Observability (`qlog` & Metrics)** | Per-endpoint metrics and `qlog` frame tracing isolate connection stalls per peer          | Never enable `SSLKEYLOGFILE` / TLS key logging in production builds                                                          |
| **Crate Versioning**                 | `iroh 1.4` and `irpc 1.0` provide stable API/wire foundations                             | `iroh-blobs` split between `0.35` (conservative prod) and `0.104` canary; pin exact versions and monitor security advisories |

---

## Cross-Platform, Wasm & Android Implications

- **Android (`arm64-v8a`) & iOS**: Production-proven via DeltaChat; embed `iroh 1.4` + `irpc 1.0` inside `id`'s consolidated Rust `cdylib` (`16 KB` ELF aligned via `NDK r28+`) and pause background relay keep-alives gracefully under Android Doze.
- **Browser (`wasm32`)**: Browsers cannot open raw UDP sockets for QUIC hole-punching, so browser `id` clients connect via `iroh-relay` WebSocket / WebTransport bridges hosted on `Fleet` or Cloudflare.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Documentation & Release Notes)

- `iroh 1.0` (Jul 2026), `iroh 1.4.0` (Oct 13, 2026), `iroh-gossip` (Nov 2, 2026), and `irpc 1.0` (Nov 3, 2026) shipped on the `noq` QUIC engine with Ed25519 `EndpointId`s, RFC 7250 Raw Public Keys in TLS 1.3, `EndpointHooks` for connection auth/inspection, per-endpoint metrics, and standalone `iroh-blobs` (`0.35` conservative prod / `0.104` canary; Oct 2, 2026 push-mask security advisory patched) ([Iroh Blog — Road to `1.0`](https://www.iroh.computer/blog/the-road-to-iroh-1-0), [Iroh Roadmap](https://www.iroh.computer/roadmap), [Iroh Blog](https://www.iroh.computer/blog)).
- Relay, Pkarr, DoH, and DoT connections use standard WebPKI TLS (with encrypted WebSocket relay fallback), while direct peer-to-peer QUIC uses TLS 1.3 RFC 7250 Raw Public Keys ([go-iroh Interop Spec](https://github.com/tmc/go-iroh)).
- `iroh-blobs` addresses opaque byte sequences by 32-byte BLAKE3 hashes and folders/collections via `HashSeq`, with share tickets packing `EndpointId`, relay/address hints, and blob hash ([Dashbeam Reference](https://github.com/tonyantony300/dashbeam)).

### Vendor Claims

- `n0-computer` reports that dropping IPFS/libp2p for Ed25519 + QUIC + BLAKE3 achieved near-optimal transfer throughput and a small enough footprint for mobile embedding in DeltaChat ([Iroh Blog — Road to `1.0`](https://www.iroh.computer/blog/the-road-to-iroh-1-0)).

### Speculation & Open Engineering Questions

- **Cloudflare Tunnel vs. Direct Public IP for `iroh-relay`**: Running `iroh-relay` HTTPS/WebSocket behind Cloudflare Tunnel hides the homelab origin IP cleanly, but disables UDP STUN on that hostname unless a separate direct-IP STUN/relay endpoint is advertised; measure hole-punch success rates across both topologies on `Fleet`.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Primary Consumer)**: Core peer-to-peer transport (`iroh 1.4` + `irpc 1.0` + `iroh-blobs`) for multi-device world sharing, encrypted document sync, and resumable media transfers with fail-closed `EndpointHooks`.
- **Fleet**: Hosts declarative NixOS `iroh-relay` + `iroh-dns-server` nodes with private Prometheus metrics and always-on `id` sync peers.
- **Launchpad**: Can distribute verified Nix NARs and ROC Arcade cartridge bundles over `iroh-blobs` BLAKE3 verified streaming alongside the Cloudflare Nix binary cache.
- **Super & Roc**: Reuse `id`'s `irpc 1.0` streams for peer discovery and multiplayer lobby signaling.

---

## Bidirectional Cross-Links

- [`Iroh` `1.0`–`1.4` (`n0-computer`, 2026): Dial-by-Ed25519-Key QUIC (`noq`), `iroh-blobs` BLAKE3 Verified Streaming & `irpc 1.0`](iroh-1-0-to-1-4-noq-quic-blake3-verified-streaming-irpc-2026.md)
- [Bao Tree 16 KiB Outboard Verification for `id` & Nix Cache](bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md)
- [BLAKE3 `1.8.2` & Bao Tree Verified Streaming Chunk Groups (2026)](blake3-182-and-bao-tree-verified-streaming-chunk-groups-2026.md)
- [Security Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Primary Citations

- [Iroh Blog — The Road to `iroh 1.0` (Jul 9, 2026)](https://www.iroh.computer/blog/the-road-to-iroh-1-0)
- [Iroh Official Roadmap (`RFC 7250` RPK, `EndpointHooks`, Per-Endpoint Metrics, Feb 9, 2026)](https://www.iroh.computer/roadmap)
- [Iroh Blog — `iroh 1.4.0`, `iroh-blobs` Security Fix & `irpc 1.0` Releases](https://www.iroh.computer/blog)
- [GitHub — `tmc/go-iroh` (Wire Compatibility: WebPKI Relay vs. RFC 7250 Direct QUIC, Dec 19, 2026)](https://github.com/tmc/go-iroh)
- [GitHub — `tonyantony300/dashbeam` (`iroh-blobs`, `HashSeq`, Share Tickets & Pairing ALPN)](https://github.com/tonyantony300/dashbeam)
