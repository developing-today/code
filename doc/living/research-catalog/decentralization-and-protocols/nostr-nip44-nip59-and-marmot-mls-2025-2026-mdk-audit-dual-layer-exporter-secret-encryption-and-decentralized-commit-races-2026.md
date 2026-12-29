# Nostr E2EE (`NIP-44` / `NIP-59` Gift Wrap) & Marmot Protocol (MDK / RFC 9420 MLS, 2025–2026): Dual-Layer Encryption, Unsigned Welcomes, and Decentralized Commit Races

- **Tier**: `r2` (Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2, Batch 048)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Related Starter (`r1`)**: [Marmot MLS and `NIP-59` Gift Wrap Group Encryption Patterns for `id`](./starter-marmot-mls-and-nip59-gift-wrap-group-encryption-patterns-for-id-2026.md)
- **Related Catalog Entries**:
  - [Matrix SDK Crypto (Vodozemac) vs. OpenMLS and `p2panda` Encryption for `id`](./matrix-sdk-crypto-vodozemac-vs-openmls-and-p2panda-encryption-for-id-2026.md)
  - [Veilid 0.5–0.6 Rust Onion-Routed P2P and Iroh Hybrid](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
  - [Willow Protocol and Meadowcap Final 2026 Spec](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)

## Executive Summary

Nostr's encrypted messaging stack evolved decisively across 2025–2026 from legacy pairwise DMs (`NIP-04`, superseded by `NIP-17`/`NIP-44`/`NIP-59`) toward scalable, forward-secure, post-compromise-secure (PCS) **RFC 9420 MLS group messaging** over untrusted relays. The initial Nostr MLS draft (`NIP-EE`, Aug 2025) was formally marked **unrecommended and superseded in late 2025 by the Marmot Protocol**, implemented in the 4-crate Rust **Marmot Development Kit (MDK)** (using **OpenMLS**) and the **White Noise** client — which completed an independent **Least Authority security audit in March 2026** ([NIP-EE Spec](https://nips.nostr.com/ee); [Crays Nostr Archive](https://www.crays.org/nostr/nips/nip-ee/); [Least Authority White Noise MDK Final Audit Report](https://leastauthority.com/wp-content/uploads/2026/03/Least-Authority-White-Noise-MDK-Final-Audit-Report.pdf)).

## Cryptographic & Relay Architecture (Marmot / `NIP-44` / `NIP-59`)

| Layer                                            | Mechanism & Design Rules                                                                                                                                                                                                                                                            | Security Property / Rationale                                                                                                 |
| :----------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------- |
| **Inner Group State (RFC 9420 MLS)**             | OpenMLS TreeKEM ratcheting, epoch commits, and key packages; MLS Credential signing key **MUST differ** from the user's Nostr identity key and rotate over time                                                                                                                     | Forward secrecy + post-compromise security (PCS) scaling to large groups without $O(N)$ pairwise re-encryption                |
| **Outer Relay Wrapper (`kind: 445` + `NIP-44`)** | Serialized `MLSMessage` encrypted a **second time** with `NIP-44` using a conversation key derived from the 32-byte MLS `exporter_secret` (labeled `"nostr"`, rotated on every Commit epoch); signed by an **ephemeral sender pubkey** with only a rotatable `h`-tag Nostr group ID | Obfuscates group membership, sender identity, and group size from untrusted relays while preserving efficient `h`-tag fan-out |
| **Welcome Delivery (`kind: 444` + `NIP-59`)**    | Welcome events **MUST remain unsigned** and omit `h` or group-identifying tags, then are sealed and **NIP-59 gift-wrapped** before relay publication                                                                                                                                | If a Welcome leaks, an attacker cannot republish it as a valid signed Nostr event or correlate it to a group ID               |
| **Reference Implementation (MDK)**               | 4-crate Rust **Marmot Development Kit (MDK)** audited by Least Authority (Mar 20, 2026) for the White Noise app                                                                                                                                                                     | Portable Rust core reusable across desktop, mobile (Android/iOS), and Wasm                                                    |

_Sources: [NIP-EE Specification (superseded by Marmot)](https://nips.nostr.com/ee), [Least Authority White Noise MDK Final Audit Report (Mar 20, 2026)](https://leastauthority.com/wp-content/uploads/2026/03/Least-Authority-White-Noise-MDK-Final-Audit-Report.pdf)._

## Critical Failure Modes & Protocol Trade-Offs

1. **Decentralized MLS Commit Race Conditions**:
   - RFC 9420 MLS assumes a logically centralized Delivery Service (DS) that totally orders `Commit` messages per epoch.
   - Because Nostr fans out `kind: 445` events across multiple independent, eventually consistent relays, two group members can concurrently publish competing `Commit` events for epoch $E+1$. Clients must enforce deterministic conflict resolution / rollback-and-replay rules so the group does not permanently fork into partitioned epochs.
2. **Metadata vs. Fan-Out Trade-Off**:
   - Exposing a shared `h` tag allows relays to index and push group events efficiently, but reveals traffic volume and timing correlation for that `h` tag until admins rotate the Nostr group ID. Stronger traffic-analysis resistance requires onion routing (see [Veilid 0.5–0.6](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)).
3. **Relay Availability & State Catch-Up**:
   - If a mobile/offline client misses an epoch `Commit` purged by a relay, it cannot decrypt subsequent epochs without re-syncing missed Commits or being re-added via a fresh Welcome.

## Comparison: Marmot (MLS over Relays) vs. Matrix Vodozemac vs. `p2panda`

- **Marmot / MDK (OpenMLS + NIP-44/59)**: Best blueprint when you have **untrusted, stateless pub/sub relays** (Nostr, NATS, or Cloudflare Durable Object fan-out) and want strong metadata hiding (ephemeral pubkeys + rotatable `h` tags + unsigned gift-wrapped Welcomes).
- **Matrix Vodozemac (Olm/Megolm)**: Mature federated homeserver UX, but homeservers see full room membership graphs and Megolm lacks MLS's tree-based PCS scaling ([Matrix Vodozemac vs. OpenMLS](./matrix-sdk-crypto-vodozemac-vs-openmls-and-p2panda-encryption-for-id-2026.md)).
- **`p2panda` / Willow**: Purpose-built for offline-first, eventually consistent CRDT/log replication without strict total ordering on every group state transition ([Willow Protocol](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)).

## Concrete Relevance to `id` and `fleet`

1. **Double-Envelope Pattern for Untrusted Relays**: Even if `id` transports messages over **Iroh relays** or **NATS** instead of Nostr relays, Marmot's pattern — **RFC 9420 MLS inner payload + epoch-derived `exporter_secret` outer envelope + unsigned gift-wrapped Welcomes** — cleanly hides group membership and sender identity from relay operators.
2. **Separate Signing Keys from Identity Keys**: Enforce Marmot/OpenMLS's rule that per-group MLS credential signing keys are distinct from long-term `id` identity keys and rotate on epoch transitions.
3. **Explicit Commit-Ordering Strategy**: For `id` group rooms, either designate a lightweight per-room sequencer (e.g., a Cloudflare Durable Object or elected Raft/leader peer acting as a blind MLS Delivery Service) or implement Marmot-style deterministic commit tie-breaking to eliminate epoch forks.

## Primary Sources

- [Least Authority — White Noise / MDK (Marmot Development Kit) Final Audit Report (Mar 20, 2026)](https://leastauthority.com/wp-content/uploads/2026/03/Least-Authority-White-Noise-MDK-Final-Audit-Report.pdf)
- [NIP-EE: E2EE Messaging using MLS (Superseded by Marmot Protocol)](https://nips.nostr.com/ee)
- [Crays Nostr Archive — NIP-EE to Marmot Protocol Transition](https://www.crays.org/nostr/nips/nip-ee/)
