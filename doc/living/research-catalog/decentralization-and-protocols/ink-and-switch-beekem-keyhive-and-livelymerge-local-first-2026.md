# Ink & Switch Local-First 2026 Stack: Keyhive 0.6 (Keyline, BeeKEM), automerge-repo 3.0-alpha & Livelymerge

- **Slug**: `ink-and-switch-beekem-keyhive-and-livelymerge-local-first-2026`
- **Category**: Local-First CRDTs, Decentralized AuthZ & E2EE
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Keyhive 0.6 Relay Access & automerge-repo 3.0 for id Sync Starter](./keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter.md)
  - [Backstitch (Automerge for Godot), Subduction & Bijou64 (2026)](./backstitch-automerge-godot-collab-and-subduction-bijou64-2026.md)
  - [E2EE Local-First Group Key Rotation: CoValues vs. Keyhive Starter](./e2ee-local-first-group-key-rotation-covalues-vs-keyhive-starter.md)
  - [OpenMLS 0.9 vs. Keyhive & Vodozemac for id Group Encryption](./openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Late **2026** brought a major consolidation across Ink & Switch's local-first cryptography and sync stack ([This Month in Automerge: November '26](https://automerge.org/blog/2026-november/), [Ink & Switch Dispatches](https://www.inkandswitch.com/newsletter/)). **Keyhive `0.6`** landed a streamlined authority graph (**Keyline**), causal encryption, a canonical codec, **BeeKEM** CGKA hardening, and removal of the "World Public" DoS scraping vector. In parallel, **`automerge-repo 3.0-alpha`** rebuilt the repository core atop **Subduction** (removing the legacy scheduler, adopting 32-byte document IDs, and loading documents in a single parallel storage read), **`Pushwork`** (`pushwork@3.0.0-sk.0`) demonstrated Git-like conflict-free directory sync with Keyhive revocation and ciphertext-only **Relay** servers, and **`Livelymerge`** proved a synchronized live-programming heap inside Automerge after **64×** optimization gains ([Automerge Bluesky](https://bsky.app/profile/automerge.org), [This Month in Automerge: August '26](https://automerge.org/blog/2026-august/)).

## 2. Cryptographic & Sync Architecture

### 2.1 Keyhive `0.6` & BeeKEM CGKA

- **Offline Convergent Authorization**: Built on Ed25519 public keys and UCAN-inspired signed delegation graphs (`keyhive_core` in Rust + `keyhive_wasm` TypeScript bindings, Apache 2.0), Keyhive lets peers grant and revoke access completely offline; concurrent revocations converge without a central server ([OpenHaven Keyhive](https://openhaven.net/protocols/keyhive/), [Keyhive Lab Notes](https://www.inkandswitch.com/keyhive/notebook/)).
- **BeeKEM Concurrent TreeKEM**: Uses a concurrent variant of TreeKEM where rotating a group key encrypts along the path to the root (`O(log N)`—e.g., 3 encryptions for 8 members instead of 7). Keyhive explicitly **gives up forward secrecy** (document history must remain readable to current members) while preserving **post-compromise security** so revoking a peer locks them out of all future edits ([Automerge Nov '26](https://automerge.org/blog/2026-november/)).
- **November 2026 Hardening**: `Keyhive 0.6` introduced **Keyline** (streamlined authority graph), causal encryption, a canonical codec, BeeKEM error resilience (`#263`, `#293`: stays consistent on signing/secret failure and refuses unverified secrets), and **removed the special-cased "World Public" member (`#284`)** because anyone could impersonate World Public to scrape every public document from a sync server.
- **Ciphertext-Only Relay Role**: A sync server holds **Relay** access—proving it is authorized to store and serve encrypted bytes (blocking unauthenticated scrapers) without ever becoming a leaf in the BeeKEM tree, so it never receives content keys. Metadata (sizes, timing, group membership) remains visible to the relay.

### 2.2 `automerge-repo 3.0-alpha`, `Pushwork` & `Livelymerge`

- **`automerge-repo 3.0-alpha` (on Subduction)**: Eliminates the central scheduler so each document owns its state; adds `Repo.query()` observables, `DocHandle.hasHeads`, Promise-returning `DocHandle.changeAt`, 32-byte document IDs (preserving 16-byte URL compatibility), single-read parallel doc loading, loose-commit storage with background compaction, and loud write-failure reporting instead of silent retries ([Automerge Nov '26](https://automerge.org/blog/2026-november/)).
- **`Pushwork` (`3.0.0-sk.0`)**: Syncs local directories through Automerge + Keyhive (`pushwork keyhive access alice none`), defaulting sync servers to Relay-only ciphertext forwarding.
- **`Livelymerge` & `certflow`**: Alex Warth, Dan Ingalls, and Peter van Hardenberg placed a Smalltalk-like live programming environment's entire object/class/method heap inside an Automerge document and documented optimizations yielding a **64× speedup** ([Automerge Aug '26](https://automerge.org/blog/2026-august/), [Automerge Bluesky](https://bsky.app/profile/automerge.org)). In December 2026, Ink & Switch also published **certflow** interactive diagrams for reasoning about delegated capability graphs.

## 3. Trade-Offs, Failure Modes & Maturity Caveats

- **Pre-Alpha / Unaudited Crypto**: Keyhive remains pre-alpha with **no independent security audit yet**—do not deploy it for high-stakes production confidentiality without formal audit and threat-model sign-off ([OpenHaven Keyhive](https://openhaven.net/protocols/keyhive/)).
- **Relay Metadata Leakage**: While Relay access blocks content decryption and unauthenticated scraping, relays still observe ciphertext sizes, sync cadence, and group membership graphs.
- **No Built-In Identity Layer**: Keyhive deliberately stops at Ed25519 keys; applications must layer human-readable identity, device recovery, and key verification separately.

## 4. Cross-Platform, Wasm & Android Implications

- **Rust + Wasm Portability**: `keyhive_core` (native Rust for desktop/Android/iOS) and `keyhive_wasm` (TypeScript/browser) share one codebase with Automerge 3.x/Subduction, enabling identical offline capability checks across mobile, CLI, and browser clients.

## 5. Concrete Relevance to `developing-today/code` (`id` & Fleet)

- **Relay-Only Sync Servers for `id`**: Keyhive's **Relay** role (authorized to store/forward ciphertext, excluded from the BeeKEM leaf set) is a clean blueprint for `id` cloud/edge relays on Cloudflare/homelab—mitigating scraping DoS while keeping user documents E2EE.
- **Explicit Write Failures & Loose Commits**: Adopting `automerge-repo 3.0`'s loud failure reporting (no silent infinite retries) and loose-commit compaction avoids hidden local data loss in `id` offline sync.
- **Zero "World Public" Special Cases**: Avoid modeling public docs as a shared well-known keypair; separate public unencrypted reads from private Keyhive/MLS capability trees.

## 6. Verification & Epistemic Notes

- **Verified Facts**: Keyhive `0.6` (`Keyline`, causal encryption, canonical codec, BeeKEM `#263`/`#293`, World Public removal `#284`), `automerge-repo 3.0-alpha` Subduction rewrite, `pushwork@3.0.0-sk.0` Relay access, `Livelymerge` 64× optimization note, and Apache 2.0 / pre-alpha unaudited status are verified directly from `automerge.org`, `inkandswitch.com`, and `openhaven.net`.
