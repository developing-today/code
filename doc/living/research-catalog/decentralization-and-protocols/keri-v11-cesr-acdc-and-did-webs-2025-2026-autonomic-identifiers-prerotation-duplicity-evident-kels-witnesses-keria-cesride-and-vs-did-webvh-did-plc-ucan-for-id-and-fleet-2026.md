# KERI v1.1, CESR, ACDC, and `did:webs` (2025–2026): Self-Certifying Autonomic Identifiers, Pre-Rotation, Duplicity-Evident KELs, Witness Pools, and Rust/Edge Adoption vs. `did:webvh`, `did:plc`, and UCAN for `id` and `fleet`

- **Catalog lane:** Lane 2 — Decentralization & Protocols
- **Status:** Living research brief (2026-Q4 baseline, verified 2027-01-01)
- **Primary sources:**
  - [ToIP KSWG KERI Specification v1.1 (Mar 2026, Zenodo DOI `10.5281/zenodo.18887102`)](https://trustoverip.github.io/kswg-keri-specification/)
  - [ToIP KSWG CESR Specification (Mar 2026)](https://trustoverip.github.io/kswg-cesr-specification/)
  - [ToIP KSWG ACDC Specification (Mar 2026)](https://trustoverip.github.io/kswg-acdc-specification/)
  - [ToIP KSWG `did:webs` Method Specification](https://trustoverip.github.io/kswg-did-method-webs-specification/)
  - [ToIP AIMWG Trust-Enabled Agents (TEA over TSP)](https://trustoverip.github.io/aimwg-trust-enabled-agents/)
  - [IETF `draft-hardman-verifiable-voice-protocol-08` (Oct 2026, KERI KEL + ACDC Dossiers)](https://www.ietf.org/archive/id/draft-hardman-verifiable-voice-protocol-08.txt)
  - [WebOfTrust `keripy` (Apache-2.0 Reference Implementation)](https://github.com/WebOfTrust/keripy) & [KERI Community Index](https://github.com/WebOfTrust/keri)
  - [WebOfTrust `keria` (`0.4.0`, Mar 26, 2026 on PyPI)](https://pypi.org/project/keria/) & [`signify-ts` Edge-Signing TypeScript Client](https://github.com/WebOfTrust/signify-ts)
  - [WebOfTrust `cesride` (Rust CESR Cryptographic Primitives)](https://github.com/WebOfTrust/cesride)
  - [IIW 2020–2026 KERI & ACDC Proceedings Archive (93 sessions, 11 at IIW 43 in 2026)](https://internetidentityworkshop.com/proceedings/topics/keri/)

## 1. Executive Summary

**KERI (Key Event Receipt Infrastructure)** is a decentralized key management infrastructure (DKMI) standardized through the Trust over IP (ToIP) KERI Suite Working Group (**v1.1** published March 2026, DOI `10.5281/zenodo.18887102`). Rather than anchoring public keys to a global blockchain or trusting a centralized Certificate Authority / web host, KERI binds a persistent **Autonomic Identifier (AID)** directly to its cryptographic inception event via a hash-chained **Key Event Log (KEL)**, using **key pre-rotation** to recover from key compromise and **witnesses + watchers** to make equivocation (**duplicity**) cryptographically provable.

Surrounding KERI is a composable protocol suite:
- **CESR (Composable Event Streaming Representation):** A dual text/binary framing format where every cryptographic primitive (keys, signatures, digests) is self-framing and round-trip convertible between 24-bit-aligned Base64 text and raw binary (e.g., a 32-byte `BLAKE3-256` digest encodes as a 44-character qualified CESR text string, or 33 bytes in binary).
- **ACDC (Authentic Chained Data Containers):** Self-Addressing Identifiers (**SAIDs**, 44-character CESR `BLAKE3-256` digests embedded inside the payload they hash) plus chained verifiable credentials anchored to Transaction Event Logs (**TELs**) in an issuer's KEL—actively deployed in production by **GLEIF** for the **vLEI (verifiable Legal Entity Identifier)** ecosystem and referenced in 2026 IETF drafts such as `draft-hardman-verifiable-voice-protocol-08` (Oct 2026).
- **`did:webs`:** A W3C DID method that pairs static HTTP `did.json` hosting with a companion `/keri.cesr` stream so resolvers verify controller authority from the KERI KEL rather than trusting the web server.

For `developing-today/code` (`id`, `Super`, `Launchpad`, `Fleet`), KERI offers the strongest ledger-free key-rotation and compromise-recovery model in the decentralized identity landscape—especially its pre-rotation commitment and duplicity-evident log model—but carries steep operational and ecosystem trade-offs: Python-centric reference tooling (`keripy`/`keria`), incomplete Rust parity (`cesride` covers primitives but not a full production KERI controller/witness daemon), and custom CESR framing overhead compared to `did:webvh`, `did:plc`, or `UCAN 1.0`.

## 2. Core Architecture & Protocol Primitives

### Autonomic Identifiers (AIDs), KELs, and Pre-Rotation
- **Self-certifying inception:** A transferable AID is derived directly from its inception event (containing initial signing keys, signing threshold, next-key **digests**, and witness configuration). Every subsequent event in the KEL increments an integer sequence number (`sn`) by 1 and includes the cryptographic digest of the previous event.
- **Pre-rotation (post-compromise recovery):** At inception and every rotation, the controller commits to the **cryptographic digest** (`BLAKE3-256` by default) of the *next* rotation keypair(s) while keeping the next public keys unexposed until rotation occurs. If an active signing key is stolen, the attacker cannot rotate to their own keys without breaking the pre-committed hash, while the legitimate controller rotates using the unexposed pre-rotated keys—and can even abandon an AID permanently by rotating to a null next-key set.
- **Weighted multisig & delegation:** KERI natively supports simple (`2 of 3`) and fractionally weighted thresholds, separate signing vs. rotation thresholds (custodial split), and cryptographic **delegation** where a delegator seals a delegate's inception/rotation event inside the delegator's own KEL.

### Witnesses, Watchers, and Ambient Verifiability
- **Witnesses (controller-chosen):** A pool of witness nodes designated by the controller in the KEL to receipt events on a **first-seen** basis. Witnesses protect against equivocation by refusing to sign conflicting events at the same sequence number.
- **Watchers (validator-chosen):** Independent infrastructure run or chosen by verifiers (never controlled by the AID controller) that observe KELs and exchange non-repudiable cryptographic **proofs of duplicity**. Unlike Certificate Transparency—which surfaces *inconsistencies* that may or may not be malicious—KERI makes key-state equivocation a self-proving cryptographic artifact.
- **OOBI (Out-of-Band Introduction):** Bootstrap URLs that map a network endpoint to an AID; because fetched KELs and ACDC dossiers are self-certifying against their AIDs/SAIDs, an untrusted OOBI server can delay or drop responses but cannot forge valid verification evidence.

### CESR & ACDC (SAIDs and TELs)
- **CESR framing:** Supports JSON, CBOR, and MsgPack event bodies with concatenated qualified CESR cryptographic attachments, or native binary CESR streams (`application/cesr`). Native `BLAKE3-256` SAIDs align directly with our existing BLAKE3/Bao stack (`[BLAKE3 1.8.0–1.8.9 & Bao-Tree](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)`).
- **ACDC & TELs:** ACDCs use SAIDs to chain schemas, edges, rules, and compact/partial disclosure blocks, with issuance and revocation anchored in a **Transaction Event Log (TEL)** sealed inside the issuer's KEL. Selective disclosure and anti-correlation rely on salted nonces (important because `Ed25519` signatures are deterministic).

## 3. 2025–2026 Implementation Landscape & Rust/Wasm/Android Readiness

| Component | Language / License | 2025–2026 Observed Status | Edge / Wasm / Android Implications |
| --- | --- | --- | --- |
| **`WebOfTrust/keripy`** | Python (Apache-2.0) | Reference implementation (`1.1.x`–`1.2.x` line; delegation ceremonies changed incompatibly in `1.2.6`; v2.0 spec features being backported/staged). Depends on `lmdb`, `pysodium`, `blake3`, `msgpack`, `cbor2`, `simplejson`. | Server/CLI (`kli`) only; LMDB single-writer model; unsuitable for direct Android or browser embedding. |
| **`WebOfTrust/keria`** | Python (Apache-2.0) | **`0.4.0`** released Mar 26, 2026 on PyPI (`0.3.0` May 2025; `0.2.0rc2` Jan 2025). Cloud agent server exposing HTTP API (`3902`) and Agency boot (`3903`) endpoints while keeping private keys **at the edge** (Signify architecture). | Enables thin mobile/browser wallets without trusting the cloud host with private keys, but requires operating a Python + LMDB cloud agency. |
| **`WebOfTrust/signify-ts`** | TypeScript (Apache-2.0) | Active `0.3.x` development through late 2026; signs all KERI/ACDC operations at the edge (browser/mobile/Node) and talks to `KERIA` via KRAM (sliding-window request authentication). | Viable for web/TypeScript clients (`Launchpad`, `Super` web UI), though tightly coupled to `KERIA`. |
| **`WebOfTrust/cesride`** | Rust (Apache-2.0) | Active work-in-progress port of `KERIpy` CESR primitives (`Diger`, `Verfer`, `Signer`, `Siger`, `Cigar`, `Salter`) using `blake3`, `blake2`, `ed25519-dalek`, `k256`, `p256`, and Argon2id key-stretching tiers (`low`/`med`/`high`). | Clean Rust foundation for CESR parsing/signing, but **not** yet a complete Rust KERI KEL/witness/TEL engine; `cesrox` also remains early-stage. |

## 4. Comparative Positioning for `id`, `Launchpad`, and `Fleet`

| Protocol | Root of Trust | Key Rotation & Recovery | Revocation / Delegation | Tooling Maturity (Rust/Wasm) |
| --- | --- | --- | --- | --- |
| **KERI v1.1 + ACDC + `did:webs`** | Self-certifying AID + KEL + Witness Pool + Watchers | **Pre-rotation** (unexposed hash-committed next keys) + weighted multisig + null-rotation abandonment | Cryptographic KEL delegation + TEL issuance/revocation | Python-first (`keripy`/`keria`); Rust (`cesride`) primitives only |
| **`did:webvh` v1.0–v2.0** (`[SD-JWT & did:webvh](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md)`) | Self-certifying SCID + JSONL verifiable history + optional witnesses | Added **required pre-rotation** in v2.0 PRs (2026), directly inspired by KERI | Standard DID Document + JSON/W3C VC ecosystem | Broader TS/Python/Rust DID ecosystem; simpler HTTP JSONL wire format |
| **`did:plc`** (`[ATProto Sync & did:plc](./atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)`) | Genesis operation hash + central PLC directory (72-hour recovery window) | Priority-ordered rotation keys with 72h override | Directory-mediated | Production-proven at Bluesky scale, but relies on a single PLC directory |
| **UCAN 1.0** (`[UCAN 1.0 Delegation](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)`) | `did:key` (or other DID) + DAG-CBOR capability chains | None natively (static `did:key` unless paired with mutable DID/KERI AID) | Offline attenuated capability delegation | Strong Rust/Wasm/Cloudflare Workers fit |
| **W3C VC 2.0 / SPIFFE** (`[W3C VC 2.0](./w3c-verifiable-credentials-20-2025-2026-data-integrity-11-bbs-unlinkable-proofs-bitstring-status-list-pq-cryptosuites-and-vc-jose-cose-vs-sd-jwt-and-ucan-for-id-2026.md)`, `[SPIFFE/SPIRE](./spiffe-and-spire-113-to-1152-2025-2026-ml-dsa-x25519mlkem768-pq-svids-opa-partial-eval-http-challenge-ssrf-and-vs-wimse-ucan-dpop-for-id-and-fleet-2026.md)`) | Issuer DID / X.509 Trust Domain CA | Short-lived SVID rotation (SPIRE) or DID update | Bitstring Status List / short TTL | Production Go/Rust/Kubernetes native |

## 5. Failure Modes, Security Caveats, and Open Gaps

1. **Witness pool availability & operational burden:** Indirect-mode KERI relies on a controller's witness pool being reachable to receipt rotations and serve current key state. Running resilient, geographically distributed witness pools (and watcher networks) reintroduces real infrastructure cost—explicitly flagged by practitioners at IIW 2025–2026 as a primary adoption barrier alongside IT risk aversion.
2. **Ecosystem fragmentation & `keripy` breaking shifts:** `keripy` remains the de facto behavioral oracle, with breaking ceremony changes (such as `1.2.6` delegation changes) and lagging non-Python full-stack implementations. Building a Rust-native `id` node on KERI today would require either embedding a `KERIA` sidecar or implementing substantial KEL/escrow/witness state-machine logic atop `cesride`.
3. **Deterministic signature correlation & privacy:** KERI provides **authenticity and provenance**, not privacy. Because `Ed25519` is deterministic and KELs are public, unlinkability requires salted ACDCs, blindable state registries, or wrapping transport in an encrypted layer (e.g., ToIP Trust Spanning Protocol / Iroh QUIC).
4. **Post-quantum transition:** Pre-rotation provides strong quantum resistance *for unexposed next keys* (since only a `BLAKE3-256` digest is published prior to rotation), reducing exposure of classical `Ed25519` public keys until use; however, full post-quantum signing (`ML-DSA`) across CESR v2 and reference tooling remains an active forward-looking evolution rather than a universally deployed default.

## 6. Concrete Relevance & Actionable Recommendations for `developing-today/code`

- **Do not adopt full `keripy`/`KERIA` as the core identity runtime for `id` yet:** The Python + LMDB agency stack and immature Rust KEL/witness crates conflict with `id`'s Rust/Android/Wasm local-first architecture.
- **Borrow KERI's two highest-leverage ideas directly:**
  1. **Hash-committed key pre-rotation (`BLAKE3-256` next-key digests)** for long-lived `id` root identities and device-recovery logs—achieving post-compromise recovery without a blockchain or central PLC directory (similar to how `did:webvh` v2.0 adopted KERI-style pre-rotation).
  2. **Duplicity-evident append-only key logs** verified by independent peers/relays (e.g., `Fleet` nodes or `Cloudflare` workers acting as lightweight witnesses/watchers) rather than trusting mutable web documents.
- **Evaluate `did:webs` vs. `did:webvh` v2.0 for public-facing `Launchpad` / enterprise identity:** If `Launchpad` ever needs verifiable organizational credentials interoperable with GLEIF **vLEI** or IETF Verifiable Voice/TEA ecosystems, `did:webs` + `signify-ts` + `KERIA` is the clean boundary adapter; otherwise, **`did:webvh` v2.0 + `UCAN 1.0`** gives a much lighter Rust/Wasm/Cloudflare Workers footprint with the same pre-rotation discipline.
