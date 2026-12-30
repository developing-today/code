---
slug: iroh-1-0-to-1-4-noq-quic-blake3-verified-streaming-irpc-2026
title: "Iroh 1.0–1.4 (n0-computer, 2026): Dial-by-Ed25519-Key QUIC (noq), iroh-blobs BLAKE3 Verified Streaming & irpc 1.0"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - iroh-1-4-blobs-irpc-for-id-sync-transport.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# `Iroh` `1.0`–`1.4` (`n0-computer`, 2026): Dial-by-Ed25519-Key QUIC (`noq`), `iroh-blobs` BLAKE3 Verified Streaming & `irpc 1.0`

## Summary

After four years and a decisive pivot away from IPFS/Kubo compatibility, `n0-computer` shipped **`iroh 1.0`** (Jul 2026), **`iroh 1.4.0`** (Oct 2026), and **`irpc 1.0`** (Nov 2026). Iroh replaces IP addresses, `multiaddrs`, and `multihashes` with one opinionated Rust stack: **Ed25519 `EndpointId`s**, **QUIC (`noq`)** with hole-punching + relay fallback, **ALPN protocol routing**, and **BLAKE3 verified streaming** (`iroh-blobs`).

## Architecture & Evolution

- **Why Iroh Left IPFS/libp2p Behind (`The road to iroh 1.0`, Jul 2026)**:
  - A concrete real-world requirement—resumable large backup transfer between **DeltaChat** devices on mobile—exposed IPFS/libp2p's heavy dependency tree and suboptimal throughput.
  - Dropping multihash/multiaddr/multi-transport abstractions for **Ed25519 + QUIC + BLAKE3** yielded near-optimal throughput and a small enough Rust footprint to embed on iOS, Android, Linux, macOS, and Windows.
- **2026 Ecosystem Milestones**:
  - **`iroh 0.96`** (Jan 2026): QUIC Multipath; **`iroh 0.97`** (Mar 2026): Custom Transports & `noq` QUIC engine; **`iroh 1.0`** (Jul 2026) & **`iroh 1.4.0`** (Oct 13, 2026): Security updates and improved local networking.
  - **`iroh-blobs`** (`0.104` canary Oct 19, 2026; `0.35` still recommended for conservative production): Content-addressed **BLAKE3** verified streaming of arbitrary blobs and `HashSeq` link sequences over QUIC streams.
  - **`iroh-gossip`** (Nov 2, 2026 release) & **`irpc 1.0`** (Nov 3, 2026): Stable wire format, cancellation-safe streaming RPC, and protocol evolution primitives for Iroh apps; **`iroh-dns-server`** provides DNS/Pkarr endpoint lookup (`dns.iroh.link`).

## Design Trade-Offs & Failure Modes

- **`iroh-blobs` Security Advisory (Oct 2, 2026)**: A bug in the `iroh-blobs` event mask allowed any remote peer to push arbitrary blobs into a provider's store—underscoring the need for strict ALPN/handler authorization and prompt crate upgrades.
- **Relay Infrastructure & Single-Choice Cryptographic Agility**: Hole-punching relies on `iroh-relay` (public relays, Iroh Services Pro authenticated shared relays launched Sep 2026, or self-hosted `iroh-relay`), and hard-coding Ed25519 + BLAKE3 trades cryptographic agility for simplicity (future primitives require new Rust types).

## Cross-Platform, Wasm & Android Implications

- Production-proven on Android, iOS, Linux, macOS, and Windows (via DeltaChat and `dumbpipe`); QUIC + WebTransport/relay bridges enable browser/Wasm participation where raw UDP is blocked.

## Concrete Relevance to `developing-today/code`

- **Flagship `id` & Nix Artifact Streaming**: `iroh 1.4` + `irpc 1.0` + `iroh-blobs` (with self-hosted `iroh-relay`) is a natural fit for **[peer-to-peer `id` document/blob sync and verified binary streaming](iroh-1-4-blobs-irpc-for-id-sync-transport.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Iroh's IPFS -> Ed25519 + QUIC (`noq`) + BLAKE3 pivot (DeltaChat use case), `iroh 0.96` Multipath (Jan 2026), `0.97` `noq` (Mar 2026), `1.0` (Jul 2026), `1.4.0` (Oct 13, 2026), `iroh-blobs` Oct 2, 2026 push-mask security fix + `0.104` canary (Oct 19, 2026), `iroh-gossip` (Nov 2, 2026), and `irpc 1.0` (Nov 3, 2026) are verified from `iroh.computer/blog` and `github.com/n0-computer/iroh*`.

## Primary Citations

- [Iroh Blog — The Road to `iroh 1.0` (Jul 9, 2026)](https://www.iroh.computer/blog/the-road-to-iroh-1-0)
- [Iroh Blog — `iroh 1.4.0`, `iroh-blobs` Security Fix & `irpc 1.0` Releases (2025–2026)](https://www.iroh.computer/blog)
- [GitHub — `n0-computer/iroh` & `n0-computer/iroh-blobs`](https://github.com/n0-computer/iroh)
