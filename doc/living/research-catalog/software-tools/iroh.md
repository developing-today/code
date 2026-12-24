# Iroh P2P Networking Stack

- **Status:** `Active Baseline`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#13926`, `#28444`, `#28057`
- **Related Entries:** [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

Iroh is a Rust peer-to-peer networking stack built on QUIC (`quinn`). Peers are addressed by cryptographic Ed25519 node IDs (`EndpointId`), establishing direct NAT-traversed connections with relay fallback (`iroh-relay`) and content-addressed transfer (`iroh-blobs`).

## 2. Architecture / Mechanics / Specification

- QUIC connection migration and multiplexed bidirectional streams (RFC 9000).
- BLAKE3 verified streaming (`bao` / `iroh-blobs`) enabling partial range verification.
- ALPN-based protocol multiplexing per application service.
- Relay servers assist discovery and fallback when direct UDP hole-punching fails.

## 3. State of the Art & Prior Art

Comparable to libp2p, Tailscale/WireGuard DERP relays, and Hypercore/Holepunch. Strengths: minimal protocol surface, strong QUIC/TLS 1.3 defaults, and verifiable partial blob reads. Limits: UDP-restricted corporate/cellular networks require relay capacity; DDoS protection for public relays requires upstream filtering (e.g., Magic Transit / Programmable Flow Protection).

## 4. Related Entities for Recursive Discovery

- QUIC (RFC 9000 / RFC 9368 compatible version negotiation)
- BLAKE3 / Bao verified streaming
- WebTransport / HTTP/3
- Mainline DHT / PKARR DNS-like discovery

## Supplemental: Relevance to `developing-today/code`

- Used across 15 workspace crates in `pkgs/id/crates/` (`id-android-remote`, `id-cli`, `id-client`, `id-core`, `id-directory`, `id-events`, `id-groups`, `id-hw-shell`, `id-native-shell`, `id-store`, `id-sync`, `id-tui-shell`, `id-web`, `id-wire`, `id-worlds`) for peer sync, blob transfer, and opt-in public discovery (`#28057`), pinned in `pkgs/id/Cargo.toml` to `iroh = "1"`, `iroh-blobs = "0.103"`, `iroh-docs = "0.101"`, `iroh-gossip = "0.101"`, `iroh-mdns-address-lookup = "0.6"`, `iroh-mainline-address-lookup = "0.6"`, and `iroh-mainline-endpoint-discovery = "0.2"`.
- Census goal `scope-cloudflare-programmable-flow-protection-for-iroh-relays` concluded PFP applies only to the relay fleet and requires a Magic Transit Enterprise quote (no purchase today).
- Open gap: full production embedded `iroh-relay` server wiring inside `id serve` and DHT/discovery parity (`#28444`).
