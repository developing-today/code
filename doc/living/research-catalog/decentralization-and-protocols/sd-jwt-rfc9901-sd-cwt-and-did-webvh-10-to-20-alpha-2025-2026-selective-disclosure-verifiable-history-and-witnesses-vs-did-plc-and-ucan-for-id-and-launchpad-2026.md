# IETF SD-JWT (RFC 9901), SD-CWT & DIF `did:webvh` (v1.0 → v2.0-alpha, 2025–2026): Selective Disclosure, Verifiable History, and Witnesses vs. `did:plc`, `did:web`, and UCAN 1.0

- **Status**: Living Research Reference (Lane 2 — Decentralization & Protocols)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Batch**: `research-library-lane2-b100-v1`
- **Scope**: IETF Proposed Standard **RFC 9901** (Selective Disclosure for JWTs / `SD-JWT+KB`), `draft-ietf-oauth-sd-jwt-vc-26`, `draft-ietf-spice-sd-cwt-08` (CBOR/COSE), W3C Bitstring Status List & DID Core 1.1 CR, and DIF **`did:webvh` v1.0 / v2.0-alpha** (Self-Certifying Identifiers, `did.jsonl` hash-chained logs, KERI-style pre-rotation, and witnesses) compared against `did:plc`, `did:web`, UCAN 1.0, and WebAuthn Level 3 PRF for `developing-today/code` (`pkgs/id`, `launchpad`, `fleet`, and Cloudflare Workers).

## 1. Executive Summary & 2025–2026 Standards Consolidation

Between May 2025 and December 2026, ledgerless decentralized identity and privacy-preserving credentials moved from fragmented drafts into interoperable, production-grade standards that require **zero blockchains**:

1. **IETF RFC 9901 (November 2025)** ([RFC 9901](https://datatracker.ietf.org/doc/rfc9901/)): Standardized **Selective Disclosure for JSON Web Tokens (SD-JWT)** and **Key Binding (`SD-JWT+KB`)** as an IETF Proposed Standard, letting a holder selectively reveal individual claims from an issuer-signed JWS using salted digests (`sha-256` default) while proving private-key possession via a fresh `nonce` + `aud` + `sd_hash` Key Binding JWT.
2. **SD-JWT VC (`draft-ietf-oauth-sd-jwt-vc-26`, Nov 2026) & SD-CWT (`draft-ietf-spice-sd-cwt-08`, Jun 2026)**: Layer verifiable credential types (`vct`), issuer key discovery, and type metadata onto RFC 9901 ([SD-JWT VC Deep Dive, Nov 2026](https://dev.to/kanywst/sd-jwt-vc-deep-dive-vct-issuer-keys-type-metadata-and-the-urls-a-credential-makes-you-fetch-3igm)), while SPICE's [SD-CWT](https://www.ietf.org/archive/id/draft-ietf-spice-sd-cwt-08.html) brings the same salted selective-disclosure model to compact CBOR/COSE tokens.
3. **DIF `did:webvh` v1.0 (August 2025) → v2.0-alpha (2026)** ([did:webvh v1.0](https://identity.foundation/didwebvh/v1.0/); [DIF v1.0 release](https://blog.identity.foundation/dif-celebrates-v1-0-release-of-did-webvh/); [did:webvh v2.0-alpha](https://identity.foundation/didwebvh/next/)): Upgrades `did:web` with a **Self-Certifying Identifier (`SCID`)**, an append-only hash-chained `did.jsonl` log, optional KERI-style **pre-rotation**, optional **threshold witnesses** against host equivocation, and **cross-host domain portability** — backed by 3 implementations at v1.0 (including a Rust implementation donated by Affinidi) and jointly recommended by DIF and ToIP in June 2026.
4. **Complementary W3C Milestones**: **W3C Bitstring Status List** became a W3C Recommendation on May 15, 2025 (handling revocation separately from DID methods), and **W3C DID Core 1.1** reached Candidate Recommendation Snapshot on March 5, 2026 ([DID Methods Compared, Nov 2026](https://startwithidentity.com/guides/decentralized-identity/did-methods-compared/)).

For `developing-today/code`, these primitives fill a clean architectural slot alongside **Iroh** (transport), **UCAN 1.0** (delegated offline capabilities), and **WebAuthn Level 3 PRF** (device-bound key wrapping): **`did:webvh`** gives `launchpad` and `fleet` issuers auditable, portable HTTPS-hosted identities without a central directory like `plc.directory`, while **RFC 9901 `SD-JWT+KB`** gives `pkgs/id` portable, selective-disclosure attestations verifiable on Cloudflare Workers, browsers, and Android.

## 2. Architecture: IETF RFC 9901 (SD-JWT & SD-JWT+KB)

### 2.1 Wire Format & Cryptographic Mechanics

An **SD-JWT** is a composite structure of an Issuer-Signed JWS (`<header>.<payload>.<sig>`, where `alg` MUST NOT be `"none"`) concatenated with zero or more base64url-encoded **Disclosures** (`~`-delimited) and an optional trailing **Key Binding JWT (KB-JWT)** (`SD-JWT+KB`):

- **Salted Disclosures**: Each selectively disclosable claim is encoded as `[salt, claim_name, claim_value]` (or `[salt, value]` for array elements), with a recommended **128-bit CSPRNG salt** unique per claim that the Issuer MUST NOT reveal to anyone except the Holder.
- **Digest Placement & Recursion**: The Issuer places only the digests in `_sd` arrays inside the signed payload (default `_sd_alg: "sha-256"` at the top level only; duplicate digests are forbidden). Recursive disclosures allow hiding both a parent object (e.g., `address`) and its nested sub-claims independently.
- **Holder Key Binding (`SD-JWT+KB`)**: To prevent replay or token theft, the Holder signs a KB-JWT with the private key bound to the credential (`cnf`), requiring `iat`, `aud` (intended verifier), `nonce` (transaction freshness), and `sd_hash` (hash over the exact Issuer-Signed JWT + disclosed subset being presented).

### 2.2 Late-2026 Operational Pitfalls in SD-JWT VC (`-26`) & Rust Tooling

- **SSRF & Unbounded Metadata Fetch Amplification (`draft-ietf-oauth-sd-jwt-vc-26`)**: As highlighted in the November 2026 review of `-26` ([SD-JWT VC Deep Dive](https://dev.to/kanywst/sd-jwt-vc-deep-dive-vct-issuer-keys-type-metadata-and-the-urls-a-credential-makes-you-fetch-3igm)), verifiers resolving `vct` type metadata and `extends` chains face two spec-level gaps: (a) no normative cap on `extends` chain depth or total outbound HTTP retrievals per credential, and (b) no allow-list escape in Section 7.1 for closed/private-network issuers. Verifiers in `fleet`/`launchpad` **must** enforce strict outbound URL allow-lists, private-IP SSRF blocks, and hard fetch-depth/budget caps (e.g., max 3 hops, 2 s total timeout).
- **Linkability Trade-Off**: Unlike BBS+ zero-knowledge proofs, RFC 9901 SD-JWTs are **verifier-linkable** if the same Issuer-Signed JWT is presented to two colluding verifiers (identical issuer signature and `_sd` digest array). Mitigate with short-lived batch issuance when unlinkability is required.
- **Rust Ecosystem**: Native Rust RFC 9901 support is available via [`sd_jwt`](https://docs.rs/sd_jwt) (covering `issuer`, `holder`, `disclosure`, and `verifier` modules) and wallet/vault crates on [Lib.rs authentication](https://lib.rs/authentication), compiling cleanly to native targets and Wasm when paired with pure-Rust SHA-256 / Ed25519 / P-256.

## 3. Architecture: DIF `did:webvh` (v1.0 → v2.0-alpha)

`did:web` is trivial to deploy (`/.well-known/did.json`), but suffers from two fatal flaws for long-lived decentralized systems: **no cryptographic key history** (verifiers cannot prove which key was valid at a past signature timestamp) and **domain-lapse / host takeover** (whoever controls DNS or the web server can silently rewrite `did.json`).

[`did:webvh`](https://identity.foundation/didwebvh/v1.0/) ("`did:web` + Verifiable History") solves both without introducing a blockchain:

- **Self-Certifying Identifier (`SCID`)**: Derived cryptographically from the DID's genesis entry and embedded directly in the DID (`did:webvh:<SCID>:<domain>[:path]`). Stripping `vh` and `<SCID>` deterministically yields a backward-compatible `did:web` identifier.
- **Append-Only Hash-Chained `did.jsonl`**: Hosted at the same HTTPS path as `did:web` (plus optional static caches/mirrors — verifiability does **not** depend on DNS once fetched). Every line carries `versionId` (`<seq>-<entryHash>`), `versionTime`, `parameters` (`updateKeys` as Multikeys), `state` (the DID Document), and a cryptographic proof.
- **Strict Resolver Verification Rules**:
  - `versionId` sequence MUST start at `1` and increment strictly by `+1` with exactly one `-` separator (any gap terminates resolution).
  - `entryHash` MUST verify as a valid multihash chained to the predecessor for every entry.
  - `versionTime` MUST be strictly increasing (equal timestamps rejected) and MUST NOT exceed resolver current time by more than `<= 5 minutes`.
  - **`v2.0-alpha` Strict Comparison Rules** ([did:webvh v2.0-alpha](https://identity.foundation/didwebvh/next/)): Resolvers MUST NOT apply Unicode normalization, IDNA/Punycode mapping, or case folding when comparing DIDs; letter case in SCID, domain, and path segments is significant, and percent-encoded hex digits MUST be uppercase.
- **Pre-Rotation, Witnesses & Cross-Host Portability**:
  - **Pre-rotation**: Commits hashes of future `nextKeyHashes` before activation (borrowed from KERI), preventing a stolen current key from permanently hijacking the DID.
  - **Witnesses**: Optional threshold co-signing network (note: `threshold` is encoded as a string in DID metadata per DID-Resolution rules and parsed to int by resolvers) that detects host equivocation/split-view attacks — analogous to C2SP `tlog-witness` / Sigsum / Tessera.
  - **Domain Portability**: If enabled at genesis, a controller can migrate `did.jsonl` to a new domain while retaining the same `SCID` and continuous verifiable history, plus `/whois` VP resolution for automated issuer accreditation chains.

## 4. Comparison Matrix: Decentralized Identity & Capability Standards (Late 2026)

| Standard / Method                   | Trust Anchor & Hosting                                              | Verifiable Key History & Rotation                                      | Selective Disclosure / Attenuation                            | Offline & Wasm / Android Fit                                   | Best Role in `developing-today/code`                                                |
| :---------------------------------- | :------------------------------------------------------------------ | :--------------------------------------------------------------------- | :------------------------------------------------------------ | :------------------------------------------------------------- | :---------------------------------------------------------------------------------- |
| **`did:webvh` v1.0 / v2.0-alpha**   | Static HTTPS `did.jsonl` (R2/Cloudflare Pages) + optional witnesses | Full hash-chained history + KERI pre-rotation + cross-host portability | N/A (identity layer; pair with SD-JWT or UCAN)                | High (cached `did.jsonl` verifies offline; pure Rust/Wasm)     | Canonical issuer & service identity for `launchpad`, `fleet`, and `id` orgs         |
| **`did:plc` (ATProto)**             | Centralized `plc.directory` server (72h recovery window)            | Signed operation log audited by directory                              | N/A (identity layer)                                          | Moderate (depends on `plc.directory` for updates/lookup)       | ATProto / Bluesky interop only; avoid as sole root for sovereign `id`               |
| **`did:web`**                       | Mutable HTTPS `did.json`                                            | None (silent rewrite on host/DNS compromise)                           | N/A                                                           | High (simple fetch), poor security for historical verification | Legacy fallback only; prefer `did:webvh` for new deployments                        |
| **RFC 9901 `SD-JWT+KB` / `SD-CWT`** | Issuer JWS/COSE + Holder `cnf` key binding                          | Relies on Issuer DID (`did:webvh`) + W3C Bitstring Status List         | Per-claim salted selective disclosure (recursive)             | Excellent (JSON/CBOR; Cloudflare Workers, Wasm, Android)       | Privacy-preserving user/device attestations & verifiable claims in `id`             |
| **UCAN 1.0**                        | `did:key` / Ed25519 / Varsig DAG-CBOR                               | Static key per delegation chain (short TTLs)                           | Cryptographic capability **attenuation** & offline delegation | Excellent (100% offline verification, zero network)            | Fine-grained P2P/local-first authorization in `id` & `fleet` (complement to SD-JWT) |
| **WebAuthn Level 3 PRF**            | Hardware authenticator / Passkey (CTAP 2.3)                         | Device-bound credential + PRF-derived symmetric keys                   | N/A (local key-wrapping & user presence)                      | Excellent (browsers, Android, desktop)                         | Protecting local Holder private keys used to sign `SD-JWT+KB` & UCANs               |

## 5. Concrete Recommendations for `developing-today/code`

1. **`pkgs/id` & `launchpad` Identity + Attestation Stack**:
   - Host service and organization DIDs as static **`did:webvh` `did.jsonl`** files on Cloudflare Pages / R2 (key management kept strictly offline/off-server, with pre-rotation enabled and optional C2SP/witness co-signing to prevent host equivocation).
   - Issue **RFC 9901 `SD-JWT+KB`** credentials for identity claims (email, org membership, role attestations) where holders selectively disclose claims to verifiers, while keeping **UCAN 1.0** for offline-delegable resource capabilities and **WebAuthn Level 3 PRF** for wrapping the Holder's device signing key.
2. **Verifier Hardening on Cloudflare Workers & `fleet`**:
   - Never blindly follow `vct` / `extends` URLs in `SD-JWT VC` verifiers: enforce a static issuer/schema allow-list, block RFC 1918 / link-local / metadata IPs, cap redirect + `extends` depth, and enforce strict `did:webvh` `versionTime` (`<= 5 min` skew) and sequential `versionId` checks.
3. **Binary/Constrained Protocols (`iroh` / `p2panda`)**:
   - Monitor **`draft-ietf-spice-sd-cwt`** (CBOR/COSE) for compact binary selective-disclosure tokens over Iroh QUIC streams where JSON/base64url overhead is undesirable.

## 6. Related Catalog Entries (Verified Siblings)

- [UCAN 1.0 Delegation & Invocation (2025–2026): DAG-CBOR, Varsig, Policy Attenuation, and Offline Capabilities](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
- [WebAuthn Level 3 (W3C Rec Aug 2026), CTAP 2.3, and FIDO2 PRF Extension for Local-First E2EE Key Wrapping](./webauthn-level-3-w3c-rec-aug-2026-ctap-23-and-fido2-prf-extension-for-local-first-e2ee-key-wrapping-in-id-and-launchpad-2026.md)
- [ATProto Sync v1.1, Tap, `did:plc`, and MST Verification (2025–2026)](./atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)
- [Trillian Tessera & C2SP `tlog-tiles`: Transparent Keyservers and Static Object Storage](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md)
- [Sigsum v2, C2SP `tlog-witness` v1.1, ML-DSA-44, and `tlog-tiles` vs. Reed](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)
- [Pubky Homeserver 0.20 & SDK (2026): Pkarr, Mainline DHT, Grant PoP Auth, and Credible Exit vs. Iroh, Willow, and ATProto](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md)

## 7. Primary Sources (Verified 2026-12-26)

| Source                                          | Verified Details                                                                                                                    | URL                                                                                                                     |
| :---------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------- |
| IETF RFC 9901 (Nov 2025)                        | Proposed Standard: Selective Disclosure for JWTs (`SD-JWT`, `SD-JWT+KB`, 128-bit salt, `sha-256`, `sd_hash`, recursive disclosures) | https://datatracker.ietf.org/doc/rfc9901/                                                                               |
| SD-JWT VC Deep Dive (Nov 14, 2026)              | Audit of `draft-ietf-oauth-sd-jwt-vc-26`: `vct`, key discovery, Section 7.1 private-issuer & unbounded `extends` fetch gaps         | https://dev.to/kanywst/sd-jwt-vc-deep-dive-vct-issuer-keys-type-metadata-and-the-urls-a-credential-makes-you-fetch-3igm |
| IETF `draft-ietf-spice-sd-cwt-08` (Jun 2026)    | Selective Disclosure CBOR Web Tokens (CBOR/COSE companion to RFC 9901)                                                              | https://www.ietf.org/archive/id/draft-ietf-spice-sd-cwt-08.html                                                         |
| DIF `did:webvh` v1.0 Specification              | `did.jsonl` hash-chained log, `versionId`, `versionTime` (`<= 5 min` skew), `updateKeys`, witnesses, `/whois`                       | https://identity.foundation/didwebvh/v1.0/                                                                              |
| DIF `did:webvh` v1.0 Announcement (Aug 7, 2025) | 3 implementations (incl. Affinidi Rust), SCID, off-server keygen, cross-host portability, DIF/ToIP recommendation                   | https://blog.identity.foundation/dif-celebrates-v1-0-release-of-did-webvh/                                              |
| DIF `did:webvh` v2.0-alpha Editors Draft        | Strict DID comparison & no-normalization rules (case-significant SCID/domain/path, uppercase percent-encoding)                      | https://identity.foundation/didwebvh/next/                                                                              |
| DID Methods Compared (Nov 5, 2026)              | W3C Bitstring Status List Rec (May 15, 2025), W3C DID Core 1.1 CR (Mar 5, 2026), `did:webvh` vs `did:plc`/`did:web`/`did:key`       | https://startwithidentity.com/guides/decentralized-identity/did-methods-compared/                                       |
| `docs.rs/sd_jwt`                                | Rust RFC 9901 implementation (`issuer`, `holder`, `disclosure`, `verifier`)                                                         | https://docs.rs/sd_jwt                                                                                                  |
