# OpenID4VP 1.0, OpenID4VCI 1.0, HAIP 1.0 & W3C Digital Credentials API (2025–2026): DCQL, Browser/Android Credential Manager Mediation, and Cross-Device Phishing Resistance for `id` & `launchpad`

- **Catalog lane**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Status**: Verified primary-source dossier (`2026-12-27`)
- **Upstream specifications**: [OpenID4VP 1.0 Final](https://openid.net/specs/openid-4-verifiable-presentations-1_0.html) (July 9, 2025), [OpenID4VCI 1.0 Final](https://openid.net/specs/openid-4-verifiable-credential-issuance-1_0.html) (Sept 16, 2025), [OpenID4VC HAIP 1.0 Final](https://openid.net/specs/openid4vc-high-assurance-interoperability-profile-1_0.html) (Dec 2025), [OpenID Conformance & Self-Certification](https://openid.net/openid4vp-and-openid4vci-conformance-tests-are-complete-and-open-for-self-certification/) (Aug 7, 2026), [W3C Digital Credentials API](https://www.w3.org/TR/digital-credentials/) (Working Draft, Dec 4, 2026)
- **Primary relevance**: Completing the end-to-end verifiable identity transport layer for `id` (native Android wallet/verifier + local-first identity) and `launchpad` (web relying party) on top of [W3C Verifiable Credentials 2.0](./w3c-verifiable-credentials-20-2025-2026-data-integrity-11-bbs-unlinkable-proofs-bitstring-status-list-pq-cryptosuites-and-vc-jose-cose-vs-sd-jwt-and-ucan-for-id-2026.md), [SD-JWT RFC 9901 & `did:webvh`](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md), and [WebAuthn Level 3](./webauthn-level-3-w3c-rec-aug-2026-ctap-23-and-fido2-prf-extension-for-local-first-e2ee-key-wrapping-in-id-and-launchpad-2026.md).

## 1. Executive Summary

While credential formats ([W3C VC 2.0](./w3c-verifiable-credentials-20-2025-2026-data-integrity-11-bbs-unlinkable-proofs-bitstring-status-list-pq-cryptosuites-and-vc-jose-cose-vs-sd-jwt-and-ucan-for-id-2026.md), [IETF SD-JWT VC](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md), ISO 18013-5 mdoc) define *what* a signed claim looks like, real-world adoption historically stalled at the **wallet-to-verifier transport layer**: fragile custom URI schemes (`openid4vp://`), QR-code phishing/relay attacks, and incompatible query languages.

Between July 2025 and December 2026, three coordinated standardization milestones closed that gap:

1. **Finalized OpenID4VC 1.0 Trilogy + Self-Certification**: **OpenID4VP 1.0** (July 9, 2025), **OpenID4VCI 1.0** (Sept 16, 2025), and **HAIP 1.0** (Dec 2025, after a 98% interop pass rate) all reached Final status, and the OpenID Foundation completed and opened full **self-certification conformance suites** for both protocols with HAIP 1.0 on **August 7, 2026** ([OIDF 2025 Year in Review](https://openid.net/wp-content/uploads/2026/04/OIDF_2025_Year_in_Review-1.pdf), [OIDF Aug 2026 announcement](https://openid.net/openid4vp-and-openid4vci-conformance-tests-are-complete-and-open-for-self-certification/)).
2. **DCQL Replaces Presentation Exchange**: OpenID4VP 1.0 standardized the **Digital Credentials Query Language (DCQL)** and **Claims Path Pointer** for requesting selective claims across JSON-based (`SD-JWT VC`, W3C VCDM) and CBOR-based (`ISO mdoc`) credentials in a single transaction ([OpenID4VP 1.0](https://openid.net/specs/openid-4-verifiable-presentations-1_0.html)).
3. **Browser & OS Mediation via W3C Digital Credentials API**: Rather than bouncing users through hijackable custom URL schemes, OpenID4VP 1.0 **Appendix A** runs directly over the **W3C Digital Credentials API** (`navigator.credentials.get({ digital })`), enabling platform-mediated wallet selection, origin binding, and cross-device proximity checks ([W3C Digital Credentials WD, Dec 4, 2026](https://www.w3.org/TR/digital-credentials/)).

**Critical 2026 platform caveat**: Shipping implementations diverge sharply between Android/Chrome and iOS/Safari. Chrome + **Android Credential Manager** supports **OpenID4VP** and `org-iso-mdoc` with an **open third-party wallet chooser** plus a native Android `DigitalCredential` verifier API, whereas Safari/iOS currently restricts the DC API to **`org-iso-mdoc` only**, gates credential types to an Apple-controlled set inside WebKit, and lacks a native app-to-app verifier API ([iGrant.io DC API Overview, Nov 2026](https://docs.igrant.io/docs/openID4vc-dcapi-overview/)).

## 2. Standards Timeline & Specification Stack (2025–2026)

| Date | Milestone | Key Normative Change | Primary Source |
| :--- | :--- | :--- | :--- |
| 2025-07-09 | **OpenID4VP 1.0 Final** | `vp_token` response type, DCQL + Claims Path Pointer, `direct_post` / `direct_post.jwt`, Client Identifier Prefixes, Appendix A (DC API) | [`openid.net/specs/openid-4-verifiable-presentations-1_0.html`](https://openid.net/specs/openid-4-verifiable-presentations-1_0.html) |
| 2025-09-16 | **OpenID4VCI 1.0 Final** | OAuth-protected issuance API: Auth Code & Pre-Authorized Code flows, Nonce, Batch & Deferred Credential endpoints, Wallet/Key Attestation | [`openid.net/specs/openid-4-verifiable-credential-issuance-1_0.html`](https://openid.net/specs/openid-4-verifiable-credential-issuance-1_0.html) |
| 2025-11 | **W3C TPAC DC API Pivot** | Removed open protocol registry from W3C DC API in favor of fixed spec-named protocols (`OpenID4VP`, `OpenID4VCI`, `ISO 18013-7 Annex C`) | [`docs.igrant.io/docs/openID4vc-dcapi-overview/`](https://docs.igrant.io/docs/openID4vc-dcapi-overview/) |
| 2025-12 | **HAIP 1.0 Final** | High-assurance security baseline (98% Nov 2025 interop pass rate): FAPI 2.0, DPoP, mandatory DCQL, ephemeral ECDH-ES JWE, `dc_api.jwt` | [`openid.net/specs/openid4vc-high-assurance-interoperability-profile-1_0.html`](https://openid.net/specs/openid4vc-high-assurance-interoperability-profile-1_0.html) |
| 2026-02-26 | **OIDF Self-Certification Launch** | Initial OpenID4VP 1.0 + OpenID4VCI 1.0 + HAIP 1.0 self-certification rollout | [`openid.net` Feb 2026 launch](https://openid.net/openid-for-verifiable-credential-self-certification-to-launch-feb-2026/) |
| 2026-08-07 | **Full Conformance Suites Complete** | OpenID4VP + HAIP and OpenID4VCI + HAIP conformance suites finalized and open for self-certification | [`openid.net` Aug 7, 2026](https://openid.net/openid4vp-and-openid4vci-conformance-tests-are-complete-and-open-for-self-certification/) |
| 2026-12-04 | **W3C Digital Credentials WD** | Recommendation-track Working Draft covering both presentation and issuance mediation, privacy guardrails, and proximity checks | [`w3.org/TR/digital-credentials/`](https://www.w3.org/TR/digital-credentials/) |

## 3. Protocol Architecture & HAIP 1.0 Security Requirements

### 3.1 OpenID4VP 1.0 & DCQL
OpenID4VP 1.0 layers verifiable presentation directly onto OAuth 2.0 (`RFC 6749`) via a new `response_type=vp_token`, allowing a verifier to request one or more credentials (potentially in mixed formats — W3C VCDM, ISO mdoc, and IETF SD-JWT VC) in a single transaction, optionally combined with OAuth access token issuance or `SIOPv2` ([OpenID4VP 1.0](https://openid.net/specs/openid-4-verifiable-presentations-1_0.html)).

- **DCQL (Digital Credentials Query Language)**: Replaces verbose JSON-Schema Presentation Exchange definitions with compact credential queries, credential-set alternatives, `trusted_authorities` filters (such as X.509 Authority Key Identifier `aki` lists bridging ISO mDL VICAL and ETSI Trusted Lists), and **Claims Path Pointers** that address JSON claims or ISO mdoc namespaces cleanly.
- **Transport modes**: Supports same-device HTTPS redirects, cross-device `direct_post` / encrypted `direct_post.jwt` HTTP POST responses (avoiding URL length limits), and **Appendix A** native browser mediation via `dc_api.jwt`.

### 3.2 OpenID4VCI 1.0 Issuance Lifecycle
OpenID4VCI 1.0 standardizes wallet-to-issuer credential provisioning over OAuth 2.0 ([OpenID4VCI 1.0](https://openid.net/specs/openid-4-verifiable-credential-issuance-1_0.html)):

- **Flows**: Supports both **Authorization Code Flow** (mandatory under HAIP 1.0) and **Pre-Authorized Code Flow** (with transaction-code phishing protections).
- **Operational endpoints**: Credential Offer (`credential_offer` / `credential_offer_uri`), **Nonce Endpoint** (fresh proof-of-possession nonces), **Credential Endpoint** (single or **Batch Credential Issuance** for unlinkable one-time credentials), **Deferred Credential Endpoint** (async manual/KYC approval), and **Notification Endpoint** (wallet acceptance/failure telemetry).
- **Cryptographic holder binding**: Binds issued credentials to hardware-backed wallet keys (e.g., Android StrongBox / Keystore or WebAuthn keys) with optional Wallet Attestation and Key Attestation.

### 3.3 HAIP 1.0 Mandatory Security Floor
Because OpenID4VP and OpenID4VCI are extensible frameworks, **HAIP 1.0** locks down the exact cryptographic profile required for high-assurance interoperability ([HAIP 1.0](https://openid.net/specs/openid4vc-high-assurance-interoperability-profile-1_0.html)):

1. **Credential format floor**: Must support **IETF SD-JWT VC** and/or **ISO mdoc**.
2. **Issuance hardening (FAPI 2.0)**: Must enforce PKCE `S256` (`RFC 7636`), Pushed Authorization Requests (`RFC 9126`), `iss` authorization response parameter (`RFC 9207`), and **DPoP sender-constrained tokens** (`RFC 9449`).
3. **Presentation encryption & verifier identity**: Must use **DCQL**, `x509_hash` Client Identifier Prefix for signed requests (no self-signed certificates; trust anchor omitted from `x5c`), **ephemeral per-request encryption public keys** (`ECDH-ES` on P-256 with `A128GCM`/`A256GCM` JWE), and `aki` Trusted Authority Queries.
4. **No custom URL schemes over DC API**: When invoking a wallet via the W3C Digital Credentials API, **Custom URL schemes MUST NOT be used**; implementations must use `response_mode=dc_api.jwt` and OpenID4VP Annex A.

## 4. Browser, Android & iOS Mediation Asymmetry (Late 2026)

| Platform / Runtime | Supported DC API Protocols | Wallet / Provider Model | Native App Verifier Support | Practical Impact for `id` & `launchpad` |
| :--- | :--- | :--- | :--- | :--- |
| **Chrome (Android & Desktop)** | **OpenID4VP** + `org-iso-mdoc` | Open **Android Credential Manager** chooser (any installed wallet app can register) | **Yes** — native Android `DigitalCredential` API (no browser needed) | `id` on Android can act as both a **registered wallet provider** and a **native OpenID4VP verifier** |
| **Safari (iOS, iPadOS, macOS)** | **`org-iso-mdoc` only** (ISO 18013-7 Annex C) | Apple-controlled credential set; no open third-party provider chooser exposed to web | **No** — web/WebKit only (native apps can provide, not verify without web view) | `launchpad` web verifiers cannot send one uniform DC API payload; must branch per platform or fall back to cross-device QR + `direct_post.jwt` |
| **W3C DC API Spec (Dec 2026 WD)** | Fixed set: `OpenID4VP`, `OpenID4VCI`, `ISO 18013-7 Annex C` | Platform-mediated picker; hides wallet/credential availability until user consents | Delegated to OS platform APIs | Eliminates custom-scheme hijacking and silent wallet fingerprinting |

Sources: [W3C Digital Credentials WD](https://www.w3.org/TR/digital-credentials/), [iGrant.io DC API Overview](https://docs.igrant.io/docs/openID4vc-dcapi-overview/), [Chrome I/O 2026 Web Identity](https://developer.chrome.com/blog/io26-web-identity).

## 5. Failure Modes, Privacy Risks & Trade-Offs vs. UCAN / Biscuit

1. **Cross-device phishing & session fixation**: Without proximity binding (BLE/CTAP hybrid transport in the DC API), QR-code cross-device OpenID4VP flows remain vulnerable to real-time relay phishing where an attacker proxies a victim's QR code onto a lookalike site. Always prefer DC API mediation when available and bind verifier `client_id` (`x509_hash`) + `origin` + fresh nonces.
2. **Correlation via static credentials or batch starvation**: Presenting the same SD-JWT VC across multiple verifiers leaks a static issuer signature unless the wallet requests **batch-issued one-time credentials** via OpenID4VCI 1.0 or uses unlinkable BBS proofs ([W3C VC 2.0 dossier](./w3c-verifiable-credentials-20-2025-2026-data-integrity-11-bbs-unlinkable-proofs-bitstring-status-list-pq-cryptosuites-and-vc-jose-cose-vs-sd-jwt-and-ucan-for-id-2026.md)).
3. **Draft API churn in W3C DC API**: The request schema already broke once (migrating from `providers` to `requests` and dropping the open protocol registry at TPAC Nov 2025). Wrap DC API calls behind a thin adapter in `launchpad`.
4. **OpenID4VP/VCI vs. UCAN 1.0 / Biscuit**: OpenID4VP/VCI + HAIP 1.0 is built for **external identity attestations** (government IDs, org memberships, age/KYC proofs) with interactive user consent and X.509/OIDF trust anchors. For **offline, attenuable service-to-service or P2P delegation** inside `id` and `fleet`, keep [UCAN 1.0](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md) or [Biscuit](./biscuit-auth-datalog-offline-capabilities-rust-wasm-2026.md) rather than forcing OAuth/HAIP round-trips onto P2P RPCs.

## 6. Concrete Recommendations for `id` & `launchpad`

1. **Register `id` (Android) with Android Credential Manager's `DigitalCredential` API**: Because Android exposes an open OpenID4VP provider chooser and native verifier API, `id` can ship a standards-compliant local-first SD-JWT VC wallet that integrates directly with Chrome and native Android apps without fragile `openid4vp://` custom URI schemes.
2. **Target HAIP 1.0 + SD-JWT VC (`RFC 9901`) as the default profile**: Implement DCQL + `direct_post.jwt` / `dc_api.jwt` (ECDH-ES P-256 + A256GCM) + FAPI 2.0 / DPoP issuance, and validate against the August 2026 OpenID Foundation self-certification suite before production launch.
3. **Build platform-branching transport in `launchpad`**: Detect Chrome/Android DC API for same-device `OpenID4VP` (`dc_api.jwt`), and fall back gracefully to cross-device QR (`direct_post.jwt`) on Safari/iOS until WebKit supports OpenID4VP and open third-party wallet choosers.
4. **Pair hardware-backed holder keys with WebAuthn Level 3 PRF / OPAQUE recovery**: Keep wallet signing keys non-exportable in Android Keystore / OS secure enclaves while using [WebAuthn Level 3 PRF](./webauthn-level-3-w3c-rec-aug-2026-ctap-23-and-fido2-prf-extension-for-local-first-e2ee-key-wrapping-in-id-and-launchpad-2026.md) and [OPAQUE RFC 9807](./opaque-rfc-9807-and-opaque-ke-40-to-50-pre-2025-2026-apake-sigma-i-rustsec-2026-0387-ml-kem-wasm-and-digital-locker-recovery-with-webauthn-prf-for-id-and-launchpad-2026.md) for encrypted backup of credential metadata.

## 7. Related Catalog Entries

- [W3C Verifiable Credentials 2.0 (2025–2026): Data Integrity 1.1, BBS Unlinkable Proofs, Bitstring Status List & PQ Cryptosuites](./w3c-verifiable-credentials-20-2025-2026-data-integrity-11-bbs-unlinkable-proofs-bitstring-status-list-pq-cryptosuites-and-vc-jose-cose-vs-sd-jwt-and-ucan-for-id-2026.md)
- [SD-JWT (`RFC 9901`), SD-CWT, and `did:webvh` (`1.0` to `2.0-alpha`, 2025–2026)](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md)
- [WebAuthn Level 3 (W3C Rec Aug 2026), CTAP 2.3, and FIDO2 PRF Extension for Local-First E2EE Key Wrapping](./webauthn-level-3-w3c-rec-aug-2026-ctap-23-and-fido2-prf-extension-for-local-first-e2ee-key-wrapping-in-id-and-launchpad-2026.md)
- [UCAN 1.0 Delegation & Invocation (2025–2026): DAG-CBOR, Varsig, Policy Attenuation, and Offline Capabilities](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
- [Biscuit Auth: Datalog Offline Capabilities in Rust & Wasm (2026)](./biscuit-auth-datalog-offline-capabilities-rust-wasm-2026.md)
- [OPAQUE (`RFC 9807`) & `opaque-ke` (`4.0`–`5.0-pre`, 2025–2026): aPAKE, ML-KEM, and Digital Locker Recovery with WebAuthn PRF](./opaque-rfc-9807-and-opaque-ke-40-to-50-pre-2025-2026-apake-sigma-i-rustsec-2026-0387-ml-kem-wasm-and-digital-locker-recovery-with-webauthn-prf-for-id-and-launchpad-2026.md)
