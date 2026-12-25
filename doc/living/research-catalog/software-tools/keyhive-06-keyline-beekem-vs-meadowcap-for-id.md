---
slug: keyhive-06-keyline-beekem-vs-meadowcap-for-id
title: "Comparing Keyhive 0.6 (Keyline + BeeKEM + Subduction) vs. Willow Meadowcap for id E2EE Sync"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - automerge-30-subduction-sedimentree-and-keyhive-06-keyline-beekem-2026.md
  - willow-protocol-meadowcap-final-confidential-sync-lcmux-and-willow25-2026.md
---

# Comparing `Keyhive 0.6` (`Keyline` + `BeeKEM` + `Subduction`) vs. `Willow` `Meadowcap` for `id` E2EE Sync

- **Status**: `r2` (researched)
- **Lane**: Decentralization & Protocols (`decentralization-and-protocols`)
- **Last Verified**: `2026-12-25`
- **Tracking**: `Refs #20785`

## 1. Executive Summary & Epistemic Classification

For `id`'s local-first end-to-end encrypted (E2EE) collaboration layer, **`Keyhive 0.6`** (`Keyline` + `BeeKEM` + `keyhive_content` + `Subduction`) and **`Willow` `Meadowcap`** solve fundamentally different problems. **`Keyhive 0.6`** is a full-stack **CRDT authority + E2EE encryption + blind-relay sync** architecture: it provides offline-capable capability delegation and revocation (`Keyline`), decentralized group key rotation with **post-compromise security** (`BeeKEM`), causal encryption (`keyhive_content`), and CRDT author masking (`Automerge.maskAuthor`)—at the cost of **pre-alpha unaudited status** and deliberate sacrifice of forward secrecy so late-joining members can read full CRDT history ([Automerge Nov '26](https://automerge.org/blog/2026-november/)). **`Willow` `Meadowcap`** (`Final`, Nov 21, 2025) is a **finished, minimal capability specification** over a 3D `(subspace, path, timestamp)` deletion-first store, but it has **no built-in revocation** (relying on short-lived expiry or online co-signing/future-dated overwrites), treats read control as **replication-layer cooperation** rather than built-in E2EE, and its companion `Confidential Sync` spec is paused/outdated ([Willow `Meadowcap` Spec](https://willowprotocol.org/specs/meadowcap/), [Willow vs. Dither](https://dither.link/compare/willow/)). Aligning with Drew's November 23, 2026 D1 URI direction (`#13886`), `id` should **not** adopt Willow's deletion-first path hierarchy wholesale; instead, adopt **`Keyhive`'s cryptographic model** (capability graph + CGKA + causal encryption + blind relays) behind a versioned trait boundary while keeping `id`'s own typed-verb graph and non-renewal revocation semantics ([`developing-today/code#13886`](https://github.com/developing-today/code/issues/13886)).

| Epistemic Tier | Statements Grounded in This Review |
| :------------- | :--------------------------------- |
| **Verified Facts** | `Keyhive 0.6.0` (`@keyhive/keyhive 0.6.0`, `keyhive_core 0.10.0`, Nov 2026) ships `Keyline` (standalone `no_std`/Wasm async authority graph with late-bound delegations/revocations, 4 ordered levels `Relay < Read < Edit < Admin`, and explicit dueling-admin "both stand" rule), hardened `BeeKEM` CGKA (`eprint.iacr.org/2026/1434`, X25519 + ChaCha, keeping conflict cells without a central referee server), `keyhive_content` causal encryption (chunks carry direct causal ancestor keys; gives post-compromise security but deliberately **not** forward secrecy), `keyhive_codec` canonical encoding (dropping `bincode`/`serde`), removal of "World Public" (`#284`, replaced by App Reader + App Fetcher pattern), and Automerge `maskAuthor` (`#1581`/`#1595`) write-frontier hiding; `automerge-repo v3.0.0-alpha.1` on `Subduction`/`Sedimentree` is an active alpha, and Ink & Switch explicitly states Keyhive has **no independent security audit yet** ([Automerge Nov '26](https://automerge.org/blog/2026-november/)). `Willow` `Meadowcap` reached `Final` on Nov 21, 2025 with communal and owned namespaces over 3D `(subspace, path, timestamp)` `Area`s; Meadowcap has no built-in revocation (only expiry), read control is enforced at the replication layer, and `Confidential Sync` is paused/Proposal ([Willow `Meadowcap` Spec](https://willowprotocol.org/specs/meadowcap/), [Willow vs. Dither](https://dither.link/compare/willow/)). In `developing-today/code#13886` (Nov 23–25, 2026), all five D1 ID URI slices landed with a typed-verb graph model and non-renewal revocation posture rather than adopting `willow://` wholesale ([`developing-today/code#13886`](https://github.com/developing-today/code/issues/13886)). |
| **Vendor / Ecosystem Claims** | `BeeKEM` benchmarks (`eprint.iacr.org/2026/1434`, group sizes 8–512) report sender update latency `<1 ms` at 512 members (vs. `>100 ms` for WKHB) and recipient processing ~10× faster than both OpenMLS and WKHB, while transparently noting higher one-time join cost for new members joining large groups ([Automerge Nov '26](https://automerge.org/blog/2026-november/)). `Subduction` reports WebSocket, HTTP long-poll, and Iroh/QUIC transports with RIBLT membership reconciliation ([Automerge Nov '26](https://automerge.org/blog/2026-november/)). |
| **Speculation & Open Questions** | Exact GA timeline for `automerge-repo 3.0`, `keyhive_codec` wire freeze, and Keyhive's first independent cryptographic audit (likely 2027) remains unconfirmed. Whether `Subduction`'s `subduction_keyhive` crate (currently tracking `keyhive_core 0.7.0` as of Nov 2026) catches up to `0.10.0` before `id` needs production E2EE sync must be tracked before locking dependencies. |

## 2. Architecture, Cryptographic Mechanics & State Models

### 2.1 Side-by-Side Comparison Matrix

| Dimension | `Keyhive 0.6` (`Keyline` + `BeeKEM` + `Subduction`) | `Willow` `Meadowcap` (`Final`) + `Willow'25` |
| :-------- | :-------------------------------------------------- | :------------------------------------------- |
| **Data & Naming Model** | Causal CRDT op-graph (Automerge); docs, teams, and users are all groups of device keys | 3D `(subspace, path, timestamp)` keyspace with prefix-pruning deletion-first semantics |
| **Access Levels** | 4 totally ordered levels: `Relay` (fetch/store ciphertext) < `Read` (decrypt) < `Edit` (signed ops) < `Admin` (revoke/delegate) | Write capabilities (per 3D `Area`) and Read capabilities (replication-layer cooperation) |
| **Revocation Semantics** | **First-class offline revocation**: `Keyline` cuts delegation edge (late-bound; re-granting upstream relights branch), `BeeKEM` rotates group key to lock out future ops, `Automerge.maskAuthor` hides post-frontier edits ("whiteout") without deleting CRDT ops | **No native revocation**: relies on short-lived capability expiry, future-dated overwrites, or external online FROST co-signing servers |
| **Dueling Admins** | Explicit rule: cannot revoke own standing branch; concurrent mutual revocations **both stand** (recover below root by rotating role; keep root small) | Owned namespaces have a single fixed root key (no multi-admin duel, but single point of capture) |
| **Forward Secrecy vs. PCS** | **No forward secrecy** (causal ancestor keys travel inside envelopes so new members decrypt full CRDT history); **strong Post-Compromise Security (PCS)** via `BeeKEM` rotation | No built-in E2EE in core; external encryption cannot hide timestamps, namespace/subspace IDs, or Meadowcap signatures |
| **Blind Relay Sync** | **`Subduction` / `Sedimentree`**: hash-zero commit strata allow untrusted `Relay` servers to diff and forward encrypted chunks without decryption; ships Iroh/QUIC, WS, HTTP transports | Pairwise sync only (no built-in discovery/relay); `Confidential Sync` (PIO) is paused/Proposal; newer WTP transmits interest ranges naively |
| **Spec & Audit Maturity** | **Pre-alpha / Unaudited** (`@keyhive/keyhive 0.6.0`, `automerge-repo 3.0.0-alpha.1`, `keyhive_codec` stabilizing) | **`Meadowcap` `Final`** (Nov 21, 2025) & `willow25 v0.7.9`; `Confidential Sync` paused |

### 2.2 Why Keyhive Gives Up Forward Secrecy & Uses "Whiteout" Masking

Two non-obvious CRDT constraints explain why messaging protocols (Signal / IETF MLS) and deletion-first stores (Willow) diverge from Keyhive ([Automerge Nov '26](https://automerge.org/blog/2026-november/)):

1. **Causal History Completeness**: Unlike chat messages that stand alone, CRDT operations reference causal predecessors. A gap breaks document rendering, and newly invited collaborators need the full history. `keyhive_content` embeds direct parent keys inside each chunk's envelope so holding the current `BeeKEM` root key unlocks the historical DAG—trading away forward secrecy (since authorized members already observed past content) in exchange for **post-compromise security** upon key rotation.
2. **Hide, Don't Delete ("Whiteout")**: Deleting a revoked author's CRDT operations would corrupt downstream edits referencing them and prevent recovery if an upstream delegation is later restored. Instead, `Automerge.maskAuthor(doc, author, heads)` hides edits after a write frontier using existing indexes (without deleting ops or rewriting heads), and works even with partial write frontiers (`#1595`).

## 3. Trade-Offs, Failure Modes & Operational Pitfalls

1. **Pre-Audit Security Posture (`Keyhive`)**: Ink & Switch explicitly warns that neither `Keyline`, `BeeKEM`, nor `keyhive_codec` has undergone an independent cryptographic audit. Until audited and `automerge-repo 3.0` reaches GA, treat `Keyhive 0.6` as research/prototype-grade and pin exact versions (npm `latest` for `automerge-repo-keyhive` still points to an older alpha).
2. **Metadata Visibility on Relays**: Both Keyhive `Relay` nodes and Willow peers observe ciphertext sizes, timing, and group/membership graph shapes (and in Willow, timestamps and namespace/subspace IDs). Neither system provides network-level anonymity without an external mixnet/Tor layer.
3. **Subduction Crate Lag**: As of Nov 2026, `subduction_keyhive` tracked `keyhive_core v0.7.0` rather than `v0.10.0` (`Keyhive 0.6`), creating an integration gap if adopting both crates together immediately ([Automerge Nov '26](https://automerge.org/blog/2026-november/)).
4. **Willow Timestamp & Expiry Collision**: Because Willow resolves conflicts via author-claimed wall-clock timestamps, a buggy or malicious future-dated entry replicates and deletes non-buggy entries until that timestamp passes; mitigating this with a "+10 minute rejection" convention collides with moderation workflows that rely on future-dated overwrites ([Willow vs. Dither](https://dither.link/compare/willow/)).
5. **Key Loss & Client-Side Indexing Costs**: True E2EE eliminates server-side full-text search, server-side AI over plaintext, and admin password-reset overrides; recovery (multi-device groups, passkeys, social recovery) becomes a first-class product requirement.

## 4. Benchmarks, Performance & Cross-Platform Implications

- **Group Scaling (`BeeKEM` vs. OpenMLS)**: `BeeKEM` keeps sender updates `<1 ms` at 512 members (logarithmic $O(\log N)$ path encryption vs. $O(N)$ naive re-keying; e.g., 17 encryptions for 100,000 members) and merges concurrent offline updates via conflict cells that heal on subsequent updates—eliminating MLS's central delivery-service referee ([Automerge Nov '26](https://automerge.org/blog/2026-november/)).
- **Wasm & Android**: `keyhive_core`, `keyline`, and `beekem` are pure Rust (`keyline` is `no_std` + async for WebCrypto/hardware keys) compiled to Wasm via `wasm-bindgen` (`@keyhive/keyhive 0.6.0`), guaranteeing a single cryptographic core across native Rust (`id` desktop/Android UniFFI) and browsers. `willow-rs` / `willow25` likewise targets Rust + Wasm.

## 5. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id`**: Follow the landed D1 ID URI design (`#13886`)—do **not** import Willow's path-hierarchical deletion-first store or `willow://` wholesale. Instead, model `id`'s E2EE sync behind an internal `AuthAndCryptoSync` trait targeting **`Keyhive 0.6+` (`Keyline` + `BeeKEM` + `Subduction` over Iroh)** once `subduction_keyhive` aligns with `keyhive_core 0.10+` and `keyhive_codec` freezes, while adopting Keyhive's **"App Reader + App Fetcher"** pattern (never a global "World Public" key) for opt-in public documents.
- **Roc**: Model `Keyline`'s four ordered access levels (`Relay < Read < Edit < Admin`), `max-over-paths / min-along-path` attenuation, and `id`'s D1 dereference failure matrix (`pruned | grant_lapsed | never_existed | unauthorized`) as exhaustive Roc tag unions for deterministic property testing.
- **Launchpad**: Surface device-group membership (treating each user as a `Keyline` group of device keys so lost phones revoke as a single leaf) and Keyhive/Subduction sync health (`Relay` ciphertext-only status, pending conflict cells) in Launchpad's identity diagnostics panel.
- **Super**: Track `BeeKEM` join/update latency, `Sedimentree` stratum sync byte overhead, and `Automerge.maskAuthor` hydration cost in Super's CRDT benchmark suite as `automerge-repo 3.0` progresses from alpha to GA.
- **Fleet**: Deploy **`Subduction` / `Beelay`-style blind relays** over **Iroh/QUIC** on `fleet` edge nodes holding only **`Relay`** capabilities—giving `id` high availability and push-button relay migration without turning `fleet` into a plaintext custodian.

## 6. Primary Citations

- [Automerge Blog — This Month in Automerge: November '26 (`Keyhive 0.6`, `Keyline`, `BeeKEM` `eprint.iacr.org/2026/1434`, `keyhive_content`, `keyhive_codec`, `maskAuthor`, `automerge-repo 3.0.0-alpha.1`, `Subduction`)](https://automerge.org/blog/2026-november/)
- [Willow Protocol — `Meadowcap` Specification (`Final`, Nov 21, 2025)](https://willowprotocol.org/specs/meadowcap/)
- [Dither — Willow Architecture & Security Comparison (Revocation, Read Control, Timestamps, `Confidential Sync` Status)](https://dither.link/compare/willow/)
- [`developing-today/code` Issue #13886 — `design(id-apps): D1 — the ID URI scheme` (Nov 23–25, 2026)](https://github.com/developing-today/code/issues/13886)
