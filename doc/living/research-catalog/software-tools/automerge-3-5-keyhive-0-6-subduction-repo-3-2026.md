---
slug: automerge-3-5-keyhive-0-6-subduction-repo-3-2026
title: "Automerge 3.5 (Hexane v1), Keyhive 0.6 (Keyline & BeeKEM) & automerge-repo 3.0 on Subduction (Jul–Nov 2026)"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - automerge-subduction-cloudflare-durable-objects-id.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# `Automerge 3.5` (`Hexane v1`), `Keyhive 0.6` (`Keyline` & `BeeKEM`) & `automerge-repo 3.0` on `Subduction` (Jul–Nov 2026)

## Summary

Between July and November 2026, the **Automerge** ecosystem shipped its biggest architectural leap since 3.0: **`Hexane v1`** (2–9x faster columnar engine), **author attribution & author-masking**, **`Keyhive 0.6`** (`Keyline` authority graph, hardened `BeeKEM` CGKA, causal encryption, canonical custom codec), and **`automerge-repo 3.0` Alpha** rebuilt atop **`Subduction` / `Sedimentree`** with `iroh 1.0`, `axum`/`hyper`, `redb`, and Cloudflare Durable Objects momentum.

## Architecture & Evolution

- **`Automerge 3.5` (JS) / `0.12` (Rust) & `Hexane v1`**:
  - `Hexane v1` delivers **2–9x speedups** across columnar workloads with its types sealed behind Automerge's public API (`0.11.0`); `get_marks` now reads from a mark index (**9.05 ms -> 1.6 µs** at the end of a 100k-char run).
  - Changes now record **authors** (distinct from per-session actor IDs) and support **masking an author's changes** from local document views (`#1581`), paving the way for signed provenance/revocation. A **Document Anonymizer** strips content while preserving structure for bug reports.
- **`Keyhive 0.6` (`@keyhive/keyhive 0.6.0` / `keyhive_core 0.10.0`, Nov 2026)**:
  - Split authority into **`Keyline`**, hardened **`BeeKEM`** concurrent TreeKEM group key agreement (clean concurrent membership merges, certificate checks on every key op, refusal to record unverified secrets, immediate decrypt for newly invited members), moved content encryption to **`keyhive_content`**, dropped `bincode`/`serde` for a **canonical custom codec**, removed the `"World Public"` user hack, and published a formal threat model.
- **`Subduction` & `automerge-repo 3.0` Alpha (Nov 2026)**:
  - Replaces the old scheduler with per-document state ownership, 32-byte doc IDs, single-read parallel loading, explicit write failure reporting (no silent retries), and **upstream-only subscription propagation** (`#298`) so hub servers stop fanning out subscriptions to every client.
  - Adds **`subduction_hyper`** (with an `axum` extractor), **`iroh 1.0`** P2P transport, **`redb`** server storage (solving ext4 inode exhaustion), and early **Cloudflare Durable Objects** sync adapters.

## Design Trade-Offs & Failure Modes

- **Convergence != Application Correctness**: As the `Livelymerge` lab notes emphasize (Aug 2026), CRDTs guarantee deterministic convergence, not domain-level semantic invariants.
- **Alpha & Browser P2P Gaps**: `automerge-repo 3.0` and `automerge-repo-keyhive` are still in alpha (`next` npm tag), and Automerge notes `iroh 1.0` works great on desktop/mobile while browser support remains limited.

## Cross-Platform, Wasm & Android Implications

- Rust core compiles to native (desktop/Android/iOS) and Wasm (where large list insertions now apply in bounded chunks to avoid JS `Maximum call stack size exceeded`).

## Concrete Relevance to `developing-today/code`

- **Local-First Sync & E2EE (`id`, `super`, Cloudflare)**: Evaluate **[`Subduction` + `Keyhive 0.6` on Cloudflare Durable Objects and `iroh 1.0`](automerge-subduction-cloudflare-durable-objects-id.md)** for encrypted multi-device workspaces.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Automerge 3.5.0`/`0.12.0`, `Hexane v1` (2–9x speedup), `get_marks` `9.05 ms -> 1.6 µs`, authors & `#1581` masking, `Keyhive 0.6` (`Keyline`, `BeeKEM` hardening, `keyhive_content`, canonical codec dropping `bincode`/`serde`, `"World Public"` removal, threat model), `automerge-repo 3.0-alpha.1` on `Subduction`/`Sedimentree`, `subduction_hyper`/`axum`, `redb` backend, `iroh 1.0` transport, and Cloudflare Durable Objects work are verified from `automerge.org/blog/2026-{july,august,september,november}/`.

## Primary Citations

- [Automerge Blog — This Month in Automerge: November '26 (`Keyhive 0.6`, `Keyline`, `automerge-repo 3.0` Alpha)](https://automerge.org/blog/2026-november/)
- [Automerge Blog — This Month in Automerge: September '26 (`Automerge 3.5`, Authors, `get_marks`, `subduction_hyper`)](https://automerge.org/blog/2026-september/)
- [Automerge Blog — This Month in Automerge: July '26 (`Hexane v1`, `redb`, `iroh 1.0`, Cloudflare Durable Objects)](https://automerge.org/blog/2026-july/)
