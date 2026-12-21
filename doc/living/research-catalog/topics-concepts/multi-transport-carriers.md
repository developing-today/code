# Multi-Transport Carriers & Asymmetric Routing

- **Status:** `Active Baseline`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#13926`, `#13929`
- **Related Entries:** [`iroh.md`](../software-tools/iroh.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Multi-transport reach treats every network protocol (QUIC, WSS/HTTPS, WebRTC, HTTP polling, Bluetooth/NFC, LoRa, email/sneakernet) as a pluggable carrier adapter declaring its latency, bandwidth, MTU, symmetry, and trust guarantees.

## 2. Architecture / Mechanics / Specification

- Asymmetric paths are first-class (e.g., downlink via broadcast/CDN or HTTPS, uplink via low-bandwidth relay or queued bundle).
- Capability negotiation picks the highest-capability carrier available with graceful fallback.

## 3. State of the Art & Prior Art

Comparable to Happy Eyeballs (RFC 8305), Delay-Tolerant Networking (Bundle Protocol RFC 9171), and libp2p multiaddrs. Strengths: survives hostile NATs, firewalls, and intermittent connectivity. Limits: testing adapter fallback matrices requires synthetic fault injection.

## 4. Related Entities for Recursive Discovery

- RFC 8305 Happy Eyeballs v2
- RFC 9171 Delay-Tolerant Networking (DTN) Bundle Protocol
- WebTransport & WebRTC DataChannels

## Supplemental: Relevance to `developing-today/code`

- Tracked under active epic `#13926` and adapter-contract design `#13929` (census goal `multi-transport-reach-*`).
- Also referenced in `#28444` for spanning microcontroller → desktop → datacenter tiers.
