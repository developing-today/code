---
slug: at-protocol-mst-did-plc-sync-11-pds-2026
title: "AT Protocol (Sync 1.1, 2025–2026): Signed Merkle Search Trees (MST), did:plc 72-Hour Recovery & Self-Hosted PDS"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - atproto-self-hosted-pds-credible-exit-car.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# AT Protocol (`Sync 1.1`, 2025–2026): Signed Merkle Search Trees (MST), `did:plc` 72-Hour Recovery & Self-Hosted PDS

## Summary

Documented in IETF drafts (`draft-newbold-at-architecture`, `draft-holmgren-at-repository`, Sep 2025) and deployed at global scale through 2026, the **AT Protocol (`atproto`)** decouples social identity, storage, and indexing across **DIDs (`did:plc`/`did:web`)**, per-account signed **Merkle Search Tree (MST)** repositories exportable as **`.car`** files, lightweight **[Personal Data Servers (PDS)](atproto-self-hosted-pds-credible-exit-car.md)**, stateless **`Sync 1.1` Relays**, and independent **AppViews**.

## Architecture & Evolution

- **Identity (`did:plc` vs. `did:web`)**:
  - `did:plc` derives a permanent DID from the hash of a signed genesis op, backed by a hash-chained operation log at `plc.directory` controlled by **1 to 5 priority-ordered `k256`/`p256` rotation keys**—featuring a **72-hour recovery window** where a higher-priority key (lower index) can nullify ops signed by a compromised or rogue lower-priority host key.
  - `did:web` ties identity to HTTPS/DNS with no recovery path if the domain is lost.
- **Per-Account Signed MST Repositories**:
  - Every account owns one lexicon-namespaced key-value repository stored as a content-addressed **Merkle Search Tree (MST)** keyed by Timestamp Identifiers (`TID`), with a signed commit root and compact inclusion/non-inclusion proofs.
  - Exporting an entire account is a single verifiable **`.car` (Content Addressable Archive)** file; large media live outside the MST as CID-referenced blobs.
- **PDS, `Sync 1.1` Relays & AppViews**:
  - **PDS**: Holds repos, blobs, and signing keys; lightweight enough for a Raspberry Pi because timeline computation and global indexing live in **AppViews**.
  - **Relays (`Sync 1.1`)**: Merge PDS WebSocket streams (`#commit`, `#sync`, `#identity`, `#account`) into one network firehose; since **`Sync 1.1`**, relays no longer need archival storage (shifting cost from storage to bandwidth).

## Design Trade-Offs & Failure Modes

- **Public-by-Design Data**: All ATProto repository records (posts, profiles, likes, follows, blocks) and `did:plc` operation logs are public by design; Bluesky DMs are not E2EE. Private workspaces require an orthogonal E2EE layer.
- **Relay Economic Consolidation**: Even though anyone _can_ run a relay, bandwidth costs and unclear operational incentives cause practical consolidation around a small number of full-network relays.

## Cross-Platform, Wasm & Android Implications

- Pure HTTPS/XRPC + WebSocket CBOR/CAR framing makes MST verification and PDS clients straightforward in Rust, TypeScript, Wasm, and Android.

## Concrete Relevance to `developing-today/code`

- **Portable Signed User Repos (`id`, `launchpad`)**: ATProto's **signed MST + `.car` export + priority-ordered rotation keys with a 72-hour recovery override** is a battle-tested reference pattern for giving `id` users verifiable "credible exit" without trusting a single host forever.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: IETF `draft-newbold-at-architecture-00` (`2025-09-14`), MST + TID + `.car` repo structure, `did:plc` 1–5 priority `k256`/`p256` rotation keys and 72-hour recovery/tombstone window, `Sync 1.1` non-archival relays, and public-by-design repo semantics are verified from IETF drafts and Oct 2026 spec audits.

## Primary Citations

- [IETF — `draft-newbold-at-architecture-00`: Authenticated Transfer Architecture Overview (Sep 14, 2025)](https://www.ietf.org/archive/id/draft-newbold-at-architecture-00.html)
- [Safeguard.sh — AT Protocol Explained: Self-Hosting a Bluesky PDS (Oct 24, 2026)](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)
- [Jeff Bailey — What Is the AT Protocol? A Developer's Mental Model (Updated Sep 24, 2026)](https://jeffbailey.us/blog/2026/05/25/what-is-atproto/)
