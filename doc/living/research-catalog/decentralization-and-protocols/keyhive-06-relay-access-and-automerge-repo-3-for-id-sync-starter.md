# Keyhive 0.6 Relay Access & automerge-repo 3.0 for id Sync

- **Slug**: `keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter`
- **Category**: Local-First Sync & E2EE Authorization
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2`
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Related Items**:
  - [Ink & Switch Local-First 2026 Stack: Keyhive 0.6, automerge-repo 3.0-alpha & Livelymerge](./ink-and-switch-beekem-keyhive-and-livelymerge-local-first-2026.md)
  - [Automerge 3.6, Repo 3.0 GA, Keyhive PADME Zeroization, Keyline & Subduction (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
  - [Automerge Mask-Author, Repo 3.0 Subduction, Sedimentree & Go/Py Interop (2026)](./automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026.md)
  - [Automerge 3.0, Subduction, Sedimentree & Keyhive 0.6 Keyline/BeeKEM (2026)](../software-tools/automerge-30-subduction-sedimentree-and-keyhive-06-keyline-beekem-2026.md)
  - [Automerge Subduction on Cloudflare Durable Objects for `id`](../software-tools/automerge-subduction-cloudflare-durable-objects-id.md)
- **Tracking**: `Refs #20785`

## Executive Summary & Epistemic Classification

Adopting **Keyhive** (`0.6` architecture introducing `Keyline`, `BeeKEM` CGKA hardening, `keyhive_content` causal encryption, canonical encoding, and `Relay`-only access—continuing through `@keyhive/keyhive v0.11.0` in December 2026) alongside **`automerge-repo 3.0`** (rebuilt on **`Subduction`** and **`Sedimentree`**) gives `id` a clean architectural blueprint for **trust-minimized cloud relays**: edge servers prove authorization to store and serve encrypted document strata without ever becoming leaves in the `BeeKEM` decryption tree. However, Ink & Switch explicitly marks the Keyhive integration as **alpha pending an external red-team / cryptographic audit**, making an audit gate mandatory before storing sensitive production user data under Keyhive keys.

### Separation of Verified Facts, Vendor/Author Claims, and Speculation

- **Verified Facts (Primary Docs, Design Glossary & Release Notes)**:
  - `Keyhive 0.6` (November 2026) split the authority graph into its own `no_std`, Wasm-compatible, async-interface crate (`Keyline`), moved content encryption into `keyhive_content` (exposing causal encryption to Rust and JS), introduced a custom canonical codec dropping `bincode`/`serde` for stable long-term hashed/signed bytes, and removed the legacy `"World Public"` user hack ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/); [Keyhive Design Glossary](https://github.com/inkandswitch/keyhive/blob/main/design/glossary.md)).
  - Keyhive defines four hierarchical access levels: `relay` (store and forward ciphertext without read access), `read`, `edit`, and `admin`, where `Relay` peers are **never** leaves in the `BeeKEM` X25519 binary key tree and therefore never receive the root group secret ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/); [ARK API Guide](https://automerge.org/docs/keyhive/ark-api-guide/)).
  - `automerge-repo 3.0` shipped in December 2026 rebuilt on `Subduction` (formerly `Beelay`) and `Sedimentree`, deprecating the standalone `automerge-repo-keyhive` repository in favor of `KeyhiveBackend` wrapping `SubductionBackend` ([This Month in Automerge: Dec 2026](https://automerge.org/blog/2026-december/); [Automerge Concepts](https://automerge.org/docs/reference/concepts/)).
  - Ink & Switch explicitly warns in December 2026 that Keyhive integration remains alpha, its API may change, and a **red-team audit is scheduled for next year (2027)** ("use at your own risk at this stage") ([This Month in Automerge: Dec 2026](https://automerge.org/blog/2026-december/)).
  - Ink & Switch published **Certflow Diagrams** (Keyhive Lab Note #7) and **Rain Diagrams** (Lab Note #8, extending certflow with time/ordering) plus the `inkandswitch/rain` Rust/Wasm/CLI/mdBook toolchain for parsing and rendering delegation and revocation flows ([inkandswitch/rain GitHub](https://github.com/inkandswitch/rain); [This Month in Automerge: Dec 2026](https://automerge.org/blog/2026-december/)).
- **Vendor / Author Claims**:
  - Keyhive design notes target efficient scaling across tens of thousands of documents, millions of readers, thousands of writers, and hundreds of admins, with logarithmic `BeeKEM` key rotation (`17` encryptions for `100,000` members vs. linear fanout) ([Keyhive Notebook 01](https://www.inkandswitch.com/keyhive/notebook/01/); [This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/)).
  - Published keys (December 2026) encode to `801 bytes` and cost a single group key leaf per shared document regardless of how many principals hold the link ([This Month in Automerge: Dec 2026](https://automerge.org/blog/2026-december/)).
- **Speculation / Unverified Local Projections**:
  - Exact memory, latency, and Wasm binary-size overhead of running `KeyhiveBackend` + `SubductionBackend` inside `id`'s Cloudflare Durable Objects / `iroh` hybrid transport has not yet been measured end-to-end.
  - Whether `Keyhive`'s 2027 red-team audit will require wire-breaking changes to the canonical codec or `Keyline` revocation semantics is unknown; `id` must assume migrations will be required before GA.

## Architecture, History & Evolution

1. **From Document-ID-as-Capability to Convergent Capabilities (`Keyline`)**: Early `Automerge` apps relied on unguessable document URLs—if a URL leaked, the document became world-writable with no way to revoke a collaborator. Ink & Switch designed **Keyhive** around _convergent capabilities_ (`concap`): a state-based CRDT certificate set (`Keyline`) that works offline and under network partitions without a central authorization server ([Keyhive Notebook 01](https://www.inkandswitch.com/keyhive/notebook/01/); [Keyhive Design Glossary](https://github.com/inkandswitch/keyhive/blob/main/design/glossary.md)).
2. **Concurrent Group Key Agreement (`BeeKEM`) & Causal Encryption**: Standard MLS/TreeKEM assumes a total-order delivery service. `BeeKEM` adapts TreeKEM's binary X25519 tree into an op-based CRDT (`CgkaBatch` applied in causal order) so concurrent offline additions, rotations, and revocations merge deterministically without a central sequencer, while `keyhive_content` implements Cryptree-like causal key derivation so a key to a chunk unlocks its causal predecessors ([Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/); [This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/)).
3. **`Beelay` -> `Subduction` + `Sedimentree` in `automerge-repo 3.0`**: Instead of plugging raw network/storage adapters directly into `Repo` (v2), `automerge-repo 3.0` delegates persistence and sync to a `SedimentreeBackend` (`SubductionBackend`). `Sedimentree` slices the commit graph deterministically wherever commit hashes end in trailing zero bits (forming larger strata for older history and smaller chunks for recent tips). Each chunk is compressed and encrypted independently, enabling `Subduction` relays to reconcile diffs using only metadata hashes ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/); [Automerge Storage Docs](https://automerge.org/docs/reference/under-the-hood/storage/)).

## Core Mechanics, Protocols & State Models

### Relay-Only Cloud Sync Model

In `Subduction` + `Keyhive`, a cloud relay is explicitly granted `Power.relay()` (not `read`, `edit`, or `admin`):

1. **Authorization Without Decryption**: The relay enforces `SubductionPolicy`: it checks Ed25519-signed requests (with timestamp validity windows, e.g., 5-minute skew tolerance, to mitigate replay attacks), requires at least `relay` access to fetch a document's ciphertext blobs, and requires `edit` access to push new commits—preventing unauthenticated scraping or storage abuse ([Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/); [ARK API Guide](https://automerge.org/docs/keyhive/ark-api-guide/)).
2. **Zero Plaintext Exposure**: Because the relay is excluded from the `BeeKEM` leaf set, it never derives path secrets or the root group secret. It stores and reconciles `Sedimentree` loose commits and compacted fragments purely by content hashes.
3. **Explicit Metadata Leakage Boundary**: Ink & Switch is explicit that a `Relay` still observes **metadata**: blob sizes, sync timing, peer identifiers, and group membership graph structure ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/)).
4. **Reconciliation Invariant (`G4`)**: A replica reconciles its held documents' `BeeKEM` trees (`Keyhive::insert_and_reconcile`) only after its own certificate writes, citing the authorizing certificate behind each add/remove; certificates received from peers do not unilaterally trigger local key-tree mutations ([Keyhive Design Glossary](https://github.com/inkandswitch/keyhive/blob/main/design/glossary.md)).

### Documenting `id` Delegation Rules with `certflow` & `rain` Diagrams

Keyhive Lab Notes #7 (`certflow`, snapshot view) and #8 (`rain`, time-ordered sequence view) provide a plain-text notation and analyzer (`inkandswitch/rain`) that catches subtle delegation bugs—such as delegating without authority, claiming higher power than held, or revoking outside an issuer's `admin reach`—as static warnings ([inkandswitch/rain GitHub](https://github.com/inkandswitch/rain)).

For `id`, every space-level permission topology (e.g., `Space -> Admin -> DeviceGroup -> Member -> Relay`, plus Published-Key invite links) can be checked into `doc/` as `.certflow` / `.rain` specs and rendered to SVG or interactive `<rain-diagram>` previews so engineers can trace revocation fallout before writing Rust policy code.

## Benchmarks, Scaling & Architecture Comparison

| Capability               | Legacy `automerge-repo 2.x`                     | `automerge-repo 3.0` (`Subduction` Only)           | `automerge-repo 3.0` + `Keyhive 0.6+` (`KeyhiveBackend`)          |
| :----------------------- | :---------------------------------------------- | :------------------------------------------------- | :---------------------------------------------------------------- |
| **Document ID Format**   | 16-byte IDs                                     | 32-byte IDs (16-byte legacy URLs accepted)         | 32-byte IDs bound to Keyhive document identity                    |
| **Relay Server Memory**  | Often hydrates docs in RAM to run sync protocol | Low RAM: reconciles `Sedimentree` hashes/fragments | Low RAM: reconciles encrypted `Sedimentree` hashes only           |
| **Access Control**       | Unguessable URL (all-or-nothing, non-revocable) | Custom app/transport auth                          | `Keyline` CRDT (`relay` / `read` / `edit` / `admin`) + revocation |
| **Encryption**           | Transport TLS only (server sees plaintext)      | Transport TLS only (server sees plaintext)         | E2EE via `BeeKEM` CGKA + `keyhive_content` causal keys            |
| **Key Rotation Cost**    | N/A                                             | N/A                                                | `O(log N)` path updates (`17` encryptions for `100k` members)     |
| **Production Readiness** | Mature (legacy)                                 | Released Dec 2026 (`v3.0`)                         | **Alpha** — external red-team audit pending (2027)                |

_Source grounding_: [This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/), [This Month in Automerge: Dec 2026](https://automerge.org/blog/2026-december/), [Automerge Concepts](https://automerge.org/docs/reference/concepts/).

## Trade-Offs, Failure Modes & Mitigations

1. **Pre-Audit Cryptographic Risk (Hard Audit Gate)**: Keyhive is explicitly unaudited and alpha (`API may change`, red-team audit scheduled for 2027) ([This Month in Automerge: Dec 2026](https://automerge.org/blog/2026-december/)). **Mitigation**: Gate Keyhive behind an explicit opt-in experimental feature flag in `id` for non-sensitive test spaces only; do not protect sensitive user data with Keyhive until the first external cryptographic audit report is published and all critical/high findings are remediated.
2. **Lack of Full-Document Forward Secrecy**: `BeeKEM` provides forward secrecy for future epochs in isolation, but Keyhive as a whole does **not** provide forward secrecy for past document history because new/existing readers need causal keys to decrypt the full document ([Keyhive Notebook](https://www.inkandswitch.com/keyhive/notebook/)). **Mitigation**: Document this clearly in `id`'s threat model and combine with periodic epoch rotation when high-sensitivity spaces require forward secrecy.
3. **Metadata Visibility on Edge Relays**: `Relay` access hides content bytes, not traffic patterns, blob sizes, or group membership graphs. **Mitigation**: Pad sensitive payloads (tracking Keyhive's PADME/padding work) and allow self-hosted homelab relays (`Launchpad`/`Fleet`) so users who care about metadata never touch third-party relays.
4. **Revocation vs. Concurrent Offline Edits**: Under partitions, a revoked member can still generate edits offline before learning of revocation; third-party revocations only break routes within the revoker's `admin reach` ([Keyhive Design Glossary](https://github.com/inkandswitch/keyhive/blob/main/design/glossary.md)). **Mitigation**: Model every `id` team/device-group revocation scenario in `.rain` diagrams first and verify expected `rain-fallout` behavior in tests.
5. **No Sub-Delegation Restriction by Design**: Keyhive intentionally never forbids sub-delegation (arguing it drives users to share raw keys) ([Keyhive Design Glossary](https://github.com/inkandswitch/keyhive/blob/main/design/glossary.md)). **Mitigation**: Enforce Principle of Least Authority (`PoLA`) by granting `read` or `relay` rather than `edit`/`admin` by default.

## Cross-Platform, Wasm & Android Implications

- **`no_std` + Wasm + Async Signers**: `Keyline` is `no_std` and compiles to Wasm with an async interface, enabling browser clients to keep signing keys inside non-extractable **WebCrypto** keys or hardware tokens while persisting state in IndexedDB (`IndexedDBStorageAdapter`) ([This Month in Automerge: Nov 2026](https://automerge.org/blog/2026-november/); [This Month in Automerge: Dec 2026](https://automerge.org/blog/2026-december/)).
- **Android / Native Mobile**: On Android, `Keyhive` and `Subduction` Rust crates compile natively for `aarch64-linux-android` and can back the async signer trait with Android Keystore hardware-backed keys, while per-device keys sit behind a user proxy group (`Alice -> {Phone, Laptop}`) so documents never need to track individual device rotations directly ([Keyhive Notebook 01](https://www.inkandswitch.com/keyhive/notebook/01/)).

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id`**: Directly resolves `id`'s core sync tension—allowing always-on cloud/edge relays (e.g., Cloudflare Durable Objects or self-hosted `Subduction` servers) to cache and serve encrypted `Sedimentree` fragments with `Relay` access while preventing public scraping and keeping plaintext strictly on user devices. Using `.certflow`/`.rain` diagrams standardizes `id`'s device-proxy, team-group, and invite-link delegation specs ahead of the 2027 audit gate.
- **`Launchpad`**: `Launchpad` can deploy a single-tenant or community `Subduction` relay container with `SubductionPolicy` enforcement, offering low-RAM encrypted sync for self-hosters without requiring the server operator to hold decryption keys.
- **`Super`**: `Super` workspaces shared across human collaborators and AI agents can grant agents scoped `read` or `edit` certificates (and revoke them cleanly via `Keyline` + `BeeKEM` rotation) rather than sharing static bearer tokens.
- **`Roc`**: Multiplayer save-state sync, shared arcade high-score ledgers, and collaborative game-asset repos can use `Published Keys` (`801 bytes`) for read-only public sharing and `Relay`-authorized edge caches for fast mobile/web asset sync.
- **`Fleet`**: `Fleet` homelab nodes can run private `Subduction` relays backed by local storage alongside `iroh` P2P peers, giving zero-cloud-egress local-first replication with cryptographic access enforcement.

## Primary Citations

- [Automerge Blog — This Month in Automerge: November '26 (Keyhive 0.6, Keyline, BeeKEM, Relay Access, automerge-repo 3.0-alpha)](https://automerge.org/blog/2026-november/)
- [Automerge Blog — This Month in Automerge: December '26 (Automerge Repo 3.0, KeyhiveBackend, Published Keys, 2027 Audit Notice)](https://automerge.org/blog/2026-december/)
- [GitHub — `inkandswitch/keyhive` Design Glossary (`Keyline`, `BeeKEM`, `Subduction`, `Relay`)](https://github.com/inkandswitch/keyhive/blob/main/design/glossary.md)
- [Ink & Switch — Keyhive Project Overview](https://www.inkandswitch.com/project/keyhive/)
- [Ink & Switch — Keyhive Lab Notebook (BeeKEM, Syncing & Replay Mitigation)](https://www.inkandswitch.com/keyhive/notebook/)
- [Ink & Switch — Keyhive Notebook 01: Convergent Capabilities & Transitive Groups](https://www.inkandswitch.com/keyhive/notebook/01/)
- [Automerge Docs — Automerge Repo Keyhive (ARK) API Guide](https://automerge.org/docs/keyhive/ark-api-guide/)
- [Automerge Docs — Core Concepts (`automerge-repo` V3 & `Subduction`)](https://automerge.org/docs/reference/concepts/)
- [Automerge Docs — Under the Hood: Storage (`Sedimentree` Commits & Fragments)](https://automerge.org/docs/reference/under-the-hood/storage/)
- [GitHub — `inkandswitch/rain` (`certflow` & `rain` Diagram Parser and Renderer)](https://github.com/inkandswitch/rain)
