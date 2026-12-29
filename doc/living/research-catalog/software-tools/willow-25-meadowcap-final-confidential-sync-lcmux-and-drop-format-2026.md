---
slug: willow-25-meadowcap-final-confidential-sync-lcmux-and-drop-format-2026
title: "Willow'25 Protocol Stack: Meadowcap Final Spec, Drop Format Candidate, Confidential Sync (LCMUX + Verified Streaming) & 3D Range Sync"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - willow-25-meadowcap-and-drop-format-for-id-offline-sync.md
---

# `Willow'25` Protocol Stack: `Meadowcap` Final Spec, `Drop Format` Candidate, `Confidential Sync` (`LCMUX` + Verified Streaming) & 3D Range Sync

## Summary

The **`Willow` protocol family** (`willowprotocol.org`, `Willow'25` recommended parameter profile) solves two chronic weaknesses of classic append-only P2P logs—**unbounded storage growth** and **missing true deletion**—by organizing mutable entries in a 3D `(SubspaceId, Path, Timestamp)` space with **prefix-pruning deletion**, **3D range-based set reconciliation**, **`Meadowcap`** capability authorization (now **Final**, with conforming Rust `willow-rs` and TypeScript `meadowcap-js` implementations), **`Drop Format`** sneakernet bundles (**Candidate**), and **`Confidential Sync`** (MITM-resistant private interest overlap + Merkle-verified payload streaming + extracted **`LCMUX`** multiplexing).

## Architecture & Evolution

- **3D Data Model & True Deletion**:
  - Entries map `(SubspaceId, Path, Timestamp) -> (PayloadDigest, PayloadLength)` (payloads up to $2^{64}-1$ bytes).
  - **Prefix Pruning**: Writing a newer entry at a parent path overwrites and prunes older child entries and metadata down to a single tombstone, preventing infinite append-only bloat.
- **Specification Status (`Willow'25` Update, Oct 26, 2025+)**:
  - **`Meadowcap` — Final**: Fine-grained, delegatable read/write capabilities scoped to 3D `Area`s (subspace, path prefix, time range), implemented in Rust (`willow-rs`) and TypeScript (`meadowcap-js`).
  - **`Drop Format` — Candidate**: Compact offline/sneakernet bundle encoding (USB drives, QR/AirDrop, object storage), now supporting metadata-only entries without payloads.
  - **`Confidential Sync` (formerly `WGPS`) — Proposal (pending Rust impl)**: Private interest overlap detection (peers learn shared areas without leaking non-shared interests), 5 logical channels over extracted **`LCMUX`**, MITM-resistant relative capability encoding, resource budgets for constrained devices, and Merkle-tree verified partial payload streaming.

## Design Trade-Offs & Failure Modes

- **Spec vs. Implementation Maturity**: While `Meadowcap` is Final and `Drop Format` is Candidate, `Confidential Sync` was intentionally demoted back to Proposal after major MITM-hardening revisions until the Rust implementation catches up.
- **Timestamp-Based Conflict Resolution**: Prefix pruning and LWW tie-breaking (`Timestamp` -> `PayloadDigest` -> `payload_length`) require sane device clocks or hybrid timestamps for collaborative editing (whereas rich text still wants a CRDT like `Loro`/`Automerge` stored inside Willow payloads).

## Cross-Platform, Wasm & Android Implications

- Both Rust (`willow-rs`) and TypeScript (`willow-js` / `meadowcap-js`, browser + Deno) implementations exist, and explicit peer resource budgets make Willow friendly to low-RAM mobile/edge devices.

## Concrete Relevance to `developing-today/code`

- **`id` Sneakernet & Scoped Sync**: Evaluate **[`Willow'25` `Meadowcap` & `Drop Format` for `id` offline/sneakernet sync](willow-25-meadowcap-and-drop-format-for-id-offline-sync.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Willow'25` parameter profile, `Meadowcap` Final status + `willow-rs` / `meadowcap-js`, `Drop Format` Candidate status (including payload-less entries), `Confidential Sync` (5 logical channels, `LCMUX`, MITM hardening, verified payload streaming, Proposal status pending Rust impl), and 3D range-based set reconciliation + prefix pruning are verified from `willowprotocol.org/more/changes/`, `willowprotocol.org/specs/confidential-sync/`, and `jzhao.xyz/thoughts/Willow-Protocol`.

## Primary Citations

- [Willow Protocol — News, Improvements & `Willow'25` Spec Status (`Meadowcap` Final, `Drop Format` Candidate, `LCMUX`)](https://willowprotocol.org/more/changes/)
- [Willow Protocol — `Confidential Sync` Specification](https://willowprotocol.org/specs/confidential-sync/index.html)
- [Jacky Zhao — `Willow` Protocol Technical Walkthrough (3D Range Sync & Prefix Pruning)](https://jzhao.xyz/thoughts/Willow-Protocol)
