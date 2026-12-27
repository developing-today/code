# Iroh 1.0–1.7 & Modular Protocols (`iroh-gossip`, `iroh-blobs`, `iroh-docs`) — Late-2026 Refresh

- **Slug**: `iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh`
- **Category**: P2P Transport & Modular Protocols
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Iroh 1.7 PQ (`X25519MLKEM768`) & Dec 31 Relay Migration Checklist](./iroh-17-pq-x25519mlkem768-and-dec31-relay-migration-checklist-starter.md)
  - [RFC 10069 Multipath QUIC & Mobile Handoff](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
  - [Backstitch, Subduction & Bijou64 (2026)](./backstitch-automerge-godot-collab-and-subduction-bijou64-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Iroh crossed **v1.0** on June 15, 2026 ("Dial Keys, not IPs") after decoupling its core QUIC/multipath networking stack (`noq`) from application protocols (`iroh-blobs`, `iroh-gossip`, `iroh-docs`) ([Iroh 1.0 Blog](https://www.iroh.computer/blog/v1), [Iroh Roadmap](https://www.iroh.computer/roadmap)). By December 2026, core `iroh` reached **v1.7.0** (December 10, 2026), turning on **post-quantum hybrid key exchange (`X25519MLKEM768`) by default** across `iroh`, `iroh-relay`, and `iroh-dns-server` ([n0-computer/iroh Releases](https://github.com/n0-computer/iroh/releases)). Critically, public relay support for legacy `0.35.x` endpoints ends on **December 31, 2026**—making an immediate audit of any pinned `0.35.x` clients urgent.

## 2. Architecture & 2026 Release Evolution (`v0.96` → `v1.7.0`)

- **Core `iroh` (`v1.0`–`v1.7.0`)**:
  - **QUIC Multipath & `noq`**: `v0.96.0` (Jan 27, 2026) switched to mandatory QUIC multipath (retaining direct and relay paths simultaneously within a single QUIC connection) and renamed `Discovery` to `AddressLookup`; `v0.97.0` (Mar 11, 2026) introduced custom transports on `noq` ([Iroh 0.96 Blog](https://www.iroh.computer/blog/iroh-0-96-0-the-quic-multipaths-to-1-0), [Iroh Blog Index](https://www.iroh.computer/blog)).
  - **`v1.1.0`–`v1.3.0` (Aug–Sep 2026)**: Added relay rate-limit notifications, `n0-dns-resolver` configurable fallback nameservers, `RelayStatus::auth_denied_reason`, and batch datagram send/recv APIs ([Releases](https://github.com/n0-computer/iroh/releases)).
  - **`v1.4.0`–`v1.4.2` (Oct–Nov 2026)**: Fixed `RUSTSEC-2026-0346`..`0349` (`rustls`), `RUSTSEC-2026-0385` (`ctutils`), and `RUSTSEC-2026-0386` (`tokio 1.54.1`); introduced `X-Iroh-Endpoint-Id` (deprecating `X-Iroh-NodeId`), immediate local-only LAN address updates when no relays are configured, sparse LRU startup caches, and 30s captive-portal probe timeouts.
  - **`v1.5.0` (Nov 18, 2026)**: Exposed `noq::SendStream::set_affinity` and path wait helpers.
  - **`v1.6.0` (Dec 2, 2026)**: Added **Relay Protocol v3** binding the handshake to the relay URL, IPv6 `/64` pkarr rate-limiting in `iroh-dns-server`, and dropping datagrams on a full relay queue rather than stalling all relays.
  - **`v1.7.0` (Dec 10, 2026)**: Enabled **`X25519MLKEM768` post-quantum key exchange by default** (`tls-ring-ml-kem` feature, preferring `aws-lc-rs` over `ring` when both are enabled), updated `noq` to `1.7.0`, and fixed `Connection::handshake_completed()` to fail if a 0-RTT handshake never completes.
- **Modular Protocol Crates**:
  - **`iroh-gossip` (`v0.102.0`, Nov 3, 2026)**: Resumed post-1.0 protocol stabilization toward `iroh-gossip 1.0`, adding a proper per-peer send queue so a slow peer does not stall topic broadcasts ([iroh-gossip Blog](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0), [CHANGELOG](https://github.com/n0-computer/iroh-gossip/blob/main/CHANGELOG.md)).
  - **`iroh-blobs`**: Rewritten `0.90+` canary architecture (compatible `Get` wire protocol and file store format with `0.35`, adding a per-blob availability bitfield file) for BLAKE3 verified streaming from KB to TB ([iroh-blobs 0.90 Guide](https://www.iroh.computer/blog/iro