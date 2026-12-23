---
slug: automerge-3-and-repo-3-alpha-nov-2026-subduction-sedimentree-keyhive-beekem-and-author-masking-2026
title: "Automerge 3 & automerge-repo v3.0-alpha (Nov 2026): 10x Memory Cut, Subduction/Sedimentree, Keyhive (BeeKEM CGKA + Keyline + Causal Encryption) & Author Masking"
category: protocols-and-sync
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - automerge-keyhive-beekem-and-subduction-evaluation-for-id.md
  - p2panda-modular-rust-p2p-stack-2026-iroh-endpoint-logsync-confidential-discovery-and-group-encryption-2026.md
---

# `Automerge 3` & `automerge-repo` `v3.0-alpha` (Nov 2026): `10x` Memory Cut, `Subduction`/`Sedimentree`, `Keyhive` (`BeeKEM` CGKA + `Keyline` + Causal Encryption) & Author Masking

## Summary

Building on **`Automerge 3.0`** (Jul 2025; `~10x` memory reduction) and **`Automerge Repo 2.0`** (May 2025), the **November 2026** Automerge ecosystem milestone delivered **`automerge-repo v3.0.0-alpha.1`** rebuilt on **`Subduction` / `Sedimentree`** sync backends, **per-author change masking** (`#1581`), and major **`Keyhive`** local-first access-control & encryption upgrades—splitting out the **`Keyline`** authority graph alongside **`BeeKEM`** Continuous Group Key Agreement (CGKA), **`keyhive_content`** causal encryption across Rust & JS, a canonical custom byte codec (dropping `bincode`/`serde`), and removing the legacy "World Public" user hack.

## Architecture & Evolution

- **`automerge-repo v3.0` on `Subduction` / `Sedimentree`**:
  - Instead of wiring network and storage adapters directly into `Repo`, `v3.0` delegates persistence and sync to a `Sedimentree` backend powered by **`Subduction`**, cleanly decoupling CRDT document logic from encrypted/chunked sync trees.
- **`Keyhive` Local-First AuthZ & E2EE (`@keyhive/keyhive 0.6.0`, `automerge-repo-keyhive v0.8.0-alpha.1`)**:
  - **`Keyline` + `BeeKEM` CGKA**: Concurrent group membership edits merge cleanly (`#252`, `#256`, `#305`, `#306`), every key op is verified against authorizing certificates, and newly invited members can decrypt immediately (`#262`).
  - **`keyhive_content` Causal Encryption**: Replaced hand-rolled encryption in `automerge-repo-keyhive` and exposed causal encryption to both Rust and JS clients.
  - **Canonical Encoding**: Replacing `bincode`/`serde` with a deterministic custom codec because Keyhive records are signed, hashed, synced, and persisted long-term.
- **Multi-Language Interop & Author Masking**:
  - Core Rust CRDT compiles to `wasm32` (with `/slim` manual Wasm init for Vite/bundlers), C/Swift/Kotlin, Python (`automerge-py` async `automerge.repo`), and a pure-Go V2 wire-compatible implementation (Probo) verified via differential fuzzing.
  - **`Pushwork`** (`pushwork@3.0.0-sk.0`) demonstrates conflict-free directory sync over `Subduction` + `Keyhive`.

## Design Trade-Offs & Failure Modes

- **Pre-1.0 `Subduction` / `Keyhive` Churn**: `automerge-repo v3.0.0-alpha.1` and `automerge-repo-keyhive v0.8.0-alpha.1` remain `alpha`/experimental—pin stable `Automerge 3.0` + `automerge-repo 2.x` for production while prototyping `Keyhive` behind a feature flag.
- **Canonical Wire Stability**: Never sign or content-address `bincode` output for long-lived P2P auth logs; `Keyhive`'s move to a canonical codec reinforces this rule for `id`.

## Cross-Platform, Wasm & Android Implications

- Single Rust core covers browser `wasm32` (`/slim` explicit Wasm loader), desktop native, iOS/Swift, and Android/Kotlin with identical V2 binary format and offline USB/email-attachment mergeability.

## Concrete Relevance to `developing-today/code`

- **`id` Local-First AuthZ & Sync**: Evaluate **[`Automerge 3` + `Keyhive` (`BeeKEM`/`Keyline`) + `Subduction` for `id`](automerge-keyhive-beekem-and-subduction-evaluation-for-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Automerge 3.0` (`~10x` memory reduction, Jul 2025), `automerge-repo v3.0.0-alpha.1` (`Subduction`/`Sedimentree`), author change masking (`#1581`), `Keyline` + `BeeKEM` CGKA hardening, `keyhive_content` causal encryption, dropping `bincode`/`serde` for a canonical codec, removing "World Public", `automerge-repo-keyhive v0.8.0-alpha.1`, `Pushwork 3.0.0-sk.0`, and pure-Go V2 interop are verified from `automerge.org/blog/2026-november/` and `github.com/automerge/automerge`.

## Primary Citations

- [Automerge Blog — This Month in Automerge: November '26 (`automerge-repo v3.0-alpha`, `Keyhive`, `BeeKEM`, `Subduction`)](https://automerge.org/blog/2026-november/)
- [GitHub — `automerge/automerge` (`Automerge 3` Rust Core & `wasm32` Bindings)](https://github.com/automerge/automerge)
- [Automerge Blog — Automerge Anywhere (`/slim` Manual Wasm Init & Multi-Language Bindings)](https://automerge.org/blog/automerge-anywhere/)
- [Automerge Docs — Design Principles (Network-Agnostic, Immutable State, C/Wasm Portability)](https://automerge.org/docs/hello/)
