# Decentralized Social & Graph Protocols (AT Protocol, Nostr & ActivityPub)

- **Status:** `Starter Draft`
- **Category:** `protocol-standard`
- **Lane:** `lane-2` (`decentralization-protocols`)
- **Tracking Issue(s):** `#20785`, `#28444`
- **Related Entries:** [`../software-tools/iroh.md`](../software-tools/iroh.md), [`p2panda-local-first-sync-stack.md`](p2panda-local-first-sync-stack.md), [`id-graph-v1.md`](id-graph-v1.md)
- **Last Updated:** `2026-12-20`
- **Next Refresh:** `2027-03-20`

## 1. Overview

Compares the three dominant open social/graph federation models in 2026: **ActivityPub** (W3C standard; server-bound `@user@instance` actors pushing to follower inboxes), **AT Protocol** (Bluesky; portable DID identities, user-owned Personal Data Servers [PDS], Merkle Search Tree [MST] signed repos, formal Lexicon schemas, and decoupled Relays/AppViews; [ActivityPub vs. AT Protocol](https://fediview.com/articles/activitypub-vs-atproto-understanding-protocols/)), and **Nostr** (stateless Ed25519 keypair identities publishing signed JSON events to dumb WebSocket relays).

## 2. Initial Notes & Open Research Questions

- **Identity & Portability Trade-Off:** ActivityPub maximizes self-hosting simplicity but ties identity and history to an instance; AT Protocol delivers portable DIDs and schema-validated Lexicons at the cost of heavy Relay/AppView centralization risk; Nostr maximizes censorship resistance and simplicity at the cost of relay discovery and spam moderation.
- **Open Questions for Deep Research:**
  1. Mapping AT Protocol's signed MST/CAR repo model vs. `id-graph-v1.md` and Iroh/BLAKE3 namespaces (`#28444`).
  2. Evaluating Lexicon-style formal schemas vs. JSON Schema/CBOR for cross-app ROC Arcade leaderboards and social feeds.
  3. Spam/Sybil mitigation and portable blocklists/labelers across decentralized relays.

## 3. Primary Links

- ActivityPub vs. AT Protocol: Understanding the Protocols (Updated Nov 2026): https://fediview.com/articles/activitypub-vs-atproto-understanding-protocols/
