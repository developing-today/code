---
slug: meadowcap-capabilities-vs-keyhive-and-ucan-for-id
title: "Comparing Meadowcap (3D Area Capabilities) vs. Keyhive (BeeKEM CGKA) & UCAN for Offline AuthZ in id"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - willow-protocol-and-meadowcap-final-spec-nov-2025-to-oct-2026-communal-vs-owned-namespaces-and-3d-rbsr-2026.md
  - automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md
  - iroh-1-0-blobs-connection-pool-and-hash-acl-for-id.md
---

# Comparing `Meadowcap` (3D Area Capabilities) vs. `Keyhive` (`BeeKEM` CGKA) & `UCAN` for Offline AuthZ in `id`

## Executive Summary

Local-first applications like **`id`** cannot rely on a central online authorization server to validate every read or write. Three prominent offline-capable authorization designs compete in 2026: **`Meadowcap`** (Willow Protocol's Final spec for 3D `(subspace, path, timestamp)` area capabilities), **`Keyhive`** (Ink & Switch's local-first Group Management CRDT + **`BeeKEM`** Continuous Group Key Agreement for end-to-end encryption with Post-Compromise Security), and **`UCAN 1.0`** (DID-based self-certifying capability Delegation, Invocation, and best-effort `/ucan/revoke`). Auditing the Rust ecosystem confirms **`earthstar-project/willow-rs` is archived/discontinued**, with active Rust efforts centered on **`willow25`** and **`n0-computer/iroh-willow`**. For **`id`**, **Keyhive (`BeeKEM`)** is required wherever confidential E2EE documents demand real cryptographic revocation and PCS, while **UCAN 1.0** (or `Meadowcap` over `iroh-willow`) fits stateless RPC/edge capability attenuation where short TTLs suffice.

## Architecture, History & Evolution

1. **`Meadowcap` (Willow Protocol, Final Spec Nov 21, 2025)**:
   - Designed by the Willow team as a pure capability system tightly coupled to Willow's 3D data model: every entry lives in a `(subspace_id, path, timestamp)` coordinate space inside a namespace.
   - Unifies **Communal Namespaces** (each `UserPublicKey` owns its own subspace with zero root admin) and **Owned Namespaces** (a root `NamespacePublicKey` delegates attenuated read/write capabilities across narrower 3D sub-areas).
   - **Rust Crate Ecosystem Audit (Dec 2026)**: `earthstar-project/willow-rs` is marked discontinued/archived. Current Rust entry points are the **`willow25`** crate (documented at `willowprotocol.org/rust/`, implementing the Willow Data Model and Meadowcap with pre-configured cryptographic parameters) and **`n0-computer/iroh-willow`** (Apache-2.0/MIT minimal Rust implementation combining Willow, Meadowcap, and Confidential Sync over `iroh`).
2. **`Keyhive` + `BeeKEM` (Ink & Switch, 2025–2026)**:
   - Built specifically for local-first E2EE collaboration (and integrated into the Automerge 3 / Repo 3 ecosystem).
   - Combines three interdependent layers: (a) offline capability chains, (b) a **Group Management CRDT** enabling concurrent, coordination-free revocation, and (c) **`BeeKEM`** CGKA for symmetric key rotation with **Post-Compromise Security (PCS)** and causal predecessor access.
3. **`UCAN 1.0` (`ucan-wg/spec`, 2025–2026)**:
   - Evolves SPKI/SDSI for DID-addressed web, edge, and P2P systems through four modular specs: **Delegation** (required), **Invocation** (required), **Promise** (recommended), and **Revocation** (recommended).

## Mechanics, Protocols & State Models

### Capability Attenuation & Verification

- **`Meadowcap`**: A capability is a signed chain from either a subspace owner (communal) or namespace root (owned) where each delegation strictly narrows the 3D `Area` (`subspace`, `path` prefix, `time` range). Verification is purely syntactic and offline—no global state required.
- **`UCAN 1.0`**: Delegations bind `iss` -> `aud` over a `sub` (Subject DID), a `/`-delimited `cmd` hierarchy (e.g., `/crud/read`, `/msg/send`), a jq-inspired predicate policy (`pol` constraining invocation `args`), time bounds (`exp`/`nbf`), and a 12-byte `nonce` for unique CIDs. Validators enforce strict **Principal Alignment** (`aud` of proof == `iss` of child) back to `sub` at execution time.
- **`Keyhive`**: Peers authenticate sync messages with Ed25519 signatures and a replay-mitigation timestamp window (e.g., `5 minutes` for latency + clock skew). Sync proceeds in three phases: (1) synchronize the **Keyhive membership graph** so each peer knows what documents the other may access, (2) sync document collections, and (3) sync individual encrypted documents.

### Revocation & Confidentiality Semantics (The Decisive Fork)

- **Why Pure Capabilities (`Meadowcap` / `UCAN`) Cannot Enforce Cryptographic Revocation Alone**:
  - `Meadowcap` has **no built-in revocation mechanism**; once a read/write capability for a 3D area is issued, it remains valid until its `timestamp` upper bound expires.
  - `UCAN 1.0` explicitly notes that **UCANs do not offer confinement** (an offline principal cannot know every sub-delegation ever issued). `/ucan/revoke` acts as a last-resort tombstone that only takes effect when a validator learns of the revocation. Neither `Meadowcap` nor `UCAN` rotates document encryption keys when a member is removed.
- **How `Keyhive` (`BeeKEM`) Solves Revocation**:
  - Removing a member appends a revocation op to the Group Management CRDT and triggers a `BeeKEM` key-ratchet epoch so **future edits are encrypted under a new group key** the revoked peer cannot derive (PCS), even under concurrent offline revocations by multiple admins.

## Benchmarks, Performance & Sizing Trade-Offs

| Dimension                            | `Meadowcap` (Willow)                                    | `Keyhive` (`BeeKEM` CGKA)                                             | `UCAN 1.0`                                                  |
| ------------------------------------ | ------------------------------------------------------- | --------------------------------------------------------------------- | ----------------------------------------------------------- |
| **Authorization Model**              | Pure 3D Area capabilities (`subspace`, `path`, `time`)  | Capability chains + Group CRDT + `BeeKEM` E2EE                        | DID capabilities (`cmd` + predicate `pol`)                  |
| **Offline Verification**             | Stateless, `O(chain_depth)` signature checks            | Requires syncing Keyhive membership graph first                       | Stateless, `O(proof_chain)` signature + policy checks       |
| **Revocation Semantics**             | Time-bounded area expiry only (no mid-window revoke)    | Coordination-free concurrent revocation + PCS key rotation            | Best-effort `/ucan/revoke` tombstones (no confinement)      |
| **Built-In E2EE / PCS**              | No (transport/Confidential Sync separate)               | Yes (`BeeKEM` causal group keys + PCS)                                | No (authorization container only)                           |
| **Target Scale / Overhead**          | Tiny per-entry chains; coupled to Willow 3D store       | Designed for `10k+` docs, `1M+` readers, `1k+` writers, `100+` admins | Lightweight per-RPC/invocation headers; ideal for edge APIs |
| **Rust Ecosystem Status (Dec 2026)** | `willow-rs` archived; `willow25` & `iroh-willow` active | Active Rust implementation (`keyhive` / Automerge 3 stack)            | Multiple Rust crates (`ucan`, `rs-ucan`), spec v1.0 modular |

## Design Trade-Offs & Failure Modes

- **Clock Skew & Time-Bounded `Meadowcap` Expiry**: Relying on Willow `timestamp` bounds as a substitute for revocation breaks if an offline peer's clock drifts backward or if an attacker backdates entries within a previously granted window.
- **Keyhive Concurrent-Revocation Complexity**: Running `BeeKEM` CGKA introduces epoch state, key-tree synchronization before document sync, and replay-window clock assumptions (`~5 min` grace period)—unnecessary weight for public or ephemeral RPC calls where a short-lived `UCAN` suffices.
- **UCAN Policy & Nonce Pitfalls**: In `UCAN 1.0`, numeric policy comparisons coerce types (`1 == 1.0`), non-matching irrelevant conditions are ignored, and `sub` wildcards (`/` root command) grant extreme authority (including mutating DID keys and revoking UCANs)—requiring strict least-privilege attenuation.
- **Dependency Continuity Risk (`Meadowcap`)**: Because `earthstar-project/willow-rs` was archived, adopting `Meadowcap` in `id` requires tracking `willow25` or `n0-computer/iroh-willow` closely and isolating Willow types behind an internal trait boundary.

## Cross-Platform, Wasm & Android Implications

- **Wasm (Browser)**: Both `UCAN 1.0` and `Meadowcap` (`willow25`) compile cleanly to `wasm32-unknown-unknown` with small binary footprints because they depend primarily on Ed25519/CBOR/JSON verification. `Keyhive` (`BeeKEM`) adds cryptographic tree state and persistent group-log storage (IndexedDB/OPFS in Wasm, SQLite/`redb` on Android), increasing cold-start sync work on large group graphs.
- **Android (Mobile Offline & Battery)**: `Keyhive`'s 3-phase sync (membership graph -> doc collection -> docs) avoids wasting cellular bandwidth syncing encrypted blobs a peer can no longer decrypt, while `UCAN 1.0` tokens pair naturally with `Fleet` HTTP/QUIC edge gateways for short-lived relay/storage leases.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id`**: Use a **two-tier authorization architecture**:
  1. **`Keyhive` (`BeeKEM`)** for private, collaborative E2EE documents and workspaces where true cryptographic revocation and PCS are non-negotiable (paired with `iroh-blobs` `EventMask` hash gating).
  2. **`UCAN 1.0`** (with short `exp` + `/ucan/revoke`) for edge relay leases, Cloudflare Worker / `Fleet` API invocations, and stateless capability delegation—keeping `Meadowcap` (`iroh-willow`) as an optional experimental backend only if `id` adopts Willow's 3D RBSR data model.
- **`Fleet`**: Validate `UCAN 1.0` invocations at `Envoy Gateway` (Wasm/`ExtProc`) or Cloudflare Workers without central database round-trips on every request, honoring `/ucan/revoke` tombstones via fast Valkey/edge caches.
- **`Super`**: Issue tightly attenuated `UCAN 1.0` delegations (`cmd` + `pol` argument predicates + short `exp`) to autonomous subagents so every tool invocation is cryptographically scoped and auditable offline.
- **`Launchpad` & `Roc`**: Use `UCAN 1.0` delegations for scoped CI artifact uploads and private ROC Arcade build previews without distributing long-lived static API tokens.

## Epistemic Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `Meadowcap` reached Final spec status (November 21, 2025) supporting Communal and Owned namespaces over 3D `(subspace, path, timestamp)` areas (`willowprotocol.org/specs/meadowcap/`).
  - `earthstar-project/willow-rs` is archived/discontinued, while `willowprotocol.org/rust/` documents the `willow25` crate (Data Model + Meadowcap) and `n0-computer/iroh-willow` implements Willow + Meadowcap + Confidential Sync over `iroh`.
  - `Keyhive` combines a Group Management CRDT (coordination-free concurrent revocation) with `BeeKEM` CGKA (E2EE + PCS) and 3-phase Ed25519-authenticated sync using a replay timestamp window (e.g., 5 minutes) (Ink & Switch Keyhive Notebook).
  - `UCAN 1.0` defines Delegation (`iss`/`aud`/`sub`, `/`-delimited `cmd`, jq-inspired `pol`, 12-byte `nonce`), Invocation, Promise, and `/ucan/revoke`, and explicitly states UCANs do not offer confinement (`ucan-wg/spec`, `ucan-wg/delegation`).
- **Vendor / Project Claims**:
  - Ink & Switch states Keyhive is designed to run efficiently across at least tens of thousands of documents, millions of readers, thousands of writers, and hundreds of admins/superusers (Keyhive Notebook design target).
- **Speculation / Design Recommendations**:
  - Pairing `Keyhive` (for E2EE collaborative documents) with `UCAN 1.0` (for stateless `Fleet`/`Super` RPC capabilities) is an architectural recommendation for `id`; real-world Wasm bundle size and Android cold-start sync latency for `Keyhive` vs. `willow25` should be benchmarked on representative `id` workspaces before committing.

## Related Catalog Entries

- [`Willow Protocol` & `Meadowcap` Final Spec (Nov 2025 – Oct 2026): Communal vs. Owned Capability Namespaces, `3D RBSR` & `earthstar-project` Archival](willow-protocol-and-meadowcap-final-spec-nov-2025-to-oct-2026-communal-vs-owned-namespaces-and-3d-rbsr-2026.md)
- [Automerge 3.6, Repo 3.0 GA, Keyhive, Subduction & `Iroh 1.0` (Dec 2026)](automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [Designing an `Iroh 1.0` `ConnectionPool` & `EventMask` Hash-ACL Blob Server for `id`](iroh-1-0-blobs-connection-pool-and-hash-acl-for-id.md)

## Primary Citations

- [Willow Protocol — `Meadowcap` Final Specification](https://willowprotocol.org/specs/meadowcap/)
- [Willow Protocol — Rust Implementations (`willow25` Crate)](https://willowprotocol.org/rust/)
- [GitHub — `n0-computer/iroh-willow` (Willow, Meadowcap & Confidential Sync over `iroh`)](https://github.com/n0-computer/iroh-willow)
- [Ink & Switch — _Keyhive: Local-First Access Control & `BeeKEM` Notebook_](https://www.inkandswitch.com/keyhive/notebook/)
- [GitHub — `ucan-wg/spec` (UCAN High-Level Specification)](https://github.com/ucan-wg/spec)
- [GitHub — `ucan-wg/delegation` (UCAN Delegation & Policy Language)](https://github.com/ucan-wg/delegation)
- [p2panda — _Access Control in Decentralised Systems_ (Jul 28, 2025)](https://p2panda.org/2025/07/28/access-control.html)
