# W3C Verifiable Credentials 2.0 (2025–2026): Data Integrity 1.1, BBS Unlinkable Proofs, Bitstring Status List, Quantum-Resistant Cryptosuites, and VC-JOSE-COSE vs. SD-JWT and UCAN

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Primary Issue / Epic**: `Refs #20785`
- **Relevance**: `id` decentralized identity & offline attestations, `launchpad` issuer/verifier flows, post-quantum credential longevity

## 1. Executive Summary & Standards Timeline (2025–2026)

On **May 15, 2025**, the W3C Verifiable Credentials Working Group simultaneously promoted **seven** core specifications to full **W3C Recommendations**, establishing **Verifiable Credentials Data Model (VCDM) v2.0** as a finalized web standard decoupled from blockchains ([W3C VCDM 2.0](https://www.w3.org/TR/vc-data-model-2.0/), [W3C VC Publications](https://www.w3.org/groups/wg/vc/publications/)). Through **December 2026**, the working group followed with a second wave addressing post-quantum migration, optical barcodes, confidence methods, and unlinkable selective disclosure:

| Specification                                 | Status & Date                                 | Core Scope                                                                                                                                                                                                            |
| :-------------------------------------------- | :-------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **VCDM v2.0**                                 | W3C Recommendation (`2025-05-15`)             | Abstract issuer/holder/verifier graph model, JSON/JSON-LD serialization, `validFrom`/`validUntil`, issuer-independent cryptographic verification.                                                                     |
| **Controlled Identifiers (CID) v1.0**         | W3C Recommendation (`2025-05-15`)             | Shared controller-document & verification-method semantics reusable by DIDs (`did-core`) and non-DID HTTPS URLs alike.                                                                                                |
| **Data Integrity 1.0 + EdDSA / ECDSA v1.0**   | W3C Recommendations (`2025-05-15`)            | Embedded proof model using RDF Dataset Canonicalization (`RDF-CANON`) or JSON Canonicalization Scheme (`RFC 8785` JCS).                                                                                               |
| **VC-JOSE-COSE**                              | W3C Recommendation (`2025-05-15`)             | Enveloping proof bridge securing VCDM 2.0 payloads inside IETF JOSE (JWT/SD-JWT) and COSE containers.                                                                                                                 |
| **Bitstring Status List v1.0 / v1.1**         | Rec (`2025-05-15`) / Draft (`2026-11-11`)     | Privacy-preserving revocation & suspension via compressed bitstrings (herd-privacy lookup without phoning home per credential).                                                                                       |
| **Quantum-Resistant Cryptosuites v1.0**       | Working Draft (`2026-06-16`, active Dec 2026) | Post-quantum Data Integrity suites (`ML-DSA`, `SLH-DSA`, `FN-DSA`/Falcon-512, experimental `SQIsign v3`) over `RDF-CANON` or `RFC 8785` JCS ([TR](https://www.w3.org/TR/vc-di-quantum-resistant-1.0/)).               |
| **VC Overview v1.1 & Forgery Defense**        | Group Note (`2026-09-16`)                     | Adds **Verifiable Credential Forgery Defense**: indexed compact cryptographic witnesses defending already-issued VCs against future quantum key compromise ([Overview v1.1](https://www.w3.org/TR/vc-overview-1.1/)). |
| **Data Integrity 1.1, EdDSA v1.1 & BBS v1.0** | Drafts (`2026-12-15` / `2026-12-16`)          | Unifies shared selective-disclosure algorithms; **BBS Cryptosuites v1.0** remains Candidate Recommendation Draft for unlinkable zero-knowledge presentations.                                                         |

**Bottom line for `id` and `launchpad`**: VCDM 2.0 is now mature enough for **long-lived identity and product/provenance attestations** (especially via **VC-JOSE-COSE** or **`eddsa-jcs-2022`** without pulling in a full RDF/JSON-LD processor). However, **BBS+ unlinkable proofs** and **Quantum-Resistant Cryptosuites v1.0** are still moving drafts as of December 2026—and VCs are **identity/claim attestations**, not delegatable offline authorization capabilities (where **UCAN 1.0**, **Meadowcap**, or **Biscuit** remain superior).

## 2. Architecture: Embedded Data Integrity vs. Enveloping JOSE/COSE Proofs

VCDM 2.0 cleanly separates the **credential data model** from **securing mechanisms** ([VC Overview v1.1](https://www.w3.org/TR/vc-overview-1.1/)):

- **Embedded Proofs (Data Integrity 1.0/1.1)**: Attaches a `proof` object directly inside the JSON document, signing either canonicalized RDF N-Quads (`RDF-CANON`) or canonical JSON (`RFC 8785` JCS). This enables multi-proof stacking (e.g., issuer signature + witness/timestamp proof) and native selective disclosure (`ecdsa-sd-2023`, `bbs-2023`), at the cost of canonicalization complexity and JSON-LD context handling.
- **Enveloping Proofs (`vc-jose-cose`)**: Wraps the serialized VCDM 2.0 JSON payload inside a standard IETF JWS/JWT, SD-JWT (`RFC 9901`), or COSE_Sign1 envelope (`media types` + header claims). This eliminates RDF canonicalization completely, yields tiny binary payloads with COSE, and aligns directly with EU Digital Identity Wallet / eIDAS 2.0 and IETF SD-JWT deployments.
- **Revocation via Bitstring Status List**: Instead of querying an issuer OCSP/introspection endpoint with a credential ID (which lets the issuer track every presentation), the issuer publishes a single compressed bitstring list; verifiers fetch and cache the entire herd list and check the credential's bit index locally.
- **Quantum Forgery Defense (2026)**: Rather than only upgrading future signatures to `ML-DSA`, W3C's Forgery Defense concept publishes compact cryptographic witnesses of issued credentials so that even if a classical Ed25519/ECDSA issuer key is broken by a future quantum computer, forged post-hoc credentials fail witness inclusion checks (conceptually mirroring SCITT/Tessera transparency logs).

## 3. Design Trade-Offs, Failure Modes & Active Dec 2026 Spec Gaps

1. **JSON-LD Context & Canonicalization Trap**: Full `RDF-CANON` processors add non-trivial dependency weight, remote-context SSRF/caching hazards, and subtle serialization bugs—in fact, in December 2026 W3C `vc-di-quantum-resistant` Issue `#57` caught rendered N-Quads examples dropping trailing newlines and breaking hash parity ([W3C VC WG Activity](https://www.w3.org/groups/wg/vc/activity/)). Prefer `RFC 8785` JCS suites (`eddsa-jcs-2022`) or `vc-jose-cose` envelopes unless RDF graph merging is genuinely required.
2. **Quantum-Resistant Cryptosuites v1.0 Is Not Yet Wire-Frozen**: Active December 2026 review issues highlight concrete ambiguities that block production adoption today:
   - `w3c/vc-di-quantum-resistant#65` (`2026-12-10`): Spec had not yet specified FIPS 204 pure vs. pre-hash `ML-DSA` or context string ([Issue #65](https://github.com/w3c/vc-di-quantum-resistant/issues/65)).
   - `#58` (`2026-12-06`): Hybrid classical + PQ (`Ed25519 + ML-DSA`) cryptosuite still under debate.
   - `#67` (`2026-12-14`) & `#68` (`2026-12-15`): `FN-DSA` fixed-point vectors ahead of NIST FIPS 206 and `ML-DSA-87` (CNSA 2.0) additions still in flight.
   - `#56` (`2026-12-05`): Bare `did:key:u...` without fragment failed `verificationMethod` dereferencing in test vectors.
3. **BBS+ Unlinkability vs. Operational Fragility**: `vc-di-bbs` delivers true holder-unlinkable selective disclosure (two presentations of the same credential cannot be linked by colluding verifiers, unlike hash-salted SD-JWT), but remains a Candidate Recommendation Draft as of December 16, 2026 and relies on pairing-friendly elliptic curves (`BLS12-381`) that are **not** post-quantum resistant.
4. **Revocation Freshness vs. Offline P2P**: Bitstring Status Lists preserve verifier-to-issuer privacy, but offline/air-gapped P2P peers (`id`) must rely on cached status lists with bounded staleness windows or short-lived credentials.
5. **Authentication vs. Authorization Conflation**: A W3C VC proves _an issuer attested claims about a subject_; it does not model recursive capability attenuation or offline delegation chains (unlike UCAN 1.0 or Biscuit).

## 4. Cross-Platform, Rust, Wasm & Comparison Matrix

In Rust/Wasm/Android stacks, SpruceID's modular `ssi` workspace (`ssi-claims-core`, `didkit`) implements VCDM 2.0, Data Integrity, and JWT/SD-JWT claims in Rust (`https://lib.rs/crates/ssi-claims-core`), while COSE/JOSE enveloping proofs compile cleanly to `wasm32` and Android via UniFFI with a fraction of the footprint of a full JSON-LD/RDF-CANON engine.

| Standard / System                                      | Primary Job                                | Selective Disclosure & Unlinkability                     | Offline Delegation / Attenuation    | Post-Quantum Path (Dec 2026)                          | Best Fit for `id` & `launchpad`                              |
| :----------------------------------------------------- | :----------------------------------------- | :------------------------------------------------------- | :---------------------------------- | :---------------------------------------------------- | :----------------------------------------------------------- |
| **W3C VCDM 2.0 + `vc-jose-cose`**                      | Interoperable identity & provenance claims | Via SD-JWT (`RFC 9901`) / SD-CWT (linkable per issuance) | No (use alongside UCAN/Biscuit)     | JOSE/COSE PQ drafts + W3C Forgery Defense witnesses   | External verifiable attestations & EU/enterprise interop     |
| **W3C Data Integrity (`eddsa-jcs-2022` / `bbs-2023`)** | Embedded multi-proof JSON/RDF claims       | **BBS+**: true unlinkable ZKP (CR Draft, `BLS12-381`)    | No                                  | `vc-di-quantum-resistant` WD (wire-unstable Dec 2026) | Unlinkable privacy-critical presentations (wait for BBS Rec) |
| **IETF SD-JWT (`RFC 9901`) / SD-CWT**                  | Compact selective-disclosure tokens        | Per-claim salt disclosure (fast, tiny, no JSON-LD)       | Limited (key-binding only)          | Standard JOSE/COSE algorithm agility                  | Default wire format for `launchpad` APIs & `id` claims       |
| **UCAN 1.0 / Biscuit**                                 | Offline capability delegation & authZ      | N/A (capability attenuation, Datalog policies)           | **First-class** offline attenuation | `varsig` / algorithm-agile                            | Primary offline P2P authorization in `id` & `fleet`          |

## 5. Verified Facts vs. Speculative / Moving Parts

- **Verified Facts**: May 15, 2025 W3C Recommendation dates for VCDM 2.0, CID 1.0, Data Integrity 1.0, EdDSA/ECDSA 1.0, Bitstring Status List 1.0, and VC-JOSE-COSE; June 16, 2026 Working Draft date for Quantum-Resistant Cryptosuites v1.0; September 16, 2026 Overview v1.1; November–December 2026 draft updates and specific GitHub issues (`#56`, `#57`, `#58`, `#65`, `#67`, `#68`) are directly grounded in W3C TR/WG publications.
- **Moving / Unsettled**: Exact FIPS 204 ML-DSA framing (pure vs. pre-hash, context string), hybrid Ed25519+ML-DSA suite adoption, and final W3C Recommendation timing for `vc-di-bbs` and `vc-di-quantum-resistant` remain open as of late December 2026.

## 6. Concrete Relevance to `developing-today/code`

- **`id` (local-first P2P identity)**: Adopt **Controlled Identifiers (CID v1.0)** verification-method concepts and **`vc-jose-cose` / SD-CWT** when exporting interoperable attestations, while keeping P2P authorization on **UCAN 1.0 / Meadowcap** and waiting for `vc-di-quantum-resistant` to close Issue `#65` (FIPS 204 pure vs. pre-hash) before shipping PQ Data Integrity proofs.
- **`launchpad` (multi-tenant SaaS & provenance)**: Pair **VCDM 2.0 + `vc-jose-cose`** with **SCITT (`RFC 9943`) / Tessera** transparency witnesses (aligning with W3C's Forgery Defense pattern) so issued credentials and agent receipts remain auditable even across key-rotation or future PQ transitions.

## 7. Related Catalog Articles (Cross-Links)

- [SD-JWT (`RFC 9901`), SD-CWT & `did:webvh` (1.0–2.0-alpha): Selective Disclosure & Verifiable History](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md)
- [UCAN 1.0 Delegation & Invocation (2025–2026): DAG-CBOR, Varsig & Offline Capabilities](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
- [Biscuit Auth: Datalog Offline Capabilities in Rust & Wasm](./biscuit-auth-datalog-offline-capabilities-rust-wasm-2026.md)
- [C2PA 2.3–2.5 & `c2pa-rs` 0.92: JUMBF/COSE Content Credentials & CAWG](./c2pa-23-to-25-and-c2pa-rs-092-2025-2026-jumbf-cose-content-credentials-cawg-did-web-ssrf-wasm-hardening-and-rfc9942-for-id-and-launchpad-2026.md)
- [IETF SCITT (`RFC 9943`), COSE Receipts (`RFC 9942`) & SCRAPI: Tamper-Evident Transparency Logs](./ietf-scitt-rfc9943-cose-receipts-rfc9942-and-scrapi-2026-tamper-evident-transparency-logs-ai-agent-receipts-vs-sigstore-rekor-v2-and-sigsum-for-id-launchpad-and-nix-cache-2026.md)
- [WebAuthn Level 3 (W3C Rec Aug 2026), CTAP 2.3 & FIDO2 PRF Key Wrapping](./webauthn-level-3-w3c-rec-aug-2026-ctap-23-and-fido2-prf-extension-for-local-first-e2ee-key-wrapping-in-id-and-launchpad-2026.md)

## 8. Primary References

1. W3C — [Verifiable Credentials Data Model v2.0 (Recommendation, May 15, 2025)](https://www.w3.org/TR/vc-data-model-2.0/)
2. W3C — [Verifiable Credentials Working Group Publications](https://www.w3.org/groups/wg/vc/publications/)
3. W3C — [Verifiable Credentials Overview v1.1 (Group Note, Sept 16, 2026)](https://www.w3.org/TR/vc-overview-1.1/)
4. W3C — [Quantum-Resistant Cryptosuites v1.0 (Working Draft, June 16, 2026)](https://www.w3.org/TR/vc-di-quantum-resistant-1.0/)
5. W3C — [VC WG Activity & `vc-di-quantum-resistant` Issue #65 (Dec 2026)](https://github.com/w3c/vc-di-quantum-resistant/issues/65)
6. Lib.rs — [`ssi-claims-core` Rust crate (SpruceID SSI workspace)](https://lib.rs/crates/ssi-claims-core)
