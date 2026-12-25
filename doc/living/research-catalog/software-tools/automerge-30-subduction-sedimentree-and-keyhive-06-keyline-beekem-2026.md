---
slug: automerge-30-subduction-sedimentree-and-keyhive-06-keyline-beekem-2026
title: "Automerge 3.0, automerge-repo 3.0 (Subduction/Sedimentree) & Keyhive 0.6 (Keyline, BeeKEM, Causal Encryption, Nov 2026)"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - keyhive-06-keyline-beekem-vs-meadowcap-for-id.md
  - willow-protocol-meadowcap-final-confidential-sync-lcmux-and-willow25-2026.md
---

# `Automerge 3.0`, `automerge-repo 3.0` (`Subduction`/`Sedimentree`) & `Keyhive 0.6` (`Keyline`, `BeeKEM`, Causal Encryption, Nov 2026)

## Summary

By November 2026, the **Automerge** local-first stack underwent a generational overhaul: **`Automerge 3.0`** cut memory usage **>10x** (backwards-compatible) and added per-author change masking (`#1581`); **`automerge-repo 3.0.0-alpha.1`** rebuilt repo sync on **`Subduction`** / **`Sedimentree`** with `32-byte` doc IDs, single-read parallel loading, and explicit write-failure reporting; and **`Keyhive 0.6.0`** landed a modular authority graph (**`Keyline`**), hardened **`BeeKEM`** CGKA, **`keyhive_content`** causal encryption (Rust + JS), and a canonical custom binary codec replacing `bincode`/`serde`.

## Architecture & Evolution

- **`Automerge 3.0` Core**:
  - Reduces memory footprint by **>10x** while preserving wire/storage backwards compatibility.
  - Records per-change authors and supports **masking an author's changes** from a document view (`#1581`) without rewriting CRDT history.
- **`automerge-repo v3.0.0-alpha.1` (Nov 2026)**:
  - Replaces the old central scheduler with a **`Sedimentree`** backend powered by **`Subduction`**; each document owns its own state.
  - Supports `32-byte` doc IDs (keeping `16-byte` URL compatibility), single-storage-read parallel document loading, loose-commit storage with deferred compaction, observable `Repo.query()`, `DocHandle.hasHeads`, and `changeAt` returning a Promise of new heads.
- **`Keyhive 0.6.0` & `Beelay` E2EE Sync (Nov 2026)**:
  - **`Keyline`**: Standalone authority-graph crate split from `keyhive_core` (`#230`, `#288`).
  - **`BeeKEM` CGKA Hardening**: Concurrent membership changes merge cleanly (`#252`, `#256`, `#305`, `#306`), every key op checks authorizing certificates, newly invited members decrypt immediately (`#262`), and unverified secrets are rejected (`#263`, `#293`).
  - **`keyhive_content` & Canonical Codec**: Exposed causal encryption to Rust + JS (`#313`, `#317`), dropped `bincode`/`serde` for a long-term stable canonical codec (`#299`, `#310`, `#311`), removed the "World Public" well-known-member hack (`#284`), and shipped `automerge-repo-keyhive v0.8.0-alpha.1`.
  - Co-designed with **`Beelay`** so servers sync E2EE payloads without being able to decrypt them.

## Design Trade-Offs & Failure Modes

- **Alpha Maturity**: `automerge-repo 3.0` and `automerge-repo-keyhive 0.8.0-alpha.1` are active alphas (`next` npm tag); production adoption requires tracking breaking wire/codec milestones until stable `3.0` GA.
- **Explicit Failure Surfacing**: Unlike `v2` silent retries, `automerge-repo 3.0` stops and surfaces storage write failures immediately—requiring callers to handle persistence errors cleanly.

## Cross-Platform, Wasm & Android Implications

- Rust-core (`automerge`, `keyline`, `beekem`, `keyhive_content`) with JS/Wasm bindings (`@keyhive/keyhive 0.6.0`, `automerge-repo 3.0`) and Go bindings—directly usable across `id` native, Android, and browser clients.

## Concrete Relevance to `developing-today/code`

- **`id` E2EE & AuthZ**: Compare **[`Keyhive 0.6` (`Keyline` + `BeeKEM` + `Subduction`) vs. `Willow` `Meadowcap` for `id` E2EE sync](keyhive-06-keyline-beekem-vs-meadowcap-for-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Automerge 3.0` (>10x memory cut, backwards compatible), author masking (`#1581`), `automerge-repo v3.0.0-alpha.1` (`Subduction`/`Sedimentree`, `32-byte` doc IDs, single-read load, explicit write failures, loose commits), `Keyhive 0.6.0` (`Keyline`, `BeeKEM` concurrent merge hardening, `keyhive_content` causal encryption, dropping `bincode`/`serde` for canonical codec, removing "World Public" user, `automerge-repo-keyhive v0.8.0-alpha.1`), and `Beelay` E2EE co-design are verified from `automerge.org/blog/2026-november/` and `inkandswitch.com/project/keyhive/`.

## Primary Citations

- [Automerge Blog — This Month in Automerge: November '26 (`automerge-repo 3.0`, `Keyhive 0.6`, `Keyline`, `BeeKEM`)](https://automerge.org/blog/2026-november/)
- [Automerge Blog — `Automerge 3.0` (>10x Memory Reduction)](https://automerge.org/blog/)
- [Ink & Switch — `Keyhive` & `Beelay` E2EE Sync Protocol](https://www.inkandswitch.com/project/keyhive/)
