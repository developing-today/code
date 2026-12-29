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
  - **`iroh-blobs`**: Rewritten `0.90+` canary architecture (compatible `Get` wire protocol and file store format with `0.35`, adding a per-blob availability bitfield file) for BLAKE3 verified streaming from KB to TB ([iroh-blobs 0.90 Guide](https://www.iroh.computer/blog/iroh-blobs-0-90-changes), [n0-computer/iroh](https://github.com/n0-computer/iroh)).
  - **`iroh-docs`**: Multi-dimensional key-value replicas persisted in a single `redb` file, storing 32-byte BLAKE3 hashes + sizes + timestamps signed by both Namespace and Author keypairs ([n0-computer/iroh-docs](https://github.com/n0-computer/iroh-docs)).

## 3. Support Deadlines, Trade-Offs & Failure Modes

- **Imminent Relay Sunset (Dec 31, 2026)**: Public n0 relay support for `0.35.x` terminates **December 31, 2026** (canary `0.9x` and `1.0.0-rcX` already ended September 30, 2026) ([Iroh 1.0 Blog](https://www.iroh.computer/blog/v1)). Any `0.35.x` binary relying on n0 public relays will lose fallback connectivity unless upgraded to `>= 1.0` (ideally `1.7.0`) or pointed at self-hosted relays.
- **Crypto Backend Selection**: With `v1.7.0` preferring `aws-lc-rs` over `ring` for `X25519MLKEM768`, cross-compilation toolchains (Android NDK, musl, Nix builds) must verify `aws-lc-rs` / `cmake` build hygiene or explicitly enable `tls-ring-ml-kem`.
- **0-RTT Footgun**: Pre-`v1.7.0` callers could observe a misleading `handshake_completed()` when 0-RTT failed; always require `>= v1.7.0` for 0-RTT streams.

## 4. Cross-Platform, Wasm & Android Implications

- **Direct-First Efficiency**: n0 reports ~95% of connection traffic traverses directly between devices rather than relays (vendor claim), cutting cloud egress costs ([Iroh 1.0 Blog](https://www.iroh.computer/blog/v1)).
- **Android & Mobile**: `v1.4.0`'s LAN-only address refresh and `v1.5.0`'s `SendStream::set_affinity` plus QUIC multipath improve Wi-Fi/cellular transitions; `v1.0.3`+ runs Android CI on self-hosted runners.

## 5. Concrete Relevance to `developing-today/code`

- **`id` & `fleet`**: Upgrade any `iroh` dependencies to **`v1.7.0`** before Dec 31, 2026 to retain public relay compatibility, gain default `X25519MLKEM768` PQ transport, pick up `RUSTSEC-2026-0346..0349` / `0385` / `0386` fixes, and adopt Relay Protocol v3 (`X-Iroh-Endpoint-Id`).
- **Self-Hosted Relays (`fleet` / homelab)**: Deploy `iroh-relay v1.7.0` and `iroh-dns-server v1.7.0` with IPv6 `/64` pkarr rate limits and PQ key exchange enabled by default.
- **`iroh-gossip` + `iroh-blobs`**: Pair `iroh-gossip v0.102.0+` (non-blocking slow-peer send queues) with `iroh-blobs` for `id` presence/pubsub and verified artifact distribution.

## 6. Verification & Epistemic Notes

- **Verified Facts**: Exact `v1.0.3` through `v1.7.0` release dates, commits, PRs, `X25519MLKEM768` default, Relay Protocol v3, `RUSTSEC` IDs, `iroh-gossip 0.102.0` release date, and the Dec 31, 2026 `0.35.x` relay sunset are verified directly from GitHub Releases and `iroh.computer` primary posts.
- **Vendor Claims**: The "95% of data transferred directly" figure is n0's reported production observation.
