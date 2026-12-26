---
slug: keyhive-beekem-keyline-causal-e2ee
title: "Keyhive BeeKEM Group Key Agreement & Keyline Authority Graph for Offline CRDTs"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - ../software-tools/automerge-3-keyhive-06-subduction-e2ee-2026.md
  - beekem-causal-cgka-concurrent-revocation.md
  - iroh-blobs-gossip-docs-protocol-stack.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# Keyhive `BeeKEM` Group Key Agreement & `Keyline` Authority Graph for Offline CRDTs

## Executive Summary

**Keyhive `0.6`** (`@keyhive/keyhive v0.6.0` / `keyhive_core v0.10.0`) delivers local-first end-to-end encrypted authorization ("Signal for documents") by pairing **`BeeKEM`**—a partition-tolerant Continuous Group Key Agreement (CGKA) protocol—with **`Keyline`**, a cryptographically verifiable capability/authority graph, and **`keyhive_content`** causal encryption. Unlike IETF MLS (RFC 9420), which halts or forks irreversibly when disconnected peers commit concurrent membership changes without a centralized Delivery Service (DS), `BeeKEM` reconciles concurrent offline add/remove epochs deterministically upon reconnection, performing competitively with `OpenMLS` under good connectivity while trading extra cryptographic state during partitions.

**Recommendation for `id` & `Launchpad`**: Adopt Keyhive's **`Owner -> App Reader (X25519) -> App Fetcher (Ed25519)`** delegation pattern as the architectural blueprint for semi-public and share-by-link CRDT documents (eliminating `"World Public"` scraping DoS vectors), while keeping production deployment gated behind `keyhive_core` canonical-codec stabilization and an independent cryptographic audit.

---

## Architecture, Protocol Mechanics & State Model

### Key Question 1: `BeeKEM` vs. IETF MLS (RFC 9420) Under Offline Partitions

Standard IETF MLS (RFC 9420) relies on a logically centralized **Delivery Service (DS)** to impose a strict total order on group `Commit` messages. When two offline admins concurrently revoke different members or rotate keys in a local-first app, RFC 9420 cannot merge the two divergent epoch histories without rejecting one branch and forcing online re-commit.

`BeeKEM` generalizes TreeKEM into a **causally ordered DAG of key-tree operations**:

| Protocol Dimension                 | IETF MLS (`RFC 9420` / `OpenMLS`)                             | Keyhive `BeeKEM` (`keyhive_core v0.10.0`)                                                             |
| :--------------------------------- | :------------------------------------------------------------ | :---------------------------------------------------------------------------------------------------- |
| **Ordering Requirement**           | Strict linear epoch chain enforced by a Delivery Service (DS) | Partial / causal order (DAG); no centralized DS required                                              |
| **Concurrent Offline Revocations** | Divergent commits conflict; partition stalls group progress   | Deterministically merged into a conflict-free group key state upon sync                               |
| **Good-Connectivity Performance**  | `O(log N)` TreeKEM baseline                                   | Competitive with `OpenMLS` under good connectivity (Park et al., 2026)                                |
| **Partitioned-Mode Cost**          | Unavailable / blocked                                         | Retains multi-epoch / concurrent resolution state until partitions heal (higher memory & update cost) |
| **Content Binding**                | Application-layer framing                                     | Coupled with `keyhive_content` causal encryption & `Keyline` capability graph                         |
| **Cryptographic Primitives**       | Cipher-suite agile (including PQ drafts)                      | Classical X25519 + Ed25519 (no post-quantum hybrid yet; pre-alpha / un-audited)                       |

**How `BeeKEM` Reconciles Concurrent Offline Epochs**:

1. Each device applies membership operations (add, revoke, key update) as signed, content-addressed nodes in a causal DAG rather than waiting for a server sequence number.
2. When two partitions merge, `BeeKEM` computes a deterministic conflict-free resolution over the overlapping tree updates (blanking/resolving contested internal ratchet nodes so revoked members cannot derive future post-merge epoch keys) while preserving decryption access for authorized causal predecessors via `keyhive_content`.
3. Once connectivity restores and peers emit a fresh update after the merge, the tree compacts back toward logarithmic `O(log N)` efficiency and restores Post-Compromise Security (PCS).

### Key Question 2: App Reader / App Fetcher Delegation (`X25519` + `Ed25519` Split-Key Pattern)

In Keyhive `0.6` (`#284`), Ink & Switch **removed the special-cased `"World Public"` principal** because it created an unbounded relay scraping / DoS vector: any unauthenticated client could enumerate and download every public document from a blind sync server.

Keyhive replaced `"World Public"` with an explicit three-tier capability chain:

1. **`Owner` (Document / Group Admin)**: Holds root `Keyline` authority to delegate capabilities and rotate `BeeKEM` epochs.
2. **`App Reader` (`X25519` Decryption Key)**: A delegated read-only capability whose X25519 key decrypts causal document content. Sharing the `App Reader` key (e.g., embedded in a URL fragment `#k=...` that never hits HTTP logs) grants read-only access to the ciphertext without granting write authority or relay enumeration privileges.
3. **`App Fetcher` (`Ed25519` Fetch / Relay Signing Key)**: A separate signing key delegated to the application or relay-facing client to authenticate sync/fetch requests to untrusted relays (`Subduction` / `pushwork`), enabling rate-limiting, abuse revocation, and per-app quota enforcement at the relay layer **without** giving the relay the `X25519` decryption key.

**Evaluation for `id` & `Launchpad`**:

- **`id` Shareable Links**: Embedding `App Reader` (`X25519`) in the client-side link fragment while authenticating sync sessions with a revocable `App Fetcher` (`Ed25519`) lets `id` serve public/unlisted shared worlds and documents over untrusted Cloudflare/Fleet relays with zero server-side plaintext exposure and strict relay rate limiting.
- **`Launchpad` Public Previews / Docs**: Read-only build logs or collaborative RFCs can be fetched by `Launchpad` viewers via `App Fetcher` tokens while keeping `Owner` write authority strictly on developer devices.

---

## History, Evolution & Ecosystem Trajectory

- **Beehive → Keyhive `0.6` (`keyhive_core v0.10.0`, Nov 2026)**: Renamed from Beehive and matured alongside `Automerge 3.0` and `automerge-repo 3.0` (`Subduction`/`Sedimentree`). Keyhive `0.6` introduced the `Keyline` authority graph, `keyhive_content` causal encryption, a custom canonical binary codec (replacing `bincode`/`serde` to eliminate cross-platform signature drift), and the `#284` `"World Public"` removal.
- **Pushwork (`pushwork@3.0.0-sk.0`)**: Demonstrates real-world E2EE directory sync ("Git without merge conflicts") over `Automerge` + `Subduction` + `Keyhive`, where sync relays forward only opaque encrypted envelopes.

---

## Trade-Offs, Failure Modes & Operational Risks

| Dimension                    | Benefit                                                                             | Failure Mode / Risk                                                                                                                      |
| :--------------------------- | :---------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------- |
| **Offline-First Revocation** | Admins can revoke devices offline without waiting on a central server               | Prolonged partitions delay PCS convergence; revoked members retain access to data encrypted under pre-merge epochs they already received |
| **Relay Blindness**          | Untrusted Cloudflare/Fleet relays never see plaintext or `X25519` `App Reader` keys | Metadata (document IDs, sync frequency, payload sizes) remains visible to relays unless padded or proxied                                |
| **Pre-1.0 Codec Churn**      | Custom canonical codec fixes Rust/Wasm serialization determinism                    | Breaking wire-format changes remain expected before `1.0`; upstream explicitly advises pinning exact versions                            |
| **Org-Scale Authorization**  | Eliminates centralized RBAC/ReBAC server trust                                      | Thousands of concurrently rotating devices create substantially higher client CPU/memory overhead than server-side SpiceDB               |

---

## Cross-Platform, Wasm & Android Implications

- **`wasm32` (`@keyhive/keyhive v0.6.0`)**: Compiles from Rust `keyhive_core` to WebAssembly for browsers, Node, and Cloudflare Workers. Heavy `BeeKEM` tree merges should run inside a Dedicated Web Worker to avoid blocking 60 Hz UI threads.
- **Android (`arm64-v8a`) & Native Desktop**: Links directly into `id`'s Rust core without JS/Wasm overhead, ensuring identical canonical signatures across Linux, macOS, Android, and Web.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Papers & Engineering Updates)

- Keyhive `0.6` (`@keyhive/keyhive v0.6.0`, `keyhive_core v0.10.0`) ships `Keyline`, `BeeKEM`, `keyhive_content` causal encryption, and removes `"World Public"` (`#284`) in favor of `Owner -> App Reader (X25519) -> App Fetcher (Ed25519)` delegation; upstream advises pinning exact versions ([This Month in Automerge: Nov '26](https://automerge.org/blog/2026-november/)).
- The `BeeKEM` paper (Park et al., 2026) demonstrates that `BeeKEM` performs competitively with `OpenMLS` when connectivity is good and handles network partitions that take standard MLS offline, at an efficiency cost during partitions ([BeeKEM Paper — Sunoo Park](https://sunoopark.com/p/26/beekem.pdf)).

### Vendor Claims

- Automerge/Keyhive authors describe Keyhive `0.6` as delivering "Signal for documents" and `pushwork@3.0.0-sk.0` as E2EE "Git without merge conflicts" ([This Month in Automerge: Nov '26](https://automerge.org/blog/2026-november/)).

### Speculation & Open Engineering Questions

- **Post-Quantum Upgrade Path**: Adding ML-KEM hybrid encapsulation to `BeeKEM` ratchet nodes will increase key-package and commit sizes; exact mobile/Wasm overhead for a future PQ `BeeKEM` profile is not yet characterized.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Primary Consumer)**: Uses `Owner -> App Reader (X25519) -> App Fetcher (Ed25519)` to design unlisted/public shared workspaces without exposing plaintext to relays or opening scraping DoS vectors.
- **Launchpad**: Can serve read-only encrypted previews and RFC artifacts via scoped `App Fetcher` tokens while keeping write authority offline-capable on developer keys.
- **Fleet & Super**: Blind `Subduction`/`pushwork` relays on Fleet validate `App Fetcher` (`Ed25519`) rate limits without holding decryption keys; Super retains SpiceDB for centralized org-scale ReBAC where thousands of dynamic users exceed local-first CGKA ergonomics.
- **Roc**: Consumes decrypted workspace state from the `id` host rather than implementing CGKA directly.

---

## Bidirectional Cross-Links

- [Automerge 3.0, `automerge-repo 3.0` (Subduction), and Keyhive 0.6: Local-First E2EE CRDTs in 2026](../software-tools/automerge-3-keyhive-06-subduction-e2ee-2026.md)
- [BeeKEM Causal CGKA & Concurrent Revocation](beekem-causal-cgka-concurrent-revocation.md)
- [Iroh Blobs, Gossip & Docs Protocol Stack](iroh-blobs-gossip-docs-protocol-stack.md)
- [Security Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Primary Citations

- [Sunoo Park et al. — `BeeKEM`: Decentralized, Secure and Efficient Group Key Agreement (2026 PDF)](https://sunoopark.com/p/26/beekem.pdf)
- [This Month in Automerge: November '26 (`Keyhive 0.6`, `Keyline`, `BeeKEM`, `#284` App-Public Pattern, `Pushwork`)](https://automerge.org/blog/2026-november/)
