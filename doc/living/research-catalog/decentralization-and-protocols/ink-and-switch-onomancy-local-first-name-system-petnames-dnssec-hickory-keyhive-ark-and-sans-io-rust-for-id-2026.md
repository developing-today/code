# Ink & Switch `Onomancy` (`onomancy_automerge` 0.3.0, `@inkandswitch/onomancy` 0.1.0): Local-First Name System Uniting Ed25519 Doc Anchors, Petnames, and DNSSEC Over Keyhive/Automerge & Hickory for `id` (2026)

- **Slug**: `ink-and-switch-onomancy-local-first-name-system-petnames-dnssec-hickory-keyhive-ark-and-sans-io-rust-for-id-2026`
- **Category**: Local-First Naming, Petnames, DNSSEC Verification, CRDT Identity & Sans-IO Rust/Wasm
- **Lane**: `decentralization-and-protocols` (Lane 2, batch `b140`)
- **Status**: `r1` (researched)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-06-28`
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Automerge Docs — Onomancy (Name System) API Guide](https://automerge.org/docs/keyhive/onomancy-guide/)
  - [`inkandswitch/onomancy` (GitHub)](https://github.com/inkandswitch/onomancy)
  - [`onomancy_automerge` v0.3.0 (crates.io)](https://crates.io/crates/onomancy_automerge) (Sep 2, 2026; MSRV `1.91.0`, `1.6K` SLoC)
  - [`onomancy_core::anchor::doc` (docs.rs)](https://docs.rs/onomancy_core/latest/onomancy_core/anchor/doc/index.html)
  - [`inkandswitch/onomancy-react` (GitHub)](https://github.com/inkandswitch/onomancy-react)
  - [Automerge Repo Keyhive (ARK) API Guide](https://automerge.org/docs/keyhive/ark-api-guide/)

## 1. Executive Summary

**Onomancy** ([`inkandswitch/onomancy`](https://github.com/inkandswitch/onomancy)) is Ink & Switch's experimental, sans-IO **local-first name system** written in Rust and compiled to WebAssembly (`@inkandswitch/onomancy` `0.1.0`, `onomancy_automerge` `0.3.0`). It addresses one of the hardest unsolved UX and security problems in local-first and P2P software—how humans name, verify, and share cryptographic identities and documents without surrendering sovereignty to a centralized username registry—by unifying **three name forms** into a single self-certifying resolution target: an Automerge document whose ID is an **Ed25519 verifying key** (via Keyhive / Automerge Repo Keyhive, ARK).

For `developing-today/code` (especially **`id`**'s local-first identity, delegation, and petname/directory UX), Onomancy offers a concrete, cleanly factored reference architecture: a pure sans-IO Rust protocol core, strict separation between **user-signed petnames/decisions** (stored in CRDTs) and **verifiable external provenance** (stored strictly in a local binding cache, never in the user's signed petname doc), live in-browser DNSSEC chain verification via Hickory DNS, and honest UI trust badges that compute verification strictly from the cache rather than label spelling.

## 2. Three Unified Name Forms & Resolution Model

Every Onomancy name resolves to an Automerge document whose ID is an **Ed25519 verifying key** (a self-certifying Keyhive document ID) ([`inkandswitch/onomancy`](https://github.com/inkandswitch/onomancy), [`onomancy_core::anchor::doc`](https://docs.rs/onomancy_core/latest/onomancy_core/anchor/doc/index.html)):

| Name Form              | Syntax Example                                            | Trust Root                            | Key Property                                                                                                                              |
| :--------------------- | :-------------------------------------------------------- | :------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------- |
| **Doc Anchor**         | `automerge:<bs58check-doc-id>`                            | Self-certifying Ed25519 verifying key | Adopts `automerge-repo`'s `bs58check` 4-byte checksum so transcription typos fail loudly instead of silently naming a different valid key |
| **Local Petname**      | `~/bob/pics`                                              | User's own root Automerge document    | Walks namestore edges (`path -> automerge:<id>`) starting from the local user's private root doc                                          |
| **DNSSEC-Rooted Name** | `TXT _onomancy.<host>` (`n=serial g=generation p=doc-id`) | IANA root KSK via DNSSEC chain        | Verifies DNS-to-document binding in-browser without trusting a centralized API server                                                     |

## 3. Crate Architecture & Sans-IO Separation

Onomancy splits pure protocol state machines from substrate/transport adapters (`onomancy_automerge` `v0.3.0` is `1.6K` SLoC, `36.7 KiB`, MSRV `1.91.0`) ([`crates.io/crates/onomancy_automerge`](https://crates.io/crates/onomancy_automerge), [`inkandswitch/onomancy`](https://github.com/inkandswitch/onomancy)):

- **`onomancy_core` & `onomancy_protocol`**: Pure parsing (`DocAnchor`, `Head`, `ParseDocAnchorError`), name-resolution walk, and `verifier_state::store` (the binding cache). Zero I/O; replication and persistence belong strictly to the host substrate.
- **`onomancy_automerge` (`v0.3.0`)**: Sans-IO adapter over Automerge documents. Every reader answers from locally held documents; if `Replicas::replica` returns `None`, the walk returns **`UnsyncedTarget`**—treating missing replicas as a first-class designed outcome under network partition rather than an exception.
- **`onomancy_keyhive`**: Delegation-chain replay behind `AuthorityVerifier`.
- **`onomancy_hickory`**: Stub DNS transport courier driving DNSSEC chain building.
- **`onomancy_publish`**: Publishing ceremonies (`bind`, `refresh`, `rotate`, `migrate`) emitting self-verified `Plan`s.
- **`onomancy_wasm` & `@inkandswitch/onomancy-react`**: Pre-alpha browser/React bindings (`AccountView`, `AccessEditor`, `DirectoryProvider`, `DnsNameBadge`). Notably, `@inkandswitch/onomancy-react` enforces **WASM singleton isolation** via `createKeyhiveRuntime(ark)` and a build check (`scripts/check-isolation.mjs`) that fails the build if the compiled output imports anything other than React—preventing a duplicate WASM module instance of ARK/Keyhive.

### Critical Data-Boundary Rule: What Lives in Automerge vs. the Binding Cache

`onomancy_automerge` enforces a sharp cryptographic boundary between user state and external proofs ([`onomancy_automerge`](https://crates.io/crates/onomancy_automerge), [Onomancy API Guide](https://automerge.org/docs/keyhive/onomancy-guide/)):

- **Stored in Automerge documents (top-level keys)**:
  - **Namestore edges** (`foo -> automerge:<id>`): path segments walked during resolution (in the user's root doc, these are petnames).
  - **`.well-known/onomancy/certificates`**: certificates binding DNS hostnames to this document (inline or one hop away).
  - **`.well-known/onomancy/decisions`**: user decisions (acceptances, resets, claims), private to the user and replicated across their own devices (concurrent decisions surface as ordinary multi-value conflicts resolved by the derivation's receipts rule).
- **Stored ONLY in the local binding cache (`onomancy_protocol::verifier_state::store`)**:
  - Verifiable protocol records—certificates, DNSSEC chains, TXT records, statements—are kept outside Automerge and referenced from decision entries only by **opaque content hash**.
  - **Why**: Verified DNS bindings and introduction provenance must **never** be written into the user's petname store, because the petname document is signed by the user, and writing `"example.com is key K"` under your own signature is an attestation you have no basis to make.

## 4. Security Rules, Failure Modes & Open Gates

1. **Honest UI Trust Badges (Anti-Spoofing)**: A verified badge must always be computed strictly from the binding cache, never inferred from a label's spelling. As the [Onomancy API Guide](https://automerge.org/docs/keyhive/onomancy-guide/) warns: _"One QR scan can plant `~/wellsfargo.com`, and the only honest thing an interface can say about that label is what the cache knows."_
2. **ARK `repo.create` vs. `repo.create2` Footgun**: Under `@automerge/automerge-repo-keyhive` (ARK), calling `repo.create` silently produces an unprotected document whose ID is **not** an Ed25519 verifying key and therefore cannot act as an Onomancy doc anchor; callers must use `repo.create2` so ARK's `idFactory` mints a Keyhive document ID.
3. **Current Verification & Integration Gates (`design/keyhive-coordination.md`)**:
   - **Public, world-readable documents under ARK**: Still open; blocks strangers from resolving through a namestore.
   - **Pure bytes-in delegation verification API**: Still open; blocks in-browser authority verification without instantiating a throwaway Keyhive instance.
   - **`Signed<Delegation>` encoding stability**: Required so certificates and statements still verify in 10 years.
   - **Verification tier today**: `trusted-substrate` checks nothing and `carriage-verified` proves only that a delegation graph roots at the anchor; full verification awaits upstream signed operations / verified ingest in Keyhive/Automerge.
   - **Identity key-loss caveat in ARK**: Clearing ARK's local storage destroys the Ed25519 key pair, and ARK currently has no built-in key backup or recovery mechanism ([ARK API Guide](https://automerge.org/docs/keyhive/ark-api-guide/)).

## 5. Concrete Relevance to `developing-today/code` (`id`, `launchpad` & `fleet`)

1. **Petname vs. Binding-Cache Split for `id` Identity UX**: `id` should adopt Onomancy's strict separation between **user-authored petnames/decisions** (synced across a user's own devices) and **externally verified provenance** (DNSSEC/Pkarr/UCAN proofs cached locally and referenced by content hash). Never let a user's petname string masquerade as a verified domain badge in `id` UI.
2. **Sans-IO `UnsyncedTarget` Partition Modeling**: Returning `UnsyncedTarget` as a normal resolution state (rather than blocking on network I/O inside the resolver) fits `id`'s local-first offline-by-default architecture and makes unit/property testing trivial.
3. **WASM Single-Instance Isolation Pattern (`launchpad` / `id` web)**: `onomancy-react`'s `createKeyhiveRuntime(ark)` injection + build-time `check-isolation` script is a directly reusable safeguard for our Rust-to-Wasm UI packages so shared React components never accidentally bundle a second WASM runtime instance.
4. **Do Not Adopt `@inkandswitch/onomancy` `0.1.0` in Production Yet**: Wire formats, interfaces, and the four `keyhive-coordination.md` gates (public docs, bytes-in delegation verify, `Signed<Delegation>` stability, signed ingest) are explicitly alpha/pre-alpha; track Onomancy as a design blueprint alongside **Pkarr** and **UCAN** until those four gates close.

## 6. Verification & Epistemic Notes

- **Verified Primary Facts**: Experimental status (`@inkandswitch/onomancy` `0.1.0`, `onomancy_automerge` `0.3.0`, MSRV `1.91.0`, `1.6K` SLoC, `36.7 KiB`), three name forms (`automerge:` bs58check doc anchor, `~/...` petname, DNSSEC `TXT _onomancy.<host>`), crate split (`onomancy_core`, `onomancy_protocol`, `onomancy_automerge`, `onomancy_keyhive`, `onomancy_hickory`, `onomancy_publish`, `onomancy_wasm`, `onomancy-react`), `.well-known/onomancy/certificates` & `decisions` vs. `verifier_state::store` split, `UnsyncedTarget`, `repo.create2` pitfall, `~/wellsfargo.com` badge warning, `scripts/check-isolation.mjs`, and the four `design/keyhive-coordination.md` blockers are verified directly from [Automerge Docs](https://automerge.org/docs/keyhive/onomancy-guide/), [`inkandswitch/onomancy`](https://github.com/inkandswitch/onomancy), [`crates.io`](https://crates.io/crates/onomancy_automerge), [`docs.rs`](https://docs.rs/onomancy_core/latest/onomancy_core/anchor/doc/index.html), and [`inkandswitch/onomancy-react`](https://github.com/inkandswitch/onomancy-react).

## 7. Related Catalog Entries

- [Automerge 3.6, Repo 3.0 GA, Keyhive Padme Zeroization, Keyline & Subduction (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [Keyhive 0.6: Keyline Causal Encryption, Canonical Codec, App-Public Pattern & BeeKEM Benchmarks](./keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md)
- [Hickory DNS 0.26.0–0.26.4 (Dec 2026): DoQ, DoH3, RFC 9539 & DNSSEC Hardening](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)
- [Iroh Pkarr Mainline DHT Node & Content Discovery Privacy and PQ Limits](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md)
- [UCAN 1.0 Delegation & Invocation vs. Meadowcap and NATS JWT](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)
- [Pubky Homeserver 0.2.0 & SDK: Pkarr Mainline DHT & Credible Exit vs. Iroh/Willow](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md)

## 8. Follow-Up Research Queue

1. **`p2panda` `Dash Router` (Sep 2026) — Delay-Tolerant Store-and-Forward & Shared-Cache Sync**: Evaluate `p2panda`'s sneakernet/USB, LoRa, unicast, and broadcast sync APIs and external event-stream delivery strategy for offline `id` sync.
2. **`iroh, the NSA and PQC` (Dec 3, 2026) & `iroh 1.6.0`–`1.7.0` Identity PQC Roadmap**: Audit how n0's Dec 2026 post-quantum TLS + identity plan interacts with Ed25519 self-certifying node/document IDs (`iroh` + Keyhive/Onomancy).
3. **Onomancy `keyhive-coordination.md` Gate Closure**: Re-evaluate once public ARK documents, pure bytes-in delegation verification, and signed ingest land upstream.
