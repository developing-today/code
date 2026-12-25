# `p2panda-discovery` — Confidential Topic & Node Discovery via PET/PSI

- **Slug**: `p2panda-discovery-confidential-topic-routing`
- **Category**: `protocols-standards`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [p2panda 0.8.x Modular Local-First Stack](./p2panda-08-auth-crdt-spaces-discovery.md)
  - [Iroh P2P Networking Stack](../software-tools/iroh.md)
  - [Security Fail-Closed & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Overview

**`p2panda-discovery`** (v0.8.2 on crates.io, ~1,135 SLoC, MIT/Apache-2.0) solves a core privacy failure in decentralized P2P networks: announcing group or document identifiers on a public DHT leaks social graphs and topic membership to passive observers. `p2panda-discovery` enables peers to discover shared topics and exchange transport addresses **without revealing any non-overlapping topics**.

## Initial Verified Findings (Late 2026)

- **Secret High-Entropy Topics**: Each topic is a cryptographically random hash acting like a shared capability/symmetric secret for a document, chat group, or shared space.
- **Three-Part Design**:
  1. **Peer Sampling**: Random-walk depth-first traversal starting from bootstrap nodes in the local address book, with frequent resets to explore broadly and avoid cycles.
  2. **Confidential Exchange Protocol**: Runs over direct, authenticated E2EE peer connections (never a public DHT), exchanging salted/hashed topic identifiers (Private Equality Testing / Private Set Intersection) in linear time $O(N)$ relative to topic count.
  3. **Address Book**: Persistent local storage for known node endpoints and associated topics.
- **Allow-List Composition**: Designed to pair with `p2panda-net` allow-lists so families, teams, or collectives only run topic discovery with explicitly trusted peers.

## Open Questions for Deep Research (`r2`)

1. Measure scaling limits of linear-time salted-hash PET/PSI when a user belongs to 1,000+ topics across intermittent mobile connections.
2. Compare `p2panda-discovery` confidential rendezvous against Willow's Meadowcap/WGP private area intersection and Iroh's Pkarr/Mainline DHT discovery.
3. Evaluate applicability to `id` / `Fleet` private workspace discovery where metadata leakage must fail closed.

## Primary Links

- [p2panda-discovery v0.8.2 on crates.io](https://crates.io/crates/p2panda-discovery)
- [p2panda-discovery Source & Module Docs](https://crates.io/crates/p2panda-discovery/code)
- [p2panda Official Site](https://p2panda.org/)
