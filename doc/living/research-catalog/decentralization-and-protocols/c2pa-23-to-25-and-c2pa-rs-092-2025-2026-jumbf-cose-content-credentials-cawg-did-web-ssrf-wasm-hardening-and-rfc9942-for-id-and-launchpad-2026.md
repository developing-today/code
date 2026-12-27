# C2PA 2.3–2.5, `c2pa-rs` 0.92, and IETF SCITT / COSE Receipts (`RFC 9942` / `RFC 9943`, 2025–2026): JUMBF/COSE Content Credentials, `APSB26-163` (30 CVEs), CAWG `did:web` SSRF, and Wasm Hardening for `id` and `Launchpad`

- **Status:** active (Researched `2026-12-26`; next refresh `2027-06-26`)
- **Lane / Category:** Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Refs:** `#20785`
- **Primary Upstream:** [C2PA / Content Credentials Overview](https://en.wikipedia.org/wiki/Content_Credentials), [`contentauth/c2pa-rs` Changelog](https://github.com/contentauth/c2pa-rs/blob/main/CHANGELOG.md), [CAI SDK Changelog (`0.91`–`0.92`)](https://opensource.contentauthenticity.org/docs/sdk-repos/c2pa-rs/docs/changelog/), [Adobe `APSB26-163` Analysis (Safeguard Security, Oct 18, 2026)](https://safeguard.sh/resources/blog/adobe-content-credentials-sdk-apsb26-163-c2pa-30-cves), [IETF `RFC 9942`: COSE Receipts (June 2026)](https://www.rfc-editor.org/info/rfc9942/), [`draft-ietf-scitt-receipts-ccf-profile-07` (Dec 16, 2026)](https://datatracker.ietf.org/doc/draft-ietf-scitt-receipts-ccf-profile/), [`draft-ietf-scitt-receipts-mmr-profile-01` (Nov 29, 2026)](https://datatracker.ietf.org/doc/draft-ietf-scitt-receipts-mmr-profile/01/)

## 1. Executive Summary & Architectural Signal

Between 2025 and late 2026, cryptographic media and artifact provenance matured along two tightly coupled tracks: the **Coalition for Content Provenance and Authenticity (C2PA)** specification (advancing from `2.2` through `2.3`/`2.4` to **`2.5` on October 9, 2026**) and the **IETF Supply Chain Integrity, Transparency, and Trust (SCITT)** standards (**`RFC 9942` COSE Receipts** and **`RFC 9943` SCITT Architecture**, both published as IETF Proposed Standards in **June 2026**). Together, they establish a CBOR/COSE-based provenance envelope (JUMBF manifests + `COSE_Sign1` + verifiable transparency-log receipts) capable of binding authorship, edit history (`c2pa.actions` / ingredients), and transparency inclusion proofs directly into media, plain text, and structured assets.

At the same time, 2026 delivered a sobering operational stress test for C2PA's reference Rust SDK (`contentauth/c2pa-rs`):

1. **October 2026 `APSB26-163` Vulnerability Wave (30 CVEs):** Adobe's October 2026 bulletin disclosed **30 CVEs** across `c2pa-rs`, `c2patool`, and `@contentauth/c2pa-web`—most enabling attackers to make provenance validation pass when it should fail (including `CVE-2026-95632`). Fixed floors are **`c2pa >= 0.91.1`** (Sept 27, 2026), **`c2patool >= 0.28`**, and **`@contentauth/c2pa-web >= 0.15.3`** (Sept 30, 2026) ([Safeguard Security Analysis](https://safeguard.sh/resources/blog/adobe-content-credentials-sdk-apsb26-163-c2pa-30-cves)).
2. **Parser, Network, and 32-Bit Wasm Hardening in `c2pa-rs`:** Beyond `APSB26-163`, `c2pa-rs` patched a **CAWG `did:web` SSRF during post-validation (`CAI-10364` / `#2168`)**, **Zip-Slip path traversal in `from_archive` (`CAI-10286` / `#1721`)**, **unbound OCSP `certId` validation (`CAI-11829` / `#2273`)**, and a **32-bit Wasm integer overflow in PNG chunk hashing (`#2102`)**, alongside BMFF/RIFF/TIFF/GIF parser underflow and cyclic-IFD fixes ([`c2pa-rs` `CHANGELOG.md`](https://github.com/contentauth/c2pa-rs/blob/main/CHANGELOG.md)).
3. **Real-World Conformance & Capture-Authenticity Limits:** Although the C2PA Conformance Program launched publicly in October 2025 (deprecating the Interim Trust List on December 31, 2025), **zero dedicated cameras and zero desktop applications** had achieved full conformance compliance as of 2026, and in August 2026 researcher David Buchanan demonstrated that Android's C2PA implementation could be forged via root/software exploit ([Content Credentials](https://en.wikipedia.org/wiki/Content_Credentials)).

For **`developing-today/code`** (`id`, `Launchpad`, and `ROC Arcade`), the lesson is clear: C2PA (`c2pa >= 0.92.2`, v2 claims only) and **`RFC 9942` COSE Receipts** are strong, interoperable **signed-assertion and transparency-proof containers**, but untrusted C2PA validation must run **sandboxed with network/SSRF disabled** (never auto-resolving remote `did:web` or HTTP redirects on server-side Workers/edge), and C2PA signatures should be treated as **key-holder assertions**, not unforgeable "proof of physical reality."

## 2. 2025–2026 Standards & SDK Timeline

| Date | Standard / Release | Verified Milestone | Engineering Impact |
| --- | --- | --- | --- |
| Jun 4 – Dec 31, 2025 | C2PA Conformance Program | Soft launch (Jun 2025), full public launch (Oct 2025), Interim Trust List deprecated (Dec 31, 2025) | Shifted trust verification from interim vendor lists to formal C2PA Trust List governance |
| Jun 30, 2026 | [IETF `RFC 9942`](https://www.rfc-editor.org/info/rfc9942/) & `RFC 9943` | Published as IETF Proposed Standards: COSE Receipts (`receipts=394`, `vds=395`, `vdp=396`) and SCITT Architecture | Standardized compact CBOR/COSE Merkle inclusion & consistency proofs independent of JSON/Sigstore |
| Aug 2026 | Android C2PA Forgery Demo | David Buchanan demonstrated Android C2PA forgery via software/root exploit | Confirmed that client-side C2PA signing without hardened hardware TEE/RATS attestation can be spoofed |
| Sep 26–30, 2026 | `c2pa 0.91.1` / `@contentauth/c2pa-web 0.15.3` | Security fixes landed on crates.io (`c2pa` ~1.15M 90-day downloads) and npm prior to `APSB26-163` | Minimum safe dependency floors for Rust and Wasm consumers |
| Oct 9, 2026 | C2PA Spec `2.5` | Latest C2PA specification release (following `2.2` -> `2.3` -> `2.4` in Apr 2026) | Refined allowed-list trust rules (`13.4.3`), v2 claim structure, and asset-handler placement rules |
| Oct 18, 2026 | [Adobe `APSB26-163`](https://safeguard.sh/resources/blog/adobe-content-credentials-sdk-apsb26-163-c2pa-30-cves) | Disclosed 30 CVEs in `c2pa-rs`, `c2patool`, and `c2pa-web` (incl. `CVE-2026-95632` verification bypass) | Required re-validation of any media auto-trusted by older SDK versions |
| Nov – Dec 2026 | [`c2pa-rs 0.92.0`–`0.92.2`](https://opensource.contentauthenticity.org/docs/sdk-repos/c2pa-rs/docs/changelog/) & [`c2pa-attacks`](https://github.com/contentauth/c2pa-attacks) | Rust `1.96+` floor (`0.92.2`), C2PA `2.5` fixes (`#3094`), plain-text (`#2494`) & structured-text (`#2283`) handlers, CAWG `cawg.metadata` Schema.org JSON-LD; **deprecated v1 claim signing** (removal in `0.93.0`, mid-Jan 2027) | Clean v2-only signing cutoff and explicit security testing harness (`c2pa-attacks`) |
| Nov 29 – Dec 16, 2026 | [SCITT MMR (`-01`)](https://datatracker.ietf.org/doc/draft-ietf-scitt-receipts-mmr-profile/01/) & [CCF (`-07`)](https://datatracker.ietf.org/doc/draft-ietf-scitt-receipts-ccf-profile/) Profiles | Active IETF SCITT profiles for Merkle Mountain Ranges and Confidential Consortium Framework (IESG evaluation) | Extends `RFC 9942` beyond RFC 9162 binary Merkle trees to MMRs and TEE-backed ledgers |

## 3. Protocol Architecture & Standards Breakdown

### 3.1 C2PA Manifest Store (JUMBF + CBOR/COSE + Hard/Soft Bindings)

A C2PA Content Credential embeds (or references remotely via `.c2pa` sidecar) a **JUMBF** (`ISO/IEC 19566-5`) superbox containing one or more **Manifests**:

1. **Assertions:** CBOR/JSON claims describing provenance—`c2pa.hash.data` / `c2pa.hash.bmff` (hard cryptographic bindings over byte ranges or MP4/BMFF Merkle boxes), `c2pa.actions` (created, edited, transcoded, AI-generated digital source types), `c2pa.ingredient` (parent manifests forming a DAG), and **CAWG** (`cawg.identity` / `cawg.metadata`) creator identity assertions.
2. **Claim (v2):** A CBOR structure hashing every assertion URI and digest. Starting in `c2pa-rs 0.92.0`, **v1 claim signing is deprecated** and scheduled for removal in **`0.93.0` (mid-January 2027)**; reading/validating legacy v1 claims remains supported.
3. **Signature (`COSE_Sign1`):** An X.509 certificate chain (checked against a C2PA Trust List and OCSP/RFC 3161 TSA timestamp) signing the claim.
4. **Asset Handlers:** Format-specific parsers for JPEG, PNG, WebP, GIF, TIFF, SVG, JPEG XL (`#1870`), MP4/BMFF, RIFF/WAV, PDF, plus new **plain-text (`#2494`)** and **experimental structured-text (`#2283`)** handlers in `c2pa-rs 0.91+` (note: generic XML/SVG fallback was tightened so XML-based formats require explicit spec-compliant placement handlers).

### 3.2 IETF `RFC 9942` (COSE Receipts) & `RFC 9943` (SCITT)

Published in June 2026, **`RFC 9942`** standardizes how any Verifiable Data Structure (VDS)—such as an `RFC 9162` binary Merkle tree, a Merkle Mountain Range (`draft-ietf-scitt-receipts-mmr-profile`), or a CCF ledger (`draft-ietf-scitt-receipts-ccf-profile`)—issues compact, offline-verifiable transparency receipts inside standard COSE envelopes ([`RFC 9942`](https://www.rfc-editor.org/info/rfc9942/)):

- **Three COSE Header Parameters:**
  - `394` (`receipts`): array of one or more COSE Receipts attached to an unprotected header of a signed statement.
  - `395` (`vds`, protected header): IANA-registered integer identifying the Verifiable Data Structure algorithm and its bound hash function (e.g., `RFC 9162` SHA-256; draft extensions add SHA-384/SHA-512).
  - `396` (`vdp`, unprotected header): map of Verifiable Data Structure Proofs organized by Proof Type (inclusion proof, consistency proof, disclosure proof).
- **Two-Step Inclusion Verification:** The verifier first computes the candidate Merkle root by applying the inclusion proof to the candidate entry bytes (never trusting an entry digest copied from the receipt), then verifies the transparency service's `COSE_Sign1` signature over that computed root.
- **Privacy Caveat:** Both the CCF and MMR profile drafts warn that inclusion-proof metadata (`internal-transaction-hash`, `revealable-evidence`, or `ts-leaf-data`) is exposed to any verifier—confidential payloads must never be placed directly in transparency leaf fields.

### 3.3 Comparing C2PA + `RFC 9942` Against Our Existing Provenance & Transparency Stack

| Dimension | C2PA `2.5` (`c2pa-rs 0.92`) | `RFC 9942` COSE Receipts (SCITT) | Sigstore / Rekor v2 / Tessera (`c2sp tlog-tiles`) | DASL / MASL + `RFC 9421` / `FEP-8b32` |
| --- | --- | --- | --- | --- |
| **Primary Target** | Media, PDF, text, AI-generated & edited assets | Generic CBOR/COSE signed statements in VDS logs | Software artifacts, containers, Nix cache attestations | Content-addressed web bundles & HTTP/ActivityPub objects |
| **Wire Format** | JUMBF + CBOR + `COSE_Sign1` + X.509 | `COSE_Sign1` + CBOR (`394`/`395`/`396`) | JSON / Protobuf bundles + `tlog-tiles` | DAG-CBOR / CAR / HTTP headers |
| **Trust Model** | X.509 Trust Lists + optional CAWG `did:web` + TSA | Transparency Service key + Merkle inclusion/consistency | Fulcio OIDC + Rekor v2 / Sigsum witnesses | Direct public keys / DIDs / CID self-certification |
| **Offline Verification** | Partial (OCSP/remote manifests/CAWG `did:web` want network unless stapled) | Full (once receipt is stapled and log key pinned) | Full (with offline bundle + witness checkpoints) | Full (CID-first self-certifying) |
| **Parser Attack Surface** | High (complex multi-container BMFF/PNG/TIFF/ZIP/JUMBF) | Low (strict CBOR + Merkle hash path) | Low-to-moderate (JSON/Protobuf + Merkle tiles) | Low (strict DRISL/CBOR) |

## 4. Security Analysis, Failure Modes & Performance

### 4.1 Real-World Failure Modes Surfaced in 2025–2026

1. **False-Positive Validation Bypasses (`APSB26-163`, 30 CVEs):** Most of the 30 CVEs disclosed in October 2026 allowed crafted files to pass C2PA verification when they should have failed (`CVE-2026-95632`). Any system that automatically granted trust badges or skipped moderation based on `c2pa < 0.91.1` must re-validate stored assets ([Safeguard Security](https://safeguard.sh/resources/blog/adobe-content-credentials-sdk-apsb26-163-c2pa-30-cves)).
2. **Server-Side Request Forgery (`CAI-10364` / `#2168`) & Redirects (`#1907`):** Validating CAWG `did:web` identity assertions or remote manifest URLs triggers outbound HTTPS fetches from the verifier. `c2pa-rs` fixed SSRF in CAWG `did:web` post-validation and disabled HTTP redirects in restricted networking, but production verifiers must still explicitly disable or allowlist outbound resolvers.
3. **Container Parser Exhaustion & 32-Bit Wasm Overflows:** Untrusted media containers repeatedly hit integer underflows/overflows (BMFF UUID boxes `#2097`, `DataMap` offsets `#2263`, GIF XMP `#2099`, 32-bit Wasm PNG chunk hashing `#2102`), memory exhaustion via forged RIFF sizes (`#2053`), cyclic TIFF IFDs (`#2068`), deeply nested BMFF boxes (`#1717`), and Zip-Slip in `from_archive` (`CAI-10286` / `#1721`).
4. **OCSP Cert-Binding & Redaction Pitfalls:** Unbound OCSP responses (`CAI-11829` / `#2273`) and stale thumbnails surviving redaction (`#2107`) show why revocation and redaction checks cannot be treated as boilerplate.
5. **Trust-List Centralization & Capture-Authenticity Myth:** Relying solely on C2PA Trust Lists centralizes gatekeeping (which C2PA's own Harms Modeling flags as a free-speech and privacy hazard), while the August 2026 Android forgery demo and lack of Conformance-Program-compliant cameras prove that a valid C2PA signature attests only that *a private key signed the bytes*, not that an uncompromised lens captured reality.

### 4.2 Performance & Streaming Improvements in `c2pa-rs`

Recent `c2pa-rs` releases eliminated major memory bottlenecks for large media files by streaming PNG, JPEG, and RIFF placeholder chunk computation instead of buffering entire files in RAM (`#2154`, `#2155`, `#2159`, `#1967`, `#1970`), sharing `reqwest` HTTP clients (`#2152`), storing `Context` behind `Arc` for concurrent multi-threaded validation (`#1680`), and making `Builder::sign_async` `Send` for Tokio runtimes (`#1846`).

## 5. Cross-Platform, Wasm, Android & Cloudflare Implications

- **Wasm (`wasm32`) & Cloudflare Workers:** Because 32-bit `usize` arithmetic triggered a real PNG hashing overflow (`#2102`) and full container parsing of untrusted uploads is CPU/memory-intensive, run `c2pa-rs` (`>= 0.92.2`) verification inside **isolated browser Web Workers** or dedicated **sandboxed Wasm/micro-VM workers** rather than directly inside hot Cloudflare Worker request handlers. Always disable remote manifest and CAWG `did:web` network fetching on edge verifiers to eliminate SSRF.
- **Android (`id` Mobile):** Do not treat Android client-side C2PA signing as tamper-proof capture proof (per the August 2026 forgery result). Instead, pair user-keyed signatures (`id` identity keys / WebAuthn PRF) with **C2PA v2 claims** or **`RFC 9942` COSE Receipts** when exporting verifiable user-authored assets, clearly labeling them as *author-signed* rather than *hardware-capture-certified*.
- **Rust Toolchain & `c2pa-attacks` CI Gate:** `c2pa-rs 0.92.2` requires **Rust `1.96+`** (aligned with our workspace's `Rust 1.100+` baseline). Use [`contentauth/c2pa-attacks`](https://github.com/contentauth/c2pa-attacks) in CI to fuzz and test metadata/CA injection handling if `id` or `Launchpad` displays C2PA badges.

## 6. Concrete Relevance to `developing-today/code`

1. **`id` (Verified Exports & Local-First Provenance):** Rather than replacing content-addressed [BLAKE3/Bao-tree](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md) or [DASL/MASL](./dasl-masl-stabilising-nov-2026-self-certified-web-bundles-http-headers-and-car-vs-webxdc-for-id-and-roc-arcade-2026.md) hashes, use **C2PA v2 (`c2pa >= 0.92.2`)** strictly at the *interoperability export boundary* (when exporting images, audio, or plain/structured text to external platforms that understand Content Credentials) and use **`RFC 9942` COSE Receipts** when stapling transparency-log inclusion proofs from [Tessera / `tlog-tiles`](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md) or [Sigsum v2](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md) into CBOR/COSE objects.
2. **`Launchpad` & Cloudflare R2 Media Ingestion:** If `Launchpad` inspects or strips/preserves Content Credentials on uploaded media, enforce a strict minimum floor of `c2pa >= 0.92.2`, configure `Context` with **network/SSRF resolvers disabled**, reject v1 claim signing, and isolate verification outside privileged API processes.
3. **`ROC Arcade` Asset Bundles:** Keep `ROC Arcade` cartridge integrity on compact, zero-SSRF CID/BLAKE3/MASL manifests rather than JUMBF/C2PA; reserve C2PA strictly for optional creator-exported media previews.

## 7. Related Catalog Entries & Newly Queued Follow-Ups

- **Related Existing Articles:**
  - [Sigstore Rekor v2, Cosign v3, TUF & `sigstore-rs` (Tessera `tlog-tiles` & `RFC 3161`)](./sigstore-rekor-v2-cosign-v3-tuf-and-sigstore-rs-2025-2026-tessera-tlog-tiles-rfc3161-tsa-bundles-wasm-drop-and-olpc-canonical-json-for-id-launchpad-and-nix-cache-2026.md)
  - [Trillian Tessera & C2SP `tlog-tiles` on Static Object Storage](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md)
  - [Sigsum v2, C2SP `tlog-witness` v1.1 & ML-DSA-44](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)
  - [DASL / MASL Self-Certified Web Bundles vs. WebXDC](./dasl-masl-stabilising-nov-2026-self-certified-web-bundles-http-headers-and-car-vs-webxdc-for-id-and-roc-arcade-2026.md)
  - [SD-JWT (`RFC 9901`), SD-CWT & `did:webvh` vs. `did:plc` and UCAN](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md)
  - [`RFC 9421` HTTP Message Signatures, `FEP-8b32` & Fedify 2.3.17](./rfc-9421-http-message-signatures-fep-8b32-object-integrity-proofs-and-fedify-2317-cloudflare-workers-web-bot-auth-and-mldsa-for-id-and-launchpad-2026.md)
  - [BLAKE3 `1.8.0`–`1.8.9` & `bao-tree` Verified Streaming](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
- **Newly Queued Research Candidates (Lane 2):**
  1. **IETF RATS (`RFC 9334`), Entity Attestation Token (`RFC 9711` EAT), and CoRIM (`draft-ietf-rats-corim-11`)** for hardware/TEE remote attestation (AMD SEV-SNP / Intel TDX / Android Key Attestation) vs. software signing.
  2. **OAuth 2.0 DPoP (`RFC 9449`), Client ID Metadata Documents (`draft-ietf-oauth-client-id-metadata-document`), and GNAP (`RFC 9635`)** for decentralized proof-of-possession auth in `id`, `Launchpad`, ATProto, and MCP.
  3. **W3C Verifiable Credentials Data Model `2.0` & BBS Unlinkable Selective-Disclosure Signatures (`bbs-2023` / `draft-irtf-cfrg-bbs-signatures`)** vs. `SD-JWT` (`RFC 9901`) and `SD-CWT`.
  4. **FIDO Credential Exchange Protocol (`CXP`) & Format (`CXF`)** for portable, encrypted passkey/identity migration across local-first wallets and `id`.
