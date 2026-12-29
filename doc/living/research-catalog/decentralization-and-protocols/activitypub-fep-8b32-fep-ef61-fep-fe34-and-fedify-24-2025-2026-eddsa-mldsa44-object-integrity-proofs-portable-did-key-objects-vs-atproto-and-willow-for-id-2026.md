# ActivityPub Cryptographic Portability (`FEP-8b32`, `FEP-ef61`, `FEP-fe34`, `FEP-ae97`) & Fedify `2.4` (2025–2026): Self-Authenticating `eddsa-jcs-2022` / `mldsa44-jcs-2024` Proofs and `ap+ef61://did:key` Portable Objects vs. AT Protocol & Willow for `id`

- **Lane:** Research Library Lane 2 — Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Status:** Living Research Note (verified against FEP specifications, SocialHub design records, and Fedify `2.4` implementation tracking through December 2026)
- **Scope:** Decoupling ActivityPub object authenticity from HTTP transport (`FEP-8b32` Final), server-independent portable objects (`FEP-ef61`), origin-based security (`FEP-fe34`), client-side signing (`FEP-ae97`), Fedify `2.4` (STF 2025–2026 Milestone 7) verification policies, failure modes, and architectural comparison against AT Protocol (`did:plc`), `did:webvh`, Pubky, and Willow/Meadowcap for `id`.

## 1. Executive Summary

Classic ActivityPub federation binds every actor, note, and activity to a single **HTTPS origin** and authenticates delivery via **HTTP Signatures** tied to server-to-server transport. If an instance shuts down or changes domains, every historical object ID breaks and offline verification is impossible.

Over 2024–2026, the Fediverse Enhancement Proposal (FEP) ecosystem assembled a four-part **"Nomadic Identity" cryptographic stack**—culminating in `FEP-8b32` reaching **Final** status and **Fedify `2.4`** (funded under Sovereign Tech Fund 2025–2026 Milestone 7) shipping a production-grade implementation of `FEP-ef61` proof policies ([FEP-8b32](https://fediverse.codeberg.page/fep/fep/8b32/); [Fedify #288](https://github.com/fedify-dev/fedify/issues/288); [Fedify #832](https://github.com/fedify-dev/fedify/issues/832)):

1. **`FEP-8b32` (Object Integrity Proofs — Final):** Embeds W3C Data Integrity proofs directly inside JSON-LD objects using **`eddsa-jcs-2022`** (JCS + SHA-256 + EdDSA) and defines a quantum-resistant **`mldsa44-jcs-2024`** (JCS + SHA-256 + ML-DSA-44) verification path ([FEP-8b32](https://fediverse.codeberg.page/fep/fep/8b32/)).
2. **`FEP-ef61` (Portable Objects — Draft, implemented in Mitra, Streams, and Fedify `2.4`):** Replaces server-bound `https://` object IDs with DID-anchored `ap://` / `ap+ef61://did:key:...` URIs served through replaceable HTTP `gateways` ([FEP-ef61](https://helge.codeberg.page/fep/fep/ef61/); [SocialHub FEP-ef61](https://socialhub.activitypub.rocks/t/fep-ef61-portable-objects/3738?page=2)).
3. **`FEP-fe34` (Origin-Based Security Model):** Supersedes `FEP-c7d3` by anchoring authentication on **origin equality** (web origin for HTTP(S); DID authority for `FEP-ef61`) plus `reciprocal claims` for cross-origin relationships ([SocialHub FEP-fe34](https://socialhub.activitypub.rocks/t/fep-fe34-origin-based-security-model/4292?page=4)).
4. **`FEP-ae97` (Client-Side Activity Signing):** Moves private signing keys off servers onto user devices, completing the nomadic identity boundary ([W3C ActivityPub #529](https://github.com/w3c/activitypub/issues/529)).

## 2. Protocol Stack Architecture & Verification Rules

| Proposal       | Status (Late 2026)                       | Core Primitive                                                                                      | Key Security / Interop Rule                                                                                                                                                                                                           |
| :------------- | :--------------------------------------- | :-------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`FEP-8b32`** | **Final**                                | W3C Data Integrity proofs on ActivityPub objects/activities (`eddsa-jcs-2022`, `mldsa44-jcs-2024`). | Top-level integrity proof MUST take precedence over HTTP Signature; legacy Linked Data `signature` MUST be stripped before verifying `proof` ([FEP-8b32](https://fediverse.codeberg.page/fep/fep/8b32/)).                             |
| **`FEP-ef61`** | **Draft** (Mitra, Streams, Fedify `2.4`) | `ap://` / `ap+ef61://did:key:...` URIs + `gateways` list + media integrity protection.              | `verificationMethod` MUST be a DID URL whose DID matches the decoded DID authority of the object's canonical URI ([Fedify #832](https://github.com/fedify-dev/fedify/issues/832)).                                                    |
| **`FEP-fe34`** | **Draft** (supersedes `FEP-c7d3`)        | Origin-based authentication + `reciprocal claims` + strict embedded-object validation.              | Media uploads MUST be served from a separate origin/subdomain; May 2026 update discourages partially embedded objects ([SocialHub FEP-fe34](https://socialhub.activitypub.rocks/t/fep-fe34-origin-based-security-model/4292?page=5)). |
| **`FEP-ae97`** | **Draft**                                | Client-side activity signing with user-held keys.                                                   | Pairs with `FEP-8b32` + `FEP-ef61` so servers act as untrusted delivery gateways rather than key custodians ([W3C ActivityPub #529](https://github.com/w3c/activitypub/issues/529)).                                                  |

### `FEP-8b32` Cryptosuites & Post-Quantum Readiness

`FEP-8b32` supersedes Mastodon's 2017 Linked Data Signatures 1.0 (which relied on fragile RDF Dataset Normalization) with **JSON Canonicalization Scheme (JCS)** ([FEP-8b32](https://fediverse.codeberg.page/fep/fep/8b32/)):

- **Recommended default:** `eddsa-jcs-2022` (JCS canonicalization, SHA-256 hash, EdDSA signature).
- **Recommended quantum-resistant path:** `mldsa44-jcs-2024` (JCS canonicalization, SHA-256 hash, ML-DSA-44 signature). `FEP-8b32` specifies a forward-compatible rollout rule: **implementations SHOULD be able to verify `mldsa44-jcs-2024` proofs, but SHOULD NOT produce them yet** by default, avoiding premature wire breakage while preparing verifiers for post-quantum migration.

### Fedify `2.4` Strict Authority-Binding Policy (June 2026)

As Fedify's `FEP-ef61` implementation (`#288`, `#832`, `#938`) demonstrates, verifying a valid cryptographic signature is **not sufficient** for portable objects ([Fedify #832](https://github.com/fedify-dev/fedify/issues/832)):

```text
Object ID:          ap+ef61://did:key:z6MkAlice/objects/1
verificationMethod: did:key:z6MkMallory#z6MkMallory
Result:             REJECT (verification method DID mismatch — even if signature is cryptographically valid!)
```

Fedify enforces six explicit verification outcomes (`not a portable object`, `missing proof`, `invalid proof`, `unsupported verification method`, `verification method DID mismatch`, `verified`), refuses rebuilt signed children during portable sends (`775bbc3`), and tracks nested integrity proof verification for compound documents (`#938`) separately from gateway collection trust policies (`#836`, because `FEP-ef61` permits portable collections to be served unsigned from a trusted gateway) ([Fedify #288](https://github.com/fedify-dev/fedify/issues/288); [Fedify #832](https://github.com/fedify-dev/fedify/issues/832)).

## 3. Failure Modes, Privacy Hazards & Ecosystem Trade-Offs

1. **Three-Way Federation Fragmentation:** Changing object IDs from `https://` to `ap://` / `ap+ef61://` breaks `FEP-ef61`-unaware servers unless gateways translate into HTTP-compatible IDs—splitting the Fediverse into three interoperability tiers (ef61-unaware, native `ap://`, and HTTP-compatible IDs) ([SocialHub FEP-ef61](https://socialhub.activitypub.rocks/t/fep-ef61-portable-objects/3738?page=2)).
2. **Cryptographic Non-Repudiation of Private Messages:** `FEP-8b32` explicitly warns that signing a private object allows any recipient who leaks it to **cryptographically prove** the sender authored it; private content must be encrypted or keys rotated rather than relying on transport secrecy ([FEP-8b32](https://fediverse.codeberg.page/fep/fep/8b32/)).
3. **Same-Origin Ambient Authority & Partial-Object Poisoning (`FEP-fe34`):**
   - Multi-user ActivityPub hosts violate the strict "one origin = one entity" assumption; serving arbitrary client-uploaded media on the same origin enables cross-actor spoofing unless media is isolated to a distinct subdomain ([SocialHub FEP-fe34](https://socialhub.activitypub.rocks/t/fep-fe34-origin-based-security-model/4292?page=5)).
   - Accepting a **partially embedded object** (e.g., an embedded `Person` missing its `inbox`) can silently overwrite cached actor metadata and sever federation—driving `FEP-fe34`'s May 2026 guidance discouraging partially embedded objects ([SocialHub FEP-fe34](https://socialhub.activitypub.rocks/t/fep-fe34-origin-based-security-model/4292?page=5)).
4. **Unsigned Portable Collections & WebFinger Coupling:** Because `FEP-ef61` allows portable collections without integrity proofs when fetched from a trusted gateway, and resolves WebFinger hosts from an actor's first gateway (`Fedify #836`, `#837`), gateway availability and trust boundaries still matter operationally ([Fedify #288](https://github.com/fedify-dev/fedify/issues/288)).

## 4. Comparison: ActivityPub `FEP-ef61` vs. AT Protocol, `did:webvh`, Pubky, and Willow

| Dimension                 | ActivityPub (`FEP-8b32` + `FEP-ef61`)                       | AT Protocol (`did:plc` + MST)                            | `did:webvh` (`1.0`–`2.0`)                                  | Willow / Meadowcap (`willow25`)                       |
| :------------------------ | :---------------------------------------------------------- | :------------------------------------------------------- | :--------------------------------------------------------- | :---------------------------------------------------- |
| **Root Identity**         | `did:key` (or composable DID) inside `ap+ef61://` URI       | `did:plc` (centralized PLC directory) or `did:web`       | Self-certifying DNS-bound log (`did:webvh`) with witnesses | Ed25519 namespace & subspace public keys              |
| **Data Encoding & Canon** | JSON-LD + JCS (`eddsa-jcs-2022` / `mldsa44-jcs-2024`)       | DAG-CBOR + MST (Merkle Search Tree)                      | JSONL verifiable history log                               | Binary 3D coordinates + BLAKE3/Meadowcap capabilities |
| **Sync & Offline Model**  | Push/pull HTTP inbox + replaceable `gateways`               | Append-only repo + Relay firehose / `Tap`                | HTTP fetch of verifiable log                               | True P2P 3D range-based set reconciliation (RBSR)     |
| **Key Rotation**          | Weak with raw `did:key`; requires alternative DID method    | Built-in (`did:plc` rotation keys + 72h recovery window) | Built-in via pre-rotation + witness log                    | Capability delegation / attenuation via Meadowcap     |
| **Wasm / Android Fit**    | Good (JCS + Ed25519/ML-DSA-44; no RDF canonicalizer needed) | Strong (CBOR + MST verification in Rust/Wasm)            | Good (lightweight log verifier)                            | Native Rust/Go P2P + offline-first                    |

## 5. Concrete Relevance to `developing-today/code` (`id`, `Launchpad`, `Cloudflare`)

1. **Adopt JCS + Authority-Binding Rules If `id` Bridges to ActivityPub:** Because `FEP-8b32` uses JCS rather than full RDF canonicalization, a Rust/Wasm verifier in `id` (or a Cloudflare Worker federation gateway) can verify `eddsa-jcs-2022` and `mldsa44-jcs-2024` proofs cleanly without pulling heavy JSON-LD/RDF libraries.
2. **Do Not Use `FEP-ef61` as `id`'s Primary Sync Layer:** `FEP-ef61` solves **HTTP federation portability**, not local-first CRDT/P2P sync. Keep `Iroh` + `Willow`/`Meadowcap` (or CRDTs) as `id`'s primary local-first layer, and treat `FEP-8b32`/`FEP-ef61` strictly as an optional **public social-federation export/bridge** format.
3. **Reuse `FEP-ef61` & `FEP-fe34` Security Invariants Broadly:** Two invariants transfer directly to `id` and `Launchpad` regardless of ActivityPub adoption:
   - Always bind the signing key's DID/authority to the canonical resource URI authority (preventing valid-signature cross-authority substitution like `Fedify #832`).
   - Never serve user-uploaded blobs from the same web origin as identity/capability endpoints, and reject partial-object cache overwrites.

## 6. Related Catalog Articles (Verified Siblings)

- [ATProto Sync v1.1, Tap, `did:plc`, and MST Verification (2025–2026): Federated PDS and Serverless Webhooks](./atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)
- [DASL, DRISL, STAR, and ATProto Attestation: CID-First Signatures, LtHash, and Atmosphere Groups for `id`](./dasl-drisl-star-and-atproto-attestation-cid-first-signatures-lthash-and-atmosphere-groups-for-id-2026.md)
- [SD-JWT (`RFC 9901`), SD-CWT, and `did:webvh` `1.0` to `2.0-alpha` (2025–2026): Selective Disclosure, Verifiable History, and Witnesses vs. `did:plc` and UCAN](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md)
- [UCAN `1.0` Delegation and Invocation (2025–2026): DAG-CBOR, Varsig, Policy Attenuation, and Offline Capabilities](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
- [Pubky Homeserver `0.20` and SDK (2026): Pkarr, Mainline DHT, Grant PoP Auth, Guarded Storage, and Credible Exit vs. Iroh, Willow, and ATProto](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md)
- [Willow Protocol and Meadowcap Final (2026): 3D RBSR, LCMUX, Drop Format, and `willow25`](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
- [Sigsum `v2`, C2SP `tlog-witness` `v1.1`, `ML-DSA-44`, and `tlog-tiles` vs. Reed](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)

## 7. Verified Primary Sources

1. [FEP-8b32: Object Integrity Proofs (Final) — Fediverse Enhancement Proposals](https://fediverse.codeberg.page/fep/fep/8b32/)
2. [FEP-ef61: Portable Objects — Fediverse Enhancement Proposals](https://helge.codeberg.page/fep/fep/ef61/)
3. [Fedify Issue #288 — FEP-ef61: Portable Objects Implementation Plan](https://github.com/fedify-dev/fedify/issues/288)
4. [Fedify Issue #832 — FEP-ef61 Proof Policy for Portable Objects (Fedify 2.4 / STF 2025–2026 Milestone 7)](https://github.com/fedify-dev/fedify/issues/832)
5. [SocialHub — FEP-ef61: Portable Objects Design History](https://socialhub.activitypub.rocks/t/fep-ef61-portable-objects/3738?page=2)
6. [SocialHub — FEP-fe34: Origin-Based Security Model (2024–2026 Updates)](https://socialhub.activitypub.rocks/t/fep-fe34-origin-based-security-model/4292?page=5)
7. [W3C ActivityPub Issue #529 — Nomadic Identity FEPs (`FEP-ef61` & `FEP-ae97`)](https://github.com/w3c/activitypub/issues/529)
