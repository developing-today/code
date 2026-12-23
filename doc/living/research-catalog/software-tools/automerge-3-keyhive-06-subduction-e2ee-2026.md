---
slug: automerge-3-keyhive-06-subduction-e2ee-2026
title: "Automerge 3.0, automerge-repo 3.0 (Subduction), and Keyhive 0.6: Local-First E2EE CRDTs in 2026"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - ../protocols-standards/keyhive-beekem-keyline-causal-e2ee.md
  - ../protocols-standards/willow-protocol-meadowcap-final-2025-2026.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# Automerge 3.0, `automerge-repo 3.0` (Subduction), and Keyhive 0.6: Local-First E2EE CRDTs in 2026

## Summary

By November 2026, Ink & Switch's local-first stack reached a major architectural inflection: **Automerge `3.0`** added non-destructive author moderation (`maskAuthor` / `revealAuthor`), **`automerge-repo 3.0`** (alpha) rebuilt its core on **Subduction / Sedimentree** (dropping its central scheduler for single-read parallel doc loading and fail-loud writes), and **Keyhive `0.6`** (`@keyhive/keyhive v0.6.0`, `keyhive_core v0.10.0`—renamed from Beehive) delivered **"Signal for documents"** with the **Keyline** authority graph, **BeeKEM** concurrent-offline group key agreement, causal encryption, and real-world folder sync via **Pushwork** (`pushwork@3.0.0-sk.0`).

## Architecture & Evolution

- **Automerge `3.0` Core (2025–2026)**:
  - **Author Masking**: `Automerge.maskAuthor(doc, author, heads)` hides all edits an author made after `heads` (reversible via `revealAuthor`), enabling local-first spam/abuse moderation without breaking CRDT hash chains or rewriting history.
- **`automerge-repo 3.0` on Subduction / Sedimentree (Alpha, Nov 2026)**:
  - **Simpler Core**: Removes the legacy central scheduler; each document owns its own state and `Repo` delegates storage/network transport to a **Sedimentree** backend (first implementation: **Subduction**).
  - **Performance & Durability**: 32-byte document IDs (backward-compatible with 16-byte URLs), single-storage-read parallel document loading, loose-commit writes with deferred compaction, `Repo.query()` observables, `DocHandle.hasHeads`, async `DocHandle.changeAt`, and fail-loud write errors instead of silent retries.
- **[Keyhive `0.6` (`keyhive_core v0.10.0`)](../protocols-standards/keyhive-beekem-keyline-causal-e2ee.md)**:
  - **E2EE Local-First Authority**: Sync servers only move opaque envelopes; users hold keys on their own devices, and permissions travel with the data via the **Keyline** authority graph + **BeeKEM** (resolving concurrent offline member removals/rotations that break naive shared-key schemes).
  - **Removal of `"World Public"` DoS Vector (`#284`)**: Replaced the special-cased `"World Public"` principal (which allowed anyone to scrape every public document from a sync server) with clean delegation: Owner -> App Reader (X25519 decryption key) -> App Fetcher (Ed25519 fetch/relay signing key).
  - **Pushwork (`pushwork@3.0.0-sk.0`)**: Syncs local directories over Automerge + Subduction + Keyhive ("Git without merge conflicts" with E2EE).

## Design Trade-Offs & Failure Modes

- **Pre-1.0 Ecosystem Churn**: `automerge-repo 3.0` (`v3.0.0-experimental.*`), `Keyhive 0.6`, and `Pushwork 3.0.0-sk.0` are experimental/alpha; canonical codec stabilization is in progress, so wire-format migrations should be expected before `1.0`.
- **Group Key Complexity at Org Scale**: Handling thousands of users with multiple offline devices concurrently rotating keys (BeeKEM + Keyline) adds non-trivial cryptographic state compared to server-mediated RBAC/ReBAC (SpiceDB), though it eliminates server trust.
- **Garbage Collection vs. History**: Loose commits + deferred compaction improve write latency, but long-lived collaborative documents still require compaction policies to bound storage growth.

## Cross-Platform, Wasm & Android Implications

- Both `automerge` and `keyhive_core` are Rust-core crates compiled to **WebAssembly** (`@automerge/automerge`, `@keyhive/keyhive`) for browsers/Node/Cloudflare Workers and usable natively on **Rust desktop/server/Android NDK** targets.

## Concrete Relevance to `developing-today/code`

- **Local-First Collaborative State for `id` & `launchpad`**: Automerge 3.0 + Keyhive 0.6 solves the hardest missing piece of local-first apps—offline-capable E2EE permissions where untrusted Cloudflare/relay servers only forward encrypted Sedimentree envelopes.
- **Directory/Config Sync**: Pushwork's Subduction + Keyhive pattern is directly relevant to conflict-free, encrypted multi-device workspace sync without forcing Git merge resolution on mobile/tablet devices.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Automerge `3.0` (`maskAuthor`/`revealAuthor`), `automerge-repo 3.0` alpha on Subduction/Sedimentree, Keyhive `0.6` (`@keyhive/keyhive v0.6.0`, `keyhive_core v0.10.0`, Keyline, BeeKEM, causal encryption, `#284` `"World Public"` removal), and `pushwork@3.0.0-sk.0` are documented in the official November 2026 Automerge engineering update.

## Primary Citations

- [This Month in Automerge: November '26 (Automerge 3, Subduction, Keyhive 0.6, Pushwork)](https://automerge.org/blog/2026-november/)
- [Ink & Switch Local-First Stack Reference (Oct 31, 2026)](https://github.com/anomalyco/deadbolt/blob/dev/docs/research/01-inkandswitch.md)
