# DASL (`DRISL`, `STAR`, `DaslCid`), `atproto-attestation` (`$sig` Context-Bound CIDs), `LtHash`, and Atmosphere Groups (`org.atgrp`) for `id` (2026)

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`lane2-b081`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `id` (canonical content-addressed serialization, context-bound record attestations, offline-verifiable Rust crates), `fleet` (group/space AuthZ boundaries), and cross-platform Wasm/Android protocol libraries
- **Related catalog notes**:
  - [UCAN `1.0` Delegation and Invocation (2025–2026): DAG-CBOR, Varsig, Policy Attenuation, and Offline Capabilities](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
  - [BLAKE3 `1.8.0`–`1.8.9` and BAO-Tree (2025–2026): Hazmat API, Wasm SIMD, Supply Chain, and AVX-512 Hardening](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
  - [Willow Protocol and Meadowcap Final (2026): 3D RBSR, LCMUX, Drop Format, and Willow25](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
  - [p2panda `0.8.3` (Dec 2026): Supervisor Actors, Unified Core RNG, UniFFI Gaps, and Reflection `v0.6` Pre-1.0 Gate](./p2panda-083-dec-2026-supervisor-actors-unified-core-rng-uniffi-gaps-and-reflection-v06-pre-10-gate-2026.md)
  - [BAO-Tree 16 KiB Outboard Bitfields and Willow25 Range Reconciliation (2026)](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)

## Executive Summary

A new layer of canonical content-addressing and record-attestation primitives matured across the AT Protocol / IPFS-adjacent Rust ecosystem in late 2026, documented in the **DASL** specification suite (`dasl.ing`, migrated from `github.com/darobin/dasl.ing` — archived Aug 12, 2026 — to Tangled at `tangled.org/dasl.ing/dasl.ing`) and implemented in Rust across **`atproto-crates`** (`atproto-crates.com`) and domain specifications like **HATS** (`hats.health`, Dec 2026):

1. **DASL (`DaslCid`, `DRISL`, `STAR`, `MASL`) — Narrow, Deterministic Content Addressing**: Strips legacy IPFS/IPLD complexity down to CIDv1-only with `SHA-256` (32-byte digest), `0x55` raw blobs or `0x71` DAG-CBOR, and **DRISL** (deterministic DAG-CBOR enforcing sorted map keys, shortest-form integers, and strict rejection of `NaN` / `Infinity`), plus **STAR** (STreaming ARchives, `dasl.ing` PR `#53`) for streaming archive transport ([`atproto-crates` Catalog](https://atproto-crates.com/crates.html); [`atproto-crates` Concepts](https://atproto-crates.com/concepts.html); [`darobin/dasl.ing`](https://github.com/darobin/dasl.ing); [Volker Mische / Tangled STAR PR `#53`](https://bsky.app/profile/vmx.cx)).
2. **`atproto-attestation` — CID-First Context-Bound Signatures Without Breaking Citations**: Separates repository-owner commit signatures from third-party record attestations. Before hashing and signing, a `$sig` metadata object carrying `$type`, the signing key, and the `repository` DID (plus optional context fields such as `space` URI and `uri`) is folded into the record's canonical encoding — preventing cross-repo, cross-space, and cross-rkey replay — while computing the **attested CID** *without* the `signatures` array so adding extra attestations never mutates the record's attested identifier ([`atproto-crates` Concepts](https://atproto-crates.com/concepts.html); [HATS Specification, Dec 20, 2026](https://hats.health/dev/)).
3. **I/O-Free Rust Crate Layering (`atproto-space`, `LtHash`, `org.atgrp`)**: `atproto-crates` strictly isolates pure cryptographic/state crates (`atproto-dasl`, `atproto-lexicon` with `default-features = false`, `atproto-space` using `LtHash`, droppable oplogs, `STAR`, and `SpaceCheckpoint`) from network I/O (`atproto-space-client`, `atproto-client`), while **Atmosphere Groups (`org.atgrp`)** layers group roles and memberships directly onto Spaces ([`atproto-crates` Catalog](https://atproto-crates.com/crates.html)).

## Architecture & Component Breakdown

| Layer / Crate | Verified Technical Specification | Engineering Trade-Off | Source |
| --- | --- | --- | --- |
| **`DaslCid` / `RawCid` (`atproto-dasl`)** | CIDv1 only; codec `0x55` (raw) or `0x71` (DAG-CBOR); SHA-256 32 B; lowercase base32 with leading `b`; inside DAG-CBOR encoded as tag `42` wrapping `0x00` identity multibase prefix + CID bytes | Narrow profile eliminates multihash/codec bloat and ambiguity; `RawCid` preserves lossy/legacy CIDv0 bytes when interoperating with external data | [`atproto-crates` Concepts](https://atproto-crates.com/concepts.html) |
| **`DRISL` (`atproto-dasl`)** | Deterministic DAG-CBOR: sorted keys, shortest-form integers, refuses `NaN` and `Infinity` (ATProto data model disallows floats; specs like HATS encode decimals as strings) | Guarantees bit-identical CIDs across languages/platforms; requires explicit string/integer discipline for fixed-point or decimal domains | [`atproto-crates` Catalog](https://atproto-crates.com/crates.html), [HATS](https://hats.health/dev/) |
| **`atproto-attestation` (`$sig`)** | CID-first workflow: adds `$sig` (`$type`, key, `repository`, plus optional `space`/`uri`), encodes canonically, hashes to attested CID, signs CID bytes; supports **Inline** (`signatures` open union) or **Remote** (proof record + `strongRef`) | Prevents cross-repo/cross-space replay and keeps attested CID stable as new signatures attach; remote proofs introduce two distinct CIDs (content vs. proof) that callers can easily confuse | [`atproto-crates` Concepts](https://atproto-crates.com/concepts.html), [HATS](https://hats.health/dev/) |
| **ECDSA Policy (`atproto-identity`)** | Default `SignaturePolicy::LowSOnly` (blocks ECDSA signature malleability) vs. `SignaturePolicy::AnyS` (for JWS compatibility); resolves `did:plc` and `did:web` only (refuses others by name, while still signing/verifying `did:key`) | Prevents malleable signature bypasses by default; strict DID-method allowlist prevents accidental resolver SSRF or unsupported-method fallback | [`atproto-crates` Concepts](https://atproto-crates.com/concepts.html), [`atproto-crates` Catalog](https://atproto-crates.com/crates.html) |
| **Spaces Sync & `STAR` (`atproto-space`)** | I/O-free crate: `LtHash` set-hash state + droppable oplog + `STAR` streaming archive + `SpaceCheckpoint`/`catch_up`; network half (`atproto-space-client`) sends `Atproto-Space-Credential` + `Atproto-Space-Audience` signed headers (`401 BadSpaceSignature`) | Decoupling I/O makes `atproto-space` trivial to embed in Wasm/Android/server sandboxes; `LtHash` + droppable oplog means space repos are **sets with no built-in history**, requiring explicit `prev` amendment chains (as in HATS) for audit trails | [`atproto-crates` Catalog](https://atproto-crates.com/crates.html), [HATS](https://hats.health/dev/) |

## Design Trade-Offs & Failure Modes

- **The "Dropped Zero" Tag-42 CID Bug**: Inside DAG-CBOR/DRISL, a CID is encoded as CBOR tag `42` wrapping a byte string prefixed with `0x00` (the identity multibase prefix, which is *not* part of the CID itself). Naive CBOR encoders that omit `0x00` silently produce non-interoperable CIDs across Rust, Go, and TypeScript validators ([`atproto-crates` Concepts](https://atproto-crates.com/concepts.html)).
- **History Loss in `LtHash` + Droppable Oplog Spaces**: Unlike Git or public ATProto MST commit logs, Space repos use **LtHash** (homomorphic set hashing) with a droppable oplog. Updating a record in place destroys prior state — so any audit-sensitive domain (healthcare, legal, or `id` verifiable notes) must model amendments as immutable new records (`rkey`) linked by `prev` (`URI + attested CID`) rather than in-place mutations ([HATS §5.2](https://hats.health/dev/)).
- **SHA-256 Lock-In vs. BLAKE3**: DASL/ATProto hardcodes SHA-256 (`DaslCid`) for ecosystem interoperability, whereas `id`'s Iroh/BAO-Tree/Willow stack uses **BLAKE3** (16 KiB outboard verified streaming). Bridging the two requires treating `DaslCid` strictly as a protocol-boundary representation rather than replacing BLAKE3 for large-blob streaming.

## Cross-Platform, Wasm & Android Implications

- **Zero-I/O Rust crates (`default-features = false`)**: `atproto-dasl`, `atproto-attestation`, `atproto-lexicon`, and `atproto-space` intentionally avoid HTTP clients, DNS resolvers, and async runtimes in their core crates — compiling cleanly to `wasm32-unknown-unknown` (Cloudflare Workers, browsers) and Android (`JNI`/`UniFFI`) with minimal binary size and deterministic verification.
- **Comparison with `p2panda`**: Alongside `p2panda`'s modular Rust crates (`p2panda-core`, `p2panda-net` over Iroh, `p2panda-spaces`, `p2panda-encryption`, `p2panda-auth`, dual MIT/Apache-2.0, pre-1.0), `atproto-crates` validates the exact same architectural lesson for `id`: keep wire/crypto/validation crates strictly sans-I/O and isolate networking into separate transport crates.

## Concrete Relevance to `developing-today/code` (`id`, `fleet`, Cloudflare)

1. **Adopt CID-First Context-Bound `$sig` Attestations for `id` Verifiable Records**: Whenever `id` needs third-party or multi-device attestations over content-addressed records (outside raw commit signatures), binding `repository`/`space`/`uri` into a transient `$sig` envelope and computing the attested CID *without* `signatures` prevents cross-context replay while allowing incremental co-signing without breaking downstream references.
2. **Enforce `DRISL` Discipline + `LowSOnly` Signatures at Every Canonical Hash Boundary**: Rejecting `NaN`/`Infinity`, requiring sorted keys and shortest-form integers, and defaulting ECDSA verification to `LowSOnly` eliminates entire classes of cross-language CID divergence and signature malleability bugs across Rust, TypeScript, and Wasm.
3. **Preserve Sans-I/O Crate Boundaries in `id` & `fleet`**: Mirror `atproto-space` / `atproto-lexicon` (`default-features = false`) so core verification, schema validation, and set-reconciliation crates compile identically for Cloudflare Workers Wasm, Android, and desktop without dragging in `reqwest` or `tokio`.

## Verification & Source Classification

- **Verified facts**: `github.com/darobin/dasl.ing` archived Aug 12, 2026 with active DASL spec work (`STAR` PR `#53`) on Tangled (`tangled.org/dasl.ing/dasl.ing`); `atproto-crates` implements `atproto-dasl` (`Cid`, `DaslCid`, `RawCid`, `drisl`), `atproto-attestation` (CID-first `$sig` inline/remote attestations), `atproto-identity` (`SignaturePolicy::LowSOnly` vs. `AnyS`), `atproto-lexicon` (I/O-free validation + depth-10 `RecursiveLexiconResolver`), `atproto-space` (`LtHash`, droppable oplog, `STAR`, `SpaceCheckpoint`, sans-I/O), `atproto-space-client` (`Atproto-Space-Credential` / `Atproto-Space-Audience`, `401 BadSpaceSignature`), and `atproto-group` (`org.atgrp`); HATS (`hats.health`, Dec 20, 2026) uses `$sig` with `space` + `uri` context fields and `prev` amendment chains over `LtHash` space repos.
- **Unverified / gaps**: No published throughput benchmarks comparing `STAR` streaming archives vs. CARv1 or BAO-Tree; `atproto-space` and `atproto-group` are explicitly marked experimental / git-only in `atproto-crates`.
- **Speculation / synthesis**: Adopting `$sig` context-bound attested CIDs and sans-I/O crate splits in `id` and `fleet`.

## Primary Sources

- [`atproto-crates` — Workspace Crate Catalog (`atproto-dasl`, `atproto-attestation`, `atproto-space`, `atproto-group`)](https://atproto-crates.com/crates.html)
- [`atproto-crates` — Core Concepts (`DaslCid`, Tag-42 Dropped Zero, `$sig` Attestations, `LowSOnly`, Spaces)](https://atproto-crates.com/concepts.html)
- [HATS (`hats.health`) — Specification for Builders (`atproto-attestation` §5.1, `prev` Amendment Chain & `LtHash` §5.2, Dec 20, 2026)](https://hats.health/dev/)
- [`darobin/dasl.ing` — DASL GitHub Archive Notice (Archived Aug 12, 2026)](https://github.com/darobin/dasl.ing)
- [Volker Mische — DASL `STAR` (STreaming ARchives) PR `#53` on Tangled](https://bsky.app/profile/vmx.cx)
- [`p2panda/p2panda` & `p2panda-net` (Docs.rs) — Modular Sans-I/O & Iroh-Backed Rust Crate Architecture](https://github.com/p2panda/p2panda)
