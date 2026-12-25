# DTN Bundle Protocol v7 (RFC 9171), BPSec (RFC 9172) & Store-and-Forward Sneakernet

- **Status:** `Starter Draft`
- **Category:** `protocol-standard`
- **Lane:** `lane-2` (`decentralization-protocols`)
- **Tracking Issue(s):** `#20785`, `#13926`, `#13929`, `#28444`
- **Related Entries:** [`../topics-concepts/multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`../crosscutting/offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md), [`p2panda-local-first-sync-stack.md`](p2panda-local-first-sync-stack.md)
- **Last Updated:** `2026-12-20`
- **Next Refresh:** `2027-03-20`

## 1. Overview

**Bundle Protocol version 7 (BPv7, RFC 9171)** and **Bundle Protocol Security (BPSec, RFC 9172)** define a CBOR-encoded, store-and-forward networking layer engineered for extreme delay, disruption, and asymmetric links—from deep-space relays to disaster-zone mesh networks, LoRa, BLE, and air-gapped USB/QR sneakernet transfers ([RFC 9172 / IETF DTN](https://www.ietf.org/archive/id/draft-many-tiptop-ip-architecture-01.html)).

## 2. Initial Notes & Open Research Questions

- **Convergence-Layer Adapters (CLAs):** BPv7 decouples bundle custody from the underlying transport (`RFC 9174` TCPCLv4, UDP, BLE, LoRa, filesystem/USB drops), matching `developing-today/code`'s `Carrier` adapter philosophy (`#13929`).
- **Open Questions for Deep Research:**
  1. Minimal CBOR BPv7 + BPSec profile in Rust (`bp7` / `dtn7-rs`) for microcontroller/LoRa and mobile sneakernet export.
  2. Bundle lifetime/TTL eviction and fragmentation vs. BLAKE3/Bao verified chunk streaming.
  3. Interop with `id` private archive bundles (`#27943`) for offline device-to-device transfer.
