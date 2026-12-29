# `RFC 9421` HTTP Message Signatures, `FEP-8b32` Object Integrity Proofs & `Fedify 2.3.17` (2025–2026): Cloudflare `web-bot-auth`, `ML-DSA`, and Portable ActivityPub for `id` and `launchpad`

- **Status**: Living Research Entry (Producer-complete, statically audited)
- **Category**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Last Verified**: 2026-12-26
- **Related Issue**: `Refs #20785`
- **Companion Entries**:
  - [ATProto Sync v1.1, Tap, `did:plc` & MST Verification](./atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)
  - [ATProto Spaces Alpha, ZDS Zig PDS & Rust PDS on Cloudflare Durable Objects](./atproto-spaces-alpha-zds-zig-pds-and-rust-pds-cloudflare-durable-objects-for-id-2026.md)
  - [`SD-JWT` (`RFC 9901`), `SD-CWT` & `did:webvh` 1.0–2.0-alpha vs. `did:plc` and UCAN](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md)
  - [DASL, DRISL, STAR & ATProto Attestation (CID-First Signatures & LtHash)](./dasl-drisl-star-and-atproto-attestation-cid-first-signatures-lthash-and-atmosphere-groups-for-id-2026.md)
  - [UCAN 1.0 Delegation & Invocation (`dag-cbor`, Varsig & Policy Attenuation)](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
  - [Privacy Pass (`RFC 9576`–`RFC 9578`) Anonymous Tokens for Edge and MoQ](./privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026.md)
  - [Pubky Homeserver 0.2.0 & SDK: Pkarr Mainline DHT, Grant PoP Auth & Credible Exit](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md)

## Executive Summary

Across 2025–2026, cryptographic authentication at the HTTP and federated-object layers converged on two complementary standards: **`RFC 9421` (HTTP Message Signatures)** for transport-level request authentication and **`FEP-8b32` (Object Integrity Proofs)** for self-authenticating, portable JSON objects that survive relay forwarding and server migration:

1. **`RFC 9421` Expanded Beyond Federation to Cloudflare `web-bot-auth` & Post-Quantum `ML-DSA`**: Cloudflare adopted `RFC 9421` for its Verified Bots Program ([Cloudflare Blog, Jul 1, 2025](https://blog.cloudflare.com/verified-bots-with-cryptography)) and IETF `draft-meunier-webbotauth-httpsig-protocol-01` (Aug 6, 2026), introducing `Signature-Agent` in-band JWKS key discovery, mandatory `@authority` signing, `tag="web-bot-auth"`, and `Accept-Signature` challenges ([IETF Datatracker](https://datatracker.ietf.org/doc/html/draft-meunier-webbotauth-httpsig-protocol-01)). In July 2026, IANA also registered **post-quantum `ML-DSA`** algorithms for `RFC 9421` via `C2SP/httpsig-pq.md` ([SocialHub RFC 9421 in 2026](https://socialhub.activitypub.rocks/t/rfc-9421-http-signatures-in-2026/8427?page=2)).
2. **`FEP-8b32` Decouples Object Authenticity From Delivery Servers**: Finalized using W3C Data Integrity (`https://w3id.org/security/data-integrity/v2`) with **`eddsa-jcs-2022`** (JCS + SHA-256 + EdDSA) as the recommended cryptosuite and **`mldsa44-jcs-2024`** as the verify-ready quantum-resistant alternative, `FEP-8b32` lets recipients verify activities offline, forward inbox objects, and anchor portable DID-based objects (`FEP-ef61`) without trusting the hosting gateway ([FEP-8b32 Spec](https://fediverse.codeberg.page/fep/fep/8b32/)).
3. **`Fedify` (`1.6.1` → `2.3.17`, Dec 20, 2026) Operationalizes Serverless Edge Federation**: `Fedify` added first-class **Cloudflare Workers** support (`WorkersKvStore`, `WorkersMessageQueue` on Cloudflare Queues), adaptive `RFC 9421` / `draft-cavage-12` double-knocking, portable DID objects, and tightened security in `v2.3.17` (Dec 20, 2026) to reject `RFC 9421` signatures with insufficient request coverage ([Fedify Homepage](https://fedify.dev/); [Fedify 1.6.1 Release](https://socialhub.activitypub.rocks/t/fedify-1-6-1-released/5361); [Fedify Changelog](https://fedify.dev/changelog)).

## Layer Comparison: `RFC 9421` vs. `FEP-8b32` vs. ATProto / UCAN

| Mechanism                                | Layer & Scope                                                                      | Cryptosuites (2026)                                                                          | Offline / Relay Forwarding                                                 | Primary Failure Mode / Gotcha                                                                                       |
| :--------------------------------------- | :--------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------ |
| **`RFC 9421` (HTTP Message Signatures)** | HTTP request/response headers (`Signature`, `Signature-Input`, `Accept-Signature`) | Ed25519, RSA-PSS/SHA, ECDSA, plus IANA **ML-DSA** (`C2SP/httpsig-pq.md`, Jul 2026)           | **No** (bound to HTTP delivery hop)                                        | Insufficient component coverage (e.g. omitting `@method`/`@target-uri`/`content-digest` — fixed in `Fedify 2.3.17`) |
| **`RFC 9421` `web-bot-auth`**            | Automated client -> Origin HTTP authentication                                     | `RFC 9421` + `Signature-Agent` JWKS well-known directory, `tag="web-bot-auth"`, <=24h expiry | **No** (authority-bound `@authority`)                                      | Replay unless origin enforces nonces or challenges with `Accept-Signature` (`403` / `429`)                          |
| **`FEP-8b32` (Object Integrity Proofs)** | Embedded `proof` on ActivityPub JSON / JSON-LD objects                             | **`eddsa-jcs-2022`** (recommended); **`mldsa44-jcs-2024`** (verify-ready PQ)                 | **Yes** (survives inbox forwarding, mirrors, `FEP-ef61` portable gateways) | JSON-LD vs. plain-JSON parser differentials; non-repudiation leak if private objects are signed unencrypted         |
| **ATProto (`did:plc` + MST) / UCAN 1.0** | Repo-level signed Merkle tree / DAG-CBOR capability chains                         | K-256 / P-256 / Ed25519 (`dag-cbor`)                                                         | **Yes** (content-addressed CIDs)                                           | Separate ecosystem from ActivityPub/Fediverse; requires bridges for Mastodon/Fedify interop                         |

## Deep Dive 1: `RFC 9421` in Production (`web-bot-auth`, Double-Knocking & Coverage Hardening)

### Cloudflare & IETF `web-bot-auth`

Automated agents, scrapers, and API bots historically relied on spoofable `User-Agent` strings or brittle IP allowlists. Under `draft-meunier-webbotauth-httpsig-protocol-01` ([IETF Datatracker, Aug 6, 2026](https://datatracker.ietf.org/doc/html/draft-meunier-webbotauth-httpsig-protocol-01)) and Cloudflare's Verified Bots Program ([Cloudflare Blog](https://blog.cloudflare.com/verified-bots-with-cryptography)):

- Agents sign outbound HTTP requests with a provider-owned private key, advertising key discovery in-band via `Signature-Agent` pointing to a well-known **JWKS** directory.
- Signatures MUST cover at least `@authority`, set `tag="web-bot-auth"`, and keep expiry `<= 24 hours`.
- Origins validate signatures at the HTTP header layer before application logic; on missing signatures or suspected nonce replay, origins respond with `Accept-Signature` (`403 Forbidden` or `429 Too Many Requests`).

### ActivityPub Migration & `Fedify 2.3.17` Security Lesson

Because legacy ActivityPub servers still verify `draft-cavage-http-signatures-12`, **Fedify** (`1.6.1` → `2.3.17`) uses an adaptive **double-knocking** flow: attempt `RFC 9421` first, fall back to `draft-cavage-12` on rejection, and cache per-origin capability ([Fedify 1.6.1](https://socialhub.activitypub.rocks/t/fedify-1-6-1-released/5361)). Crucially, **`Fedify v2.3.17` (Dec 20, 2026)** patched verifiers to **reject `RFC 9421` signatures with insufficient request coverage** ([Fedify Changelog](https://fedify.dev/changelog))—a reminder that `RFC 9421` is a flexible framework, so verifiers MUST enforce a strict minimum covered-component policy (`@method`, `@target-uri` or `@authority`+`@path`, `date`/`created`, and `content-digest` on POST bodies) rather than accepting any syntactically valid signature.

## Deep Dive 2: `FEP-8b32` Object Integrity Proofs & The JSON-LD Parser Hazard

`FEP-8b32` replaces legacy 2017 Linked Data Signatures 1.0 with W3C Data Integrity proofs ([FEP-8b32 Spec](https://fediverse.codeberg.page/fep/fep/8b32/)):

- **Precedence Rule**: When a delivered ActivityPub activity carries both an HTTP signature and a top-level `FEP-8b32` integrity proof, the **integrity proof MUST take precedence** and the HTTP signature MAY be dismissed.
- **Canonicalization & PQ Path**: `eddsa-jcs-2022` uses RFC 8785 JSON Canonicalization Scheme (JCS) + SHA-256 + EdDSA (avoiding expensive RDF Dataset Normalization), while `mldsa44-jcs-2024` provides a drop-in post-quantum verification path (Mastodon PR `#39522` is adding embedded ML-DSA verification, [SocialHub RFC 9421](https://socialhub.activitypub.rocks/t/rfc-9421-http-signatures-in-2026/8427?page=2)).
- **JSON-LD vs. Plain-JSON Security Friction**: SocialHub 2026 discussions warn that mixing JSON-LD processors and plain-JSON parsers on the same network creates semantic spoofing risks unless verifiers enforce `@protected` `https://w3id.org/security/data-integrity/v2` contexts and exact `@context` copying into the `proof` object ([SocialHub FEP-8b32](https://socialhub.activitypub.rocks/t/fep-8b32-object-integrity-proofs/2725?page=6)).
- **Privacy & Repudiation**: Signing private objects with `FEP-8b32` creates cryptographic non-repudiation if leaked; private messages MUST be encrypted (e.g. MLS/HPKE) rather than signed in plaintext.

## Concrete Relevance & Recommendations for `developing-today/code` (`id`, `launchpad`, Cloudflare)

1. **Adopt `RFC 9421` (`web-bot-auth` Profile) for Authenticated Agent & Edge API Traffic**: For `launchpad` and `id` Cloudflare Workers endpoints (including automated scheduled agents and webhook receivers), implement strict `RFC 9421` verification requiring `@method`, `@authority`, `@path`, `content-digest` (for mutating bodies), short expiry (`<= 5–15 min` for webhooks, `<= 24 h` for bot auth), and nonce/replay protection—mirroring `Fedify 2.3.17`'s strict coverage gate.
2. **Use `Fedify 2.3.17+` on Cloudflare Workers If Shipping ActivityPub Federation**: Rather than hand-rolling JSON-LD, WebFinger, NodeInfo, `draft-cavage` fallback, and `FEP-8b32`, `Fedify` maps cleanly onto Cloudflare Workers (`WorkersKvStore` + `WorkersMessageQueue`) and supports portable DID objects (`FEP-ef61`) that align with `id`'s portable-identity architecture.
3. **Prefer `eddsa-jcs-2022` (or `dag-cbor` / `CID` for `id`-Native Objects) & Prepare `ML-DSA` Verification**: Avoid legacy Linked Data Signatures 1.0 and RDF canonicalization; keep `id`'s internal protocols on canonical binary/CID encodings (`dag-cbor` / `BLAKE3`) and translate to `FEP-8b32` (`eddsa-jcs-2022` + verify-ready `mldsa44-jcs-2024`) strictly at ActivityPub gateway boundaries.
4. **Never Sign Private Plaintext Payloads With `FEP-8b32`**: Keep private group/DM payloads inside `OpenMLS` / `Keyhive` E2EE envelopes so leaked ciphertext never provides third-party non-repudiation proofs.

## Verification Checklist for Future Implementation PRs

- [ ] Negative unit tests proving our `RFC 9421` verifier rejects signatures omitting `@method`, `@authority`, `@path`, or `content-digest` on POST requests (preventing `Fedify < 2.3.17`-class under-coverage bugs).
- [ ] Interop tests against `FEP-8b32` `eddsa-jcs-2022` and `mldsa44-jcs-2024` test vectors, verifying `@protected` context enforcement and rejection of conflicting embedded `@context` overrides.
- [ ] End-to-end test validating `Signature-Agent` JWKS key discovery and `Accept-Signature` `403`/`429` challenge flow on a Cloudflare Worker route.
