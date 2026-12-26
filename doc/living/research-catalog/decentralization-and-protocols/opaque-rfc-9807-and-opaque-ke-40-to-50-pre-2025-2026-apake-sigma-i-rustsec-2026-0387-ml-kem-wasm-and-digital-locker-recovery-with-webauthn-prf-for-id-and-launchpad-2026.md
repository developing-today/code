# OPAQUE (`RFC 9807`) & `opaque-ke` `4.0`–`5.0.0-pre.0` (2025–2026): Augmented PAKE, SIGMA-I, `RUSTSEC-2026-0387`, Optional ML-KEM & E2EE Digital-Locker Recovery Alongside WebAuthn Level 3 PRF

- **Domain / Lane**: Decentralization & Protocols (Lane 2)
- **Status**: Living research catalog entry (last verified December 26, 2026)
- **Related Tracking**: `Refs #20785`
- **Primary Relevance to `developing-today/code`**: Providing zero-knowledge password authentication and password-protected E2EE vault/key-backup recovery ("digital locker" via `export_key`) for `id` and `launchpad` without ever exposing plaintext passwords or vault keys to servers—directly closing the lost-authenticator recovery gap left outside W3C WebAuthn Level 3 PRF.

## Executive Summary

**OPAQUE** (_The OPAQUE Augmented Password-Authenticated Key Exchange (aPAKE) Protocol_, published as **[RFC 9807](https://datatracker.ietf.org/doc/rfc9807/history/)** on July 24, 2025 by the IRTF Crypto Forum Research Group — D. Bourdrez, H. Krawczyk, K. Lewi, and C. A. Wood) allows a client to authenticate to a server and derive a mutually authenticated session key **plus** a client-only `export_key` without ever transmitting the plaintext password to the server—not during registration and not during login ([IETF Datatracker RFC 9807](https://datatracker.ietf.org/doc/rfc9807/history/); [What Is OPAQUE Authentication?](https://hushbox.ai/blog/what-is-opaque-authentication/)).

In Rust, Meta's dual-licensed **MIT / Apache-2.0** reference implementation **`opaque-ke`** (`no_std` capable, audited by NCC Group in June 2021 for WhatsApp's E2EE backups) evolved rapidly across 2025–2026:

1. **`opaque-ke 4.0.0` / `4.0.1` (October 2025, MSRV 1.83)**: Synced directly to **`RFC 9807`**, added **SIGMA-I** key exchange alongside 3DH, introduced **remote OPRF seed** support and a state-machine remote private key API for async/HSM backends, enforced unconditional dummy-record generation to block user-enumeration timing attacks, and simplified `ServerSetup`/`ServerRegistration` serialization ([`opaque-ke` CHANGELOG](https://github.com/facebook/opaque-ke/blob/main/CHANGELOG.md)).
2. **`opaque-ke 5.0.0-pre.0` (2026, MSRV 1.88)**: Migrated to `elliptic-curve 0.14.3` and `voprf 0.6.0-pre.2`—**removing the `crypto-bigint 0.5` path affected by `RUSTSEC-2026-0387`**—while preserving existing `RFC 9807` protocol vectors and persisted registration records, maintaining optional **ML-KEM** post-quantum key-exchange support (serializing expanded decapsulation keys for pending client states), and dropping automatic `getrandom/wasm_js` activation so Wasm browser apps must enable `getrandom/wasm_js` explicitly ([GitHub `facebook/opaque-ke`](https://github.com/facebook/opaque-ke)).
3. **Strategic Pairing with WebAuthn Level 3 PRF**: W3C **WebAuthn Level 3** (Recommendation, August 25, 2026) and **CTAP 2.3** (February 26, 2026) deliver phishing-resistant passkeys and PRF-based local-first E2EE key wrapping, but explicitly leave lost-authenticator recovery outside the protocol ([W3C WebAuthn Level 3](https://www.w3.org/TR/webauthn-3/); [FIDO2 Explained 2026](https://safeguard.sh/resources/blog/fido2-explained-webauthn-and-ctap-how-the-authenticator-protocol-works)). Pairing WebAuthn PRF for daily login with an **OPAQUE digital locker** (`export_key` + `ChaCha20Poly1305`) for cross-device / lost-device recovery gives `id` and `launchpad` a complete, zero-server-plaintext E2EE key lifecycle.

## Protocol & Recovery Comparison for `id` and `launchpad` (2026)

| Dimension                                     | OPAQUE (`RFC 9807` / `opaque-ke`)                                                        | WebAuthn Level 3 + PRF (`W3C Rec Aug 2026`)                    | Server-Side Password Hashing (`Argon2id` over TLS) | Client-Only Passphrase KDF (`Argon2id` + blob)      |
| --------------------------------------------- | ---------------------------------------------------------------------------------------- | -------------------------------------------------------------- | -------------------------------------------------- | --------------------------------------------------- |
| **Plaintext Password Sent to Server?**        | **Never** (blinded via OPRF)                                                             | N/A (asymmetric keypair on authenticator)                      | **Yes** (server sees plaintext on every login)     | No (server never verifies password)                 |
| **Offline Brute-Force Resistance on DB Leak** | **Strong** (requires server OPRF secret + per-record salt; resistant to pre-computation) | **Strong** (only public key stored on server)                  | Moderate (offline cracking against leaked hash)    | Weak if server blob leaks without rate-limited OPRF |
| **Server-Side Rate Limiting**                 | **Yes** (server participates in OPRF + HSM throttling, e.g., WhatsApp model)             | Yes (RP verifies assertion)                                    | Yes                                                | No (attacker can crack stolen blob offline)         |
| **Phishing Resistance**                       | No (human types password; pair with TLS/origin binding)                                  | **Yes** (origin-bound hardware/platform authenticator)         | No                                                 | No                                                  |
| **E2EE Key Wrapping Output**                  | Native **`export_key`** (digital locker via AEAD)                                        | **`prf`** extension output (when authenticator supports it)    | None (server knows password)                       | Direct KDF output                                   |
| **Lost-Device Recovery**                      | **Strong** (memorized passphrase recovers encrypted vault)                               | Outside protocol (depends on synced passkeys or backup factor) | Password reset (breaks E2EE vault)                 | Memorized passphrase (no online rate limit)         |
| **Rust / Wasm / `no_std` Readiness**          | `opaque-ke` (MIT/Apache-2.0, `no_std`, Wasm via `@serenity-kit/opaque` / `opaque-wasm`)  | Browser native + CTAP 2.3                                      | `argon2` crate                                     | `argon2` crate                                      |

Sources: [IETF Datatracker RFC 9807](https://datatracker.ietf.org/doc/rfc9807/history/), [GitHub `facebook/opaque-ke`](https://github.com/facebook/opaque-ke), [What Is OPAQUE Authentication?](https://hushbox.ai/blog/what-is-opaque-authentication/), [W3C WebAuthn Level 3](https://www.w3.org/TR/webauthn-3/), [FIDO2 Explained 2026](https://safeguard.sh/resources/blog/fido2-explained-webauthn-and-ctap-how-the-authenticator-protocol-works).

## How OPAQUE (`RFC 9807`) Works

OPAQUE composes an **Oblivious Pseudorandom Function (OPRF)** with a **Memory-Hard Function (MHF)** (e.g., Argon2) and an **Authenticated Key Exchange (AKE)** (3DH in `RFC 9807`, or SIGMA-I in `opaque-ke 4.0+`) ([IETF Datatracker RFC 9807](https://datatracker.ietf.org/doc/rfc9807/history/); [`opaque-ke` CHANGELOG](https://github.com/facebook/opaque-ke/blob/main/CHANGELOG.md)):

1. **Registration (2 messages)**:
   - Client blinds its password with a random scalar and sends `RegistrationRequest` to the server.
   - Server evaluates the OPRF using its per-user/derived secret key without learning the password and returns `RegistrationResponse` (plus server public key).
   - Client unblinds the output, runs the MHF to derive a hardened `randomized_pwd`, derives both the client keypair/envelope key and a client-only **`export_key`**, seals the client's credentials into an authenticated envelope, and uploads `RegistrationUpload` to the server. The server stores the sealed record and cannot open it ([What Is OPAQUE Authentication?](https://hushbox.ai/blog/what-is-opaque-authentication/)).
2. **Login & Digital-Locker Unwrap (3 messages)**:
   - Client sends blinded `CredentialRequest` + AKE ephemeral key (`KE1`).
   - Server evaluates the OPRF, returns the blinded response, sealed envelope, and AKE server message (`KE2`). For non-existent users, `opaque-ke 4.0+` unconditionally synthesizes a dummy record so response timing and structure do not leak account existence ([`opaque-ke` CHANGELOG](https://github.com/facebook/opaque-ke/blob/main/CHANGELOG.md)).
   - Client unblinds the OPRF output, decrypts its envelope, verifies the server's key, completes the AKE (`KE3` / `CredentialFinalization`), and recovers both the shared `session_key` and the client-only **`export_key`**. Using `export_key` with `ChaCha20Poly1305` (as in `opaque-ke/examples/digital_locker.rs`), the client unwraps its local-first E2EE root/identity key ([`digital_locker.rs`](https://github.com/facebook/opaque-ke/blob/main/examples/digital_locker.rs)).

## `opaque-ke` `4.0` → `5.0.0-pre.0` Engineering Notes & Security Advisories

- **`RUSTSEC-2026-0387` Remediation (`5.0.0-pre.0`)**: `opaque-ke 5.0.0-pre.0` upgrades to `elliptic-curve 0.14.3` and `voprf 0.6.0-pre.2` specifically to eliminate the vulnerable `crypto-bigint 0.5` path flagged by `RUSTSEC-2026-0387`, while keeping wire vectors and persisted `RFC 9807` registration records compatible ([GitHub `facebook/opaque-ke`](https://github.com/facebook/opaque-ke)). Track `5.0.0` stable GA (MSRV **Rust 1.88**) before shipping production deployments, or audit `crypto-bigint` exposure if temporarily pinned to `4.0.1` / `4.1.0-pre.2`.
- **Async & HSM-Friendly Remote OPRF (`4.0.0+`)**: `opaque-ke 4.0.0` replaced the synchronous remote private-key trait with an explicit state machine and added remote OPRF seed support, enabling Cloudflare Workers, Talos pods, or HSM-backed key services (like WhatsApp's multi-datacenter HSM backup model) to run the OPRF step without holding long-term seeds in application memory ([`opaque-ke` CHANGELOG](https://github.com/facebook/opaque-ke/blob/main/CHANGELOG.md)).
- **Breaking Serialization Migration (`v3` → `v4`)**: `4.0.0` removed `KeGroup` from the `Ciphersuite` trait (moving it to `KeyExchange`), changed dummy registration files to store only the public key, and changed `ServerSetup` and `ServerRegistration` serialization formats—requiring explicit migration helpers for any pre-`4.0` state ([`opaque-ke` CHANGELOG](https://github.com/facebook/opaque-ke/blob/main/CHANGELOG.md)).
- **Wasm & Mobile Packaging**: `opaque-ke 5.0.0-pre.0` stopped enabling `getrandom/wasm_js` automatically; browser Wasm builds (`wasm32-unknown-unknown`) must opt into `getrandom/wasm_js` directly. For JS/TS and mobile apps, the README lists `@serenity-kit/opaque`, `opaque-wasm`, and `react-native-opaque` ([GitHub `facebook/opaque-ke`](https://github.com/facebook/opaque-ke)).
- **Optional Post-Quantum ML-KEM**: `opaque-ke 5.0.0-pre.0` includes optional ML-KEM integration (serializing expanded decapsulation keys to preserve pending client states), aligning cleanly with our post-quantum hybrid roadmap (`X-Wing` / `HPKE` and `PQNoise`) ([GitHub `facebook/opaque-ke`](https://github.com/facebook/opaque-ke)).

## Failure Modes & Operational Guardrails

1. **Server OPRF Key Compromise vs. Rate Limiting**: If an attacker steals _both_ the server's database _and_ the server's OPRF seed, OPAQUE degrades to offline MHF cracking (no worse than Argon2id). Isolating the OPRF seed inside an HSM, KMS, or dedicated remote OPRF enclave preserves online rate limiting even after a database breach ([What Is OPAQUE Authentication?](https://hushbox.ai/blog/what-is-opaque-authentication/)).
2. **Not a Substitute for Phishing-Resistant Primary Auth**: Because OPAQUE still relies on a user-entered secret, a malicious lookalike origin can phish the password. Use **WebAuthn Level 3 passkeys** for routine authentication and treat OPAQUE as the **recovery / cross-device vault-unwrap factor** (or rate-limited fallback for environments without PRF-capable authenticators).
3. **Browser Origin Compromise**: Just as WebAuthn Section 8 warns that malicious code on an origin invalidates client-side guarantees, client-side OPAQUE in a browser requires strict CSP, Subresource Integrity (SRI), and audited Wasm bundles ([FIDO2 Explained 2026](https://safeguard.sh/resources/blog/fido2-explained-webauthn-and-ctap-how-the-authenticator-protocol-works)).
4. **IPR Disclosure Check**: Note that on August 5, 2025 an IPR disclosure was posted to IETF Datatracker regarding `RFC 9807` (Fu Jian Fa Ba Wang Information Technology Co., Ltd.); review licensing/IPR posture if commercializing proprietary OPAQUE products ([IETF Datatracker RFC 9807](https://datatracker.ietf.org/doc/rfc9807/history/)).

## Concrete Integration Path for `developing-today/code`

- **`id` Local-First E2EE Key Recovery**: Wrap the user's `id` root identity / Keyhive / Automerge encryption key twice: (1) under **WebAuthn Level 3 PRF** for zero-friction biometric unlock on everyday devices ([WebAuthn Level 3 & CTAP 2.3](./webauthn-level-3-w3c-rec-aug-2026-ctap-23-and-fido2-prf-extension-for-local-first-e2ee-key-wrapping-in-id-and-launchpad-2026.md)), and (2) inside an **OPAQUE `RFC 9807` digital locker** (`export_key` → `ChaCha20Poly1305`) backed by a rate-limited `opaque-ke` service so losing all hardware passkeys does not permanently brick encrypted local-first data ([Keyhive 0.6](./keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md); [Evolu E2EE](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)).
- **`launchpad` / Cloudflare Edge Deployment**: Compile `opaque-ke` (`no_std`) to `wasm32-unknown-unknown` (with explicit `getrandom/wasm_js` in `5.0+`) for browser clients and run the server state machine in Rust or Cloudflare Workers/Durable Objects with strict per-account attempt counters and remote OPRF seed isolation.

## Cross-References in This Research Catalog

- [WebAuthn Level 3 (W3C Rec Aug 2026), CTAP 2.3 & FIDO2 PRF Extension for Local-First E2EE Key Wrapping](./webauthn-level-3-w3c-rec-aug-2026-ctap-23-and-fido2-prf-extension-for-local-first-e2ee-key-wrapping-in-id-and-launchpad-2026.md) — primary phishing-resistant key-wrapping layer paired with OPAQUE recovery.
- [IETF X-Wing (`draft-11`) & HPKE (`RFC 9180`): ML-KEM-768 + X25519 Hybrid KEM](./ietf-x-wing-draft-11-and-hpke-rfc9180-ml-kem-768-x25519-hybrid-kem-mal-bind-seed-rules-and-rust-hpke-for-id-and-fleet-2026.md) — post-quantum KEM counterpart alongside `opaque-ke`'s optional ML-KEM integration.
- [Keyhive `0.6`: Keyline Causal Encryption & BeeKEM](./keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md) — local-first group encryption whose root keys need resilient recovery.
- [Evolu: Local-First E2EE SQLite, RBSR & Symmetric PQC Sync](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md) — local-first E2EE key-management comparison point.
- [Noise Protocol (`snow` Rust) & PQNoise ML-KEM](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md) — transport-layer key exchange counterpart.
- [Pubky Homeserver `0.2.0` & SDK: Pkarr, Grant PoP Auth & Guarded Storage](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md) — decentralized homeserver auth & recovery comparison.
- [Biscuit Auth: Datalog Offline Capabilities in Rust & Wasm](./biscuit-auth-datalog-offline-capabilities-rust-wasm-2026.md) — capability authorization layer downstream of session authentication.

## Sources

- [IETF Datatracker — `RFC 9807`: The OPAQUE Augmented PAKE Protocol (Published July 24, 2025)](https://datatracker.ietf.org/doc/rfc9807/history/)
- [IETF Datatracker — Crypto Forum Research Group (`cfrg`)](https://datatracker.ietf.org/rg/cfrg/)
- [GitHub — `facebook/opaque-ke` (`5.0.0-pre.0`, `RUSTSEC-2026-0387`, ML-KEM, MIT/Apache-2.0)](https://github.com/facebook/opaque-ke)
- [GitHub — `facebook/opaque-ke` `CHANGELOG.md` (`4.0.0`–`4.0.1` `RFC 9807` & SIGMA-I)](https://github.com/facebook/opaque-ke/blob/main/CHANGELOG.md)
- [GitHub — `facebook/opaque-ke` `examples/digital_locker.rs`](https://github.com/facebook/opaque-ke/blob/main/examples/digital_locker.rs)
- [Lib.rs — `opaque-ke` Crate Listing](https://lib.rs/crates/opaque-ke)
- [HushBox — What Is OPAQUE Authentication? (March 2026)](https://hushbox.ai/blog/what-is-opaque-authentication/)
- [W3C — Web Authentication Level 3 (Recommendation, August 25, 2026)](https://www.w3.org/TR/webauthn-3/)
- [Safeguard — FIDO2 Explained: WebAuthn Level 3 & CTAP 2.3 (October 2026)](https://safeguard.sh/resources/blog/fido2-explained-webauthn-and-ctap-how-the-authenticator-protocol-works)
