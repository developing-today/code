# W3C Linked Web Storage (LWS) Protocol 1.0 (Dec 2026): Solid Protocol Evolution, Modular Authn Suites (`OIDC`/`SAML`/`SSI-CID`), Touchstone Conformance, and Comparison vs. Willow, Pubky & ATProto for `id`

- **Catalog lane**: Decentralization & Protocols (`research-library-lane2`)
- **Batch**: `research-library-lane2-b153-v1`
- **Researched**: 2026-12-28
- **Tracking references**: `Refs #20785`
- **Status**: Living research catalog entry (December 2026 W3C Working Draft & recharter baseline)

## Executive Summary

The **W3C Linked Web Storage (LWS) Protocol 1.0** ([W3C TR `lws10-core`](https://www.w3.org/TR/lws10-core/), Working Draft published **December 18, 2026**) is the formal W3C Recommendation-track standardization of the **Solid Protocol** (`0.11.0`, incubated since 2018). On **December 14, 2026**, W3C approved the **rechartered LWS Working Group** through **December 13, 2028** (targeting Recommendation completion in Q2 2028; chaired by Aaron Coburn of Inrupt, Eric Prud'hommeaux, and Laurens Debackere) ([LWS WG Charter](https://w3c.github.io/lws-wg-charter/)).

Where legacy Solid struggled with bespoke `Solid-OIDC` / WebID complexity, LWS 1.0 deliberately decouples **storage REST semantics** from **pluggable authentication suites**—publishing three separate W3C Working Drafts (`lws10-authn-openid`, `lws10-authn-saml`, and `lws10-authn-ssi-cid`) alongside an emerging conformance harness (Touchstone + `lws-test-suite`) ([Linked Web Storage Info](https://linkedwebstorage.com/)).

For **`developing-today/code`** (`id`, `Launchpad`, `Super`, and `Fleet`), LWS 1.0 is an important HTTP/REST personal-data-pod reference point, but **not** a replacement for our local-first/P2P sync core:

1. **Decoupled storage vs. identity is the right boundary**: LWS's split between `lws10-core` and three authn suites (including `lws10-authn-ssi-cid` for self-signed client identity tokens) mirrors `id`'s separation of cryptographic identity from storage backends.
2. **HTTP Pod REST lacks offline-first CRDT/range-reconciliation primitives**: Unlike **Willow / Iroh** (capability-scoped range-based set reconciliation over QUIC) or **Automerge / Loro** (offline-first CRDTs), LWS 1.0 is fundamentally an online HTTP/REST resource-storage protocol with server-enforced ACLs (WAC/ACP) and no built-in offline merge semantics.

## 1. History, Charter Timeline & Specification Suite (2024–2028)

| Milestone / Spec                                   | Status & Date                                             | Scope & Significance                                                                                                                        | Primary Source                                                               |
| :------------------------------------------------- | :-------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------- |
| **Initial LWS WG Charter**                         | Sep 9, 2024 – Sep 8, 2026 (extended to Jan 8, 2027)       | Adopted Solid Protocol `0.11.0` and compared against Fedora API `1.0` to bring user-controlled personal storage to W3C Recommendation track | [2024 LWS Charter](https://www.w3.org/2024/09/linked-web-storage-wg-charter) |
| **LWS WG Recharter**                               | Approved **Dec 14, 2026** (runs through **Dec 13, 2028**) | Extends standardization through Q2 2028 completion across core storage, threat model (RFC 3552), and three modular authn suites             | [LWS WG Charter](https://w3c.github.io/lws-wg-charter/)                      |
| **`lws10-core` (Linked Web Storage Protocol 1.0)** | W3C Working Draft (**Dec 18, 2026**)                      | Core HTTP REST protocol for permissioned, interoperable access to externally stored user pods                                               | [W3C TR `lws10-core`](https://www.w3.org/TR/lws10-core/)                     |
| **`lws10-authn-openid`**                           | W3C Working Draft (Jun 9, 2026; target Q2 2028)           | OpenID Connect authentication suite for LWS servers and clients                                                                             | [LWS WG Charter](https://w3c.github.io/lws-wg-charter/)                      |
| **`lws10-authn-saml`**                             | W3C Working Draft (Jun 9, 2026; target Q2 2028)           | SAML 2.0 enterprise identity provider integration suite                                                                                     | [LWS WG Charter](https://w3c.github.io/lws-wg-charter/)                      |
| **`lws10-authn-ssi-cid`**                          | W3C Working Draft (Jun 9, 2026; target Q2 2028)           | Self-sovereign / client-signed identity token suite (relevant for DID / cryptographic-key clients)                                          | [LWS WG Charter](https://w3c.github.io/lws-wg-charter/)                      |

## 2. Implementations & Conformance Testing (Late 2026)

Unlike earlier Solid specs that suffered from fragmented server behavior, LWS 1.0 already has active cross-implementation conformance tracking ([Linked Web Storage Info](https://linkedwebstorage.com/)):

- **`lws-test-suite`**: Official W3C LWS test group manifest, reset on October 11, 2026 to a 39-test Turtle baseline derived from `LWS.net`.
- **Touchstone Conformance Harness**: Maintained by Erich Bremer (`ebremer.com/lws/conformance`), running 221 tests against the October 19, 2026 drafts—with lightweight JavaScript server `npx lwsd` passing 209/221 tests (0 failures).
- **Community Solid Server (`@solid/community-server-lws`)**: Components.js plugin for CSS v8 (by Jesse Wright) allowing LWS to run standalone or side-by-side with legacy Solid Protocol on the same pods, supporting either **Web Access Control (WAC)** or **Access Control Policy (ACP)**.

## 3. Design Trade-Offs & Failure Modes

| Trade-Off / Risk                         | Operational Consequence                                                                                                                                | Architectural Implication                                                                                                       |
| :--------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------ |
| **Working Draft churn through Q2 2028**  | Normative wire details can still move prior to Candidate Recommendation (`CR`).                                                                        | Treat LWS 1.0 as an optional interop adapter, not a frozen internal storage contract.                                           |
| **Server-centric HTTP REST model**       | Offline edits, concurrent multi-device writes, and partition tolerance are pushed onto application code (unlike CRDTs or Willow range reconciliation). | Poor primary fit for `id`'s offline-first mobile/desktop sync; better suited for online user-owned export/import pods.          |
| **RDF / Linked Data ecosystem overhead** | Interop with WAC/ACP and Turtle test suites carries RDF/JSON-LD tooling complexity compared to plain binary/CBOR/JSON APIs.                            | Isolate any LWS compatibility layer behind a dedicated `Launchpad` / `id` bridge rather than leaking RDF into core Rust crates. |

## 4. Comparison: W3C LWS 1.0 vs. Willow, Pubky, ATProto, and ActivityPub

| Dimension                 | W3C LWS 1.0 (Solid)                       | Willow / Iroh                                   | Pubky Homeserver `0.20`                          | ATProto (PDS / Spaces)                          | ActivityPub (FEP-8b32/ef61)                            |
| :------------------------ | :---------------------------------------- | :---------------------------------------------- | :----------------------------------------------- | :---------------------------------------------- | :----------------------------------------------------- |
| **Primary Model**         | User-owned HTTP/REST data pods            | P2P capability-scoped 3D namespace + range sync | Sovereign HTTP homeserver keyed by Pkarr/Ed25519 | Federated personal data servers (MST + DID:PLC) | Federated actor inbox/outbox + object integrity proofs |
| **Offline-First & P2P**   | No (online HTTP server required)          | Native (QUIC/Iroh, offline range sync)          | Server-hosted with local key signing             | Server-hosted PDS + firehose                    | Server-hosted federation                               |
| **Auth / Access Control** | Pluggable OIDC / SAML / SSI-CID + WAC/ACP | Meadowcap cryptographic capabilities            | Key-based Grant PoP auth                         | DID:PLC + OAuth + Spaces alpha                  | HTTP Signatures / FEP-8b32 EdDSA/ML-DSA-44             |
| **Standards Maturity**    | W3C Working Draft (Rec target Q2 2028)    | Independent open spec (`willow25`)              | Independent open spec                            | IETF/open ecosystem                             | W3C Rec (2018) + active FEPs                           |

## 5. Cross-Platform, Wasm & Android Implications

Because LWS 1.0 is pure HTTP/REST with standard OIDC or client-signed (`ssi-cid`) tokens, **browser/Wasm and Android (`id`) clients can talk to any LWS pod using standard HTTP clients** without native C/Rust FFI libraries. However, local offline caching, conflict resolution, and background sync on Android/Wasm must still be built client-side (e.g., via Automerge/Loro/SQLite).

## 6. Concrete Relevance & Actionable Ideas for `id` & `Launchpad`

1. **Keep `id` core sync on Iroh + Willow / Automerge, not LWS**: LWS 1.0 does not solve offline-first P2P sync or CRDT convergence, and its W3C Recommendation target is Q2 2028.
2. **Track `lws10-authn-ssi-cid` for future `Launchpad` / `id` pod export interop**: If `id` later offers "export or sync my data to a user-owned W3C LWS Pod" for European/enterprise data-sovereignty compliance, `lws10-authn-ssi-cid` provides a clean bridge for `id`'s native cryptographic keys without forcing users through third-party OIDC providers.
3. **Reuse LWS's modular authn-suite pattern**: Separating `lws10-core` from `openid` / `saml` / `ssi-cid` confirms that `Launchpad` and `id` should keep storage APIs strictly orthogonal to authentication mechanisms (OIDC, OpenID4VP, or self-signed keys).

## Related Catalog Entries

- [Pubky Homeserver 0.20 & SDK (2026): Pkarr Mainline DHT, Grant PoP Auth, Guarded Storage, and Credible Exit vs. Iroh, Willow, and ATProto](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md)
- [ATProto Spaces Alpha, `zds` Zig PDS, and Rust PDS on Cloudflare Durable Objects for `id`](./atproto-spaces-alpha-zds-zig-pds-and-rust-pds-cloudflare-durable-objects-for-id-2026.md)
- [ActivityPub FEP-8b32, FEP-ef61, FEP-fe34 & Fedify 2.4 (2025–2026): EdDSA/ML-DSA-44 Object Integrity Proofs & Portable `did:key` Objects vs. ATProto and Willow](./activitypub-fep-8b32-fep-ef61-fep-fe34-and-fedify-24-2025-2026-eddsa-mldsa44-object-integrity-proofs-portable-did-key-objects-vs-atproto-and-willow-for-id-2026.md)
- [OpenID4VP 1.0, OpenID4VCI 1.0, HAIP 1.0, and W3C Digital Credentials API (2025–2026): DCQL, Browser Mediation, and Android Credential Manager](./openid4vp-10-openid4vci-10-haip-10-and-w3c-digital-credentials-api-2025-2026-dcql-browser-mediation-android-credential-manager-and-cross-device-phishing-resistance-for-id-and-launchpad-2026.md)
- [ATProto Sync v1.1, Tap, `did:plc`, and MST Verification (2025–2026): Federated PDS and Serverless Webhooks](./atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)
- [DASL, DRISL, Star & ATProto Attestation: CID-First Signatures, LtHash, and Atmosphere Groups for `id`](./dasl-drisl-star-and-atproto-attestation-cid-first-signatures-lthash-and-atmosphere-groups-for-id-2026.md)
