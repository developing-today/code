# OAuth 2.0 DPoP (`RFC 9449`), FAPI 2.0 Security Profile, and ATProto Sender-Constrained Tokens (2025–2026): Nonce Rotation, Browser Storage Paradox, and Edge/Mobile Binding for `id`, `Launchpad`, and `Fleet`

- **Catalog lane**: Decentralization & Protocols (`research-library-lane2`)
- **Batch**: `research-library-lane2-b155-v1`
- **Researched**: 2026-12-28
- **Tracking references**: `Refs #20785`
- **Status**: Living research catalog entry (2025–2026 verified baseline)

## Executive Summary

Between 2025 and 2026, **OAuth 2.0 Demonstrating Proof-of-Possession (`DPoP`, [RFC 9449](https://oauth.net/2/dpop/))** moved from niche specification to mandatory baseline across both decentralized identity and high-assurance API ecosystems:

1. **FAPI 2.0 Security Profile Final (Feb 22, 2025)** ([OpenID FAPI 2.0 Final](https://openid.net/specs/fapi-security-profile-2_0-final.html)) elevated DPoP alongside mTLS (`RFC 8705`) as the only permitted sender-constraining mechanisms—forbidding plain `Bearer` tokens (`RFC 6750`), mandating PAR (`RFC 9126`), PKCE `S256`, `iss` (`RFC 9207`), confidential clients (`mTLS` or `private_key_jwt`), and 60-second single-use authorization codes.
2. **AT Protocol (Bluesky) OAuth Profile** ([ATProto OAuth Spec](https://atproto.com/specs/oauth), [Jun 12, 2025 OAuth Improvements](https://atproto.com/blog/oauth-improvements)) requires DPoP on every authorized request starting at PAR, mandates server-provided `DPoP-Nonce` rotation, extended public-client sessions to 2 weeks and confidential sessions to 2 years (with 15–30 min access tokens), and proposed a **Client Assertion Backend for Browser-based Applications** that decouples backend session veto from on-device DPoP key possession.
3. **Enterprise IdP & agentic identity rollout (2025–2026)** ([InfoQ, Apr 30, 2026](https://www.infoq.com/articles/dpop-key-storage-unsolved-problem/), [WorkOS, Apr 20, 2026](https://workos.com/blog/dpop-rfc-9449-explained), [PasskeyBridge, Apr 28, 2026](https://passkeybridge.io/blog/dpop-rfc-9449-token-binding-shadow-telemetry)): Spring Security 6.5 (May 2025), Keycloak 26.4 (Sep/Oct 2025), and Auth0 Enterprise GA (Mar 2026) shipped DPoP support, driven by token-stealing browser extensions and autonomous agentic workloads where bearer tokens leak across processes.

For **`id`**, **`Launchpad`**, **`Super`**, **`Fleet`**, and **Cloudflare Workers**, DPoP is immediately relevant wherever HTTP/OAuth APIs coexist with P2P/capability protocols (`Iroh`, `ATProto`, `Biscuit`, `UCAN`, `GNAP`/`WIMSE`)—provided teams account for the **browser storage paradox** (non-extractable IndexedDB `CryptoKey` stops exfiltration, not same-origin XSS signing-oracle abuse).

## 1. Protocol Mechanics & Wire Contract (`RFC 9449`)

DPoP cryptographically binds an OAuth 2.0 access token (and, for public clients, refresh token) to a client-generated asymmetric key pair (typically `ES256` or `EdDSA` / Ed25519; symmetric algorithms like `HS256` and `none` are strictly forbidden) without requiring PKI or TLS client certificates ([WorkOS](https://workos.com/blog/dpop-rfc-9449-explained), [RFC 9449 Lab](https://etelej.com/lab/oauth2/specs/rfc-9449/)).

| Layer / Artifact                           | Required Fields & Verification Rules                                                                                                                                                                                                               | Failure Mode if Omitted                                                                                 |
| :----------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------ |
| **DPoP Proof JWT (`DPoP` HTTP header)**    | Header: `typ: "dpop+jwt"`, asymmetric `alg` (`ES256`/`PS256`/`EdDSA`), embedded public `jwk`. Payload: unique `jti`, HTTP method `htm`, normalized target URI `htu` (scheme + host + path, **no query string or fragment**), issue timestamp `iat` | Proof replay across endpoints, methods, or time windows; algorithm confusion if `HS256`/`none` accepted |
| **Resource Server Proof Additions**        | `ath` (base64url SHA-256 hash of the presented access token) + `nonce` (when demanded by server via `DPoP-Nonce` response header)                                                                                                                  | Cross-token proof reuse under the same key; pre-signed future-dated proof attacks                       |
| **Token Binding (`cnf.jkt`)**              | Authorization server computes RFC 7638 SHA-256 JWK Thumbprint of proof's `jwk`, embeds `cnf.jkt` in the JWT access token (or introspection record), and returns `token_type: "DPoP"`                                                               | Token remains a replayable bearer credential                                                            |
| **Authorization Header & Downgrade Guard** | Client sends `Authorization: DPoP <access_token>`. Resource server **MUST reject** any token carrying `cnf.jkt` if presented as `Authorization: Bearer <token>`                                                                                    | **Bearer downgrade attack**: attacker strips the `DPoP` header and replays stolen token as `Bearer`     |
| **Server Nonce Dance (`RFC 9449 §8`)**     | Server returns `401` with `WWW-Authenticate: DPoP error="use_dpop_nonce"` and `DPoP-Nonce: <fresh-nonce>`. Client caches latest nonce **per server** (AS vs. RS) and retries                                                                       | Extra RTT on first request if uncached; cross-server nonce confusion if AS and RS nonces are conflated  |

## 2. 2025–2026 Profiles: FAPI 2.0 vs. ATProto OAuth vs. Capability Alternatives

| Mechanism                                                    | Trust Anchor / Key Location                                                                    | Request Body Integrity?                                     | Works Through Standard L7 Proxies / CDNs?                                      | Best Fit in Our Stack                                                              |
| :----------------------------------------------------------- | :--------------------------------------------------------------------------------------------- | :---------------------------------------------------------- | :----------------------------------------------------------------------------- | :--------------------------------------------------------------------------------- |
| **DPoP (`RFC 9449`) + FAPI 2.0 / ATProto**                   | Client-generated asymmetric key (`IndexedDB`, Android Keystore, Secure Enclave, Rust keystore) | **No** (covers `htm`, `htu`, `ath`, `nonce`; relies on TLS) | **Yes** (plain HTTP headers; watch `htu` normalization behind reverse proxies) | **ATProto PDS OAuth (`id`)**, Cloudflare Workers APIs, Android & CLI OAuth clients |
| **mTLS (`RFC 8705`)**                                        | X.509 client certificate bound to TLS handshake (`cnf.x5t#S256`)                               | **No** (TLS transport binding only)                         | **Harder** (requires TLS passthrough or trusted L7 cert-header forwarding)     | Service-to-service SPIFFE/mTLS inside Talos Kubernetes (`Fleet`)                   |
| **WIMSE / GNAP (`RFC 9635`) + HTTP Signatures (`RFC 9421`)** | Workload/client signing keys with explicit HTTP message signatures                             | **Yes** (can cover headers + `Content-Digest` body)         | **Yes** (header-based, sensitive to proxy header mutation)                     | High-integrity workload/agentic APIs needing body non-repudiation                  |
| **Biscuit / UCAN / zcap**                                    | Offline-verifiable attenuated capability tokens (Ed25519 / Datalog)                            | Optional per-envelope                                       | **Yes** (and works offline/P2P over `Iroh`)                                    | Local-first / offline-capable P2P authorization (`id`, `Willow`, `Iroh`)           |

## 3. Design Trade-Offs & Critical Failure Modes

1. **The Browser Storage Paradox (`IndexedDB` + `extractable: false`)**: As detailed in [InfoQ (Apr 30, 2026)](https://www.infoq.com/articles/dpop-key-storage-unsolved-problem/) and `draft-ietf-oauth-browser-based-apps-26`, `localStorage`/`sessionStorage` cannot hold `CryptoKey` objects (forcing extractable JWK serialization that XSS steals in one line). Storing a non-extractable WebCrypto `CryptoKey` in `IndexedDB` prevents **exfiltrating** the key to an attacker's machine, **but does not stop same-origin XSS** from opening IndexedDB and calling `crypto.subtle.sign()` as a live signing oracle while the page is open. Web Workers isolate tokens from `window` scope, yet still answer `postMessage` signing requests. **Conclusion**: DPoP stops _off-device replay_ (stolen logs, proxies, browser extensions reading `Authorization` headers), **not** live same-origin XSS—which still requires strict CSP, SRI, and HttpOnly BFF/Assertion Backend hygiene.
2. **Bearer-Downgrade Middleware Bugs**: Resource server middleware that checks `Authorization: Bearer` first without inspecting `cnf.jkt` silently neutralizes DPoP ([Security Boulevard, Dec 2, 2026](https://securityboulevard.com/2026/12/dpop-and-sender-constrained-tokens-explained/)). Every resource server MUST unconditionally check for `cnf.jkt` on every validated token and fail closed (`401`) if `Bearer` was used.
3. **Reverse-Proxy `htu` Mismatch**: Cloudflare Workers, Envoy, and Ingress controllers frequently terminate TLS or rewrite paths/ports. If the backend reconstructs `htu` from internal `http://127.0.0.1:8080/...` rather than trusted external scheme/host/path, every DPoP proof fails signature-claim verification.
4. **Replay Window (`jti`) & Clock Skew**: `ath` alone does not prevent replaying a captured proof inside its `iat` window (`RFC 9449 §7`). Distributed edge runtimes (like Cloudflare Workers) must pair **short-lived HMAC/stateless rotating `DPoP-Nonce`s** with either bounded `jti` replay tracking (Durable Objects / KV) or tight `iat` + nonce lifetimes.
5. **Not Client Authentication (`RFC 9449 §3`)**: Because any client can self-mint a DPoP key pair, DPoP proves _possession of the same key across requests_, never _who the client is_. Confidential clients still require `private_key_jwt` or mTLS (or ATProto's Client Assertion Backend proposal for SPAs).

## 4. Cross-Platform, Wasm, Android & Cloudflare Workers Implications

- **Android & Rust CLI (`id`)**: Unlike browsers, Android (**Hardware-backed Keystore / StrongBox**) and desktop/CLI Rust apps (`id`) can hold non-extractable ES256/Ed25519 DPoP keys outside any scriptable DOM—making DPoP genuinely high-assurance against token theft on mobile and desktop.
- **Cloudflare Workers & Durable Objects**: Workers can verify `ES256`/`EdDSA` DPoP proofs natively via `crypto.subtle` with sub-millisecond CPU overhead and generate **stateless time-bucketed HMAC `DPoP-Nonce` values** (keyed by a Worker secret + server origin + 60–300 s epoch) to enforce fresh proofs globally without a central nonce DB. For strict single-use `jti` replay prevention on sensitive mutating endpoints, shard `jti` caches per user/token in a **Durable Object** (matching our ATProto Rust PDS on Cloudflare Durable Objects pattern).
- **Wasm clients**: Wasm modules running inside a browser inherit the browser's IndexedDB/WebCrypto boundary (same XSS signing-oracle caveat); Wasm running inside a native host (`Launchpad` / server-side Wasmtime) should receive DPoP signatures from a host capability rather than holding raw private keys in linear memory.

## 5. Concrete Relevance to `id`, `Launchpad`, `Super`, and `Fleet`

1. **`id` ATProto OAuth & PDS client/server**: Implementing `RFC 9449` DPoP (with PAR + mandatory `DPoP-Nonce` + per-server nonce cache) is a hard prerequisite for interoperable ATProto OAuth in `id` and our Cloudflare Durable Objects Rust PDS.
2. **Agentic / CLI token binding for `Fleet` & `Super`**: Following the 2026 agentic-identity shift, binding short-lived OAuth tokens issued to `Fleet` automation agents or `Super` CLI tools to process-local or hardware-backed DPoP keys prevents leaked logs, crash dumps, or proxy traces from turning into replayable bearer credentials.
3. **Shadow-mode rollout before hard enforcement**: When adding DPoP to `Launchpad` or `Super` APIs, adopt a two-phase shadow-telemetry rollout (log DPoP header presence, `htu` mismatches, and `cnf.jkt` validity without failing requests) before flipping hard `401` enforcement and blocking `Bearer` downgrade.
4. **Clear protocol boundary**: Use **DPoP (`RFC 9449`)** for HTTP/OAuth 2.0 sender-constrained API sessions; keep **Biscuit/UCAN** for offline P2P capability attenuation over `Iroh`, and **SPIFFE/mTLS** for east-west pod identity inside Talos Kubernetes.

## 6. Related Catalog Entries & Queued Follow-Ups

### Cross-Linked Sibling Articles

- [ATProto Spaces Alpha, ZDS Zig PDS & Rust PDS on Cloudflare Durable Objects for `id` (2026)](./atproto-spaces-alpha-zds-zig-pds-and-rust-pds-cloudflare-durable-objects-for-id-2026.md)
- [ATProto Sync `v1.1`, Tap, `did:plc`, and MST Verification (2025–2026)](./atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)
- [IETF WIMSE (`WIT`/`WPT`/HTTP Signatures) and GNAP (`RFC 9635`/`RFC 9767`) vs. SPIFFE & UCAN for `id` and `Fleet`](./ietf-wimse-2025-2026-wit-wpt-http-signatures-aims-and-gnap-rfc9635-rfc9767-vs-spiffe-and-ucan-for-id-and-fleet-2026.md)
- [Biscuit Auth: Datalog Offline Capabilities in Rust & Wasm (2026)](./biscuit-auth-datalog-offline-capabilities-rust-wasm-2026.md)
- [Biscuit vs. UCAN vs. Macaroons Capability Tokens (Starter)](./biscuit-vs-ucan-vs-macaroons-capability-tokens-starter.md)
- [Chunked OHTTP, Cloudflare Managed OHTTP Gateway GA & Post-Quantum Privacy Pass (Dec 2026 Refresh)](./chunked-ohttp-draft08-cloudflare-managed-ohttp-gateway-ga-and-post-quantum-privacy-pass-uov-voleith-dec-2026-refresh-for-id-fleet-and-workers-2026.md)

### Newly Queued Follow-Up Topics

- **ThreeFold `Mycelium` (Rust E2EE IPv6 Overlay Mesh)**: Compare `threefoldtech/mycelium` routing, QUIC/TCP transport, and mobile/Linux footprints against Yggdrasil, Nebula `v1.10`, Tailscale, and `Iroh`.
- **RFC 9497 VOPRF/POPRF & `@cloudflare/voprf-ts` vs. Rust `voprf` crates**: Deep dive into oblivious PRF ciphersuites (`P384-SHA384`, `Ristretto255`), constant-time JS/Wasm caveats, and Privacy Pass / OPAQUE integration.
- **ATProto Client Assertion Backend & Granular NSID Auth Scopes (2025–2026)**: Track the final specification and reference implementation for SPA client attestations + scoped Lexicon permissions.

## 7. Primary Sources & Citations

- [OAuth 2.0 DPoP Hub (`RFC 9449`, oauth.net)](https://oauth.net/2/dpop/)
- [OpenID FAPI 2.0 Security Profile — Final (Feb 22, 2025)](https://openid.net/specs/fapi-security-profile-2_0-final.html)
- [AT Protocol OAuth Specification (`atproto.com/specs/oauth`)](https://atproto.com/specs/oauth)
- [AT Protocol OAuth Improvements — Session Lifetimes, Client Assertion Backend & Auth Scopes (Jun 12, 2025)](https://atproto.com/blog/oauth-improvements)
- [WorkOS — DPoP (`RFC 9449`) Explained (Apr 20, 2026)](https://workos.com/blog/dpop-rfc-9449-explained)
- [InfoQ — The DPoP Storage Paradox: Browser-Based Proof-of-Possession Key Storage (Apr 30, 2026)](https://www.infoq.com/articles/dpop-key-storage-unsolved-problem/)
- [PasskeyBridge — DPoP Token Binding & Shadow Telemetry in 2026 (Apr 28, 2026)](https://passkeybridge.io/blog/dpop-rfc-9449-token-binding-shadow-telemetry)
- [Security Boulevard — DPoP and Sender-Constrained Tokens, Explained (Dec 2, 2026)](https://securityboulevard.com/2026/12/dpop-and-sender-constrained-tokens-explained/)
- [RFC 9449 OAuth 2.0 Lab Reference (Oct 28, 2026)](https://etelej.com/lab/oauth2/specs/rfc-9449/)
