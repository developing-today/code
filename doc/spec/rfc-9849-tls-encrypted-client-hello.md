# RFC 9849: TLS Encrypted Client Hello

- **Document**: [RFC 9849](https://www.rfc-editor.org/info/rfc9849/)
- **Status**: Proposed Standard (March 2026)
- **Stream / Area / WG**: IETF / Security Area (SEC) / Transport Layer Security (TLS)
- **Authors**: E. Rescorla, K. Oku, N. Sullivan, C. A. Wood
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Topologies

RFC 9849 defines the **Encrypted Client Hello (ECH)** extension for TLS 1.3 (RFC 8446), DTLS 1.3 (RFC 9147), and newer versions. ECH encrypts the sensitive `ClientHelloInner` (including SNI and ALPN) under a server HPKE public key inside an unencrypted `ClientHelloOuter`.

- **Shared Mode**: A single provider acts as both the **client-facing server** and the **backend server** terminating TLS for all domains in the anonymity set.
- **Split Mode**: The **client-facing server** decrypts `ClientHelloInner` and relays it over an authenticated, non-correlatable channel to a physically separate **backend server** that terminates TLS (so the client-facing server never sees application plaintext).

## 2. ECH Configuration (`ECHConfig`) and Mandatory Compliance

- **Version / Extension Codepoint**: `0xfe0d` (`encrypted_client_hello`).
- **Structure**: `ECHConfigList` carries preference-ordered `ECHConfig` entries containing `version`, `length`, and `ECHConfigContents`:
  - `key_config` (`HpkeKeyConfig`): 1-octet `config_id` (allocated distinctly per known config via rejection sampling), `kem_id`, `public_key`, and supported `cipher_suites` (`(kdf_id, aead_id)` pairs).
  - `maximum_name_length`: longest backend server name in the anonymity set (used for padding, not a hard limit).
  - `public_name`: DNS hostname of the client-facing server (valid LDH hostname, never an IPv4 literal).
  - `extensions`: `ECHConfigExtension` list; high-order bit `1` marks mandatory extensions (clients MUST ignore any `ECHConfig` with an unsupported mandatory extension).
- **Mandatory-to-Implement HPKE Suite (Section 9)**:
  - KEM: `DHKEM(X25519, HKDF-SHA256)`
  - KDF: `HKDF-SHA256`
  - AEAD: `AES-128-GCM`

## 3. Wire Protocol, Compression, Padding, and Encryption

- **Extensions & Alerts (Section 11)**:
  - `encrypted_client_hello` (`0xfe0d`, TLS 1.3 `CH, HRR, EE`, `Recommended = Y`): carries `outer` (`cipher_suite`, `config_id`, `enc`, `payload`) or `inner` (`Empty`) in `ClientHello`, `ECHConfigList retry_configs` in `EncryptedExtensions` (valid only on `ClientHelloOuter` rejection), and 8-byte `confirmation` in `HelloRetryRequest`.
  - `ech_outer_extensions` (`0xfd00`, TLS 1.3 `CH` inner-only, `Recommended = Y`): compresses contiguous extensions in `EncodedClientHelloInner` by referencing matching extensions in `ClientHelloOuter` in the same relative order. Server MUST decode in linear time (Appendix A) and abort with `illegal_parameter` on duplicates, out-of-order references, missing extensions, or references to `encrypted_client_hello` (mitigates `O(N*L)` amplification).
  - Alert `ech_required` (`121`, `DTLS-OK = Y`): sent by the client after completing an outer-handshake authentication/retry-config exchange so no application data flows on the outer connection.
- **Padding (Section 6.1.3)**: `EncodedClientHelloInner` appends zero bytes (`max(0, M - D)` for SNI of length `D` or `M + 9` if SNI omitted, then rounded up to a multiple of 32 bytes). Non-zero padding bytes trigger `illegal_parameter`.
- **HPKE Sealing & AAD (Sections 5.2, 6.1.1)**:
  - `SetupBaseS(pkR, "tls ech" || 0x00 || ECHConfig)`
  - `ClientHelloOuterAAD` is the serialized `ClientHelloOuter` with `payload` zeroed; sealing binds outer and inner ClientHellos against malleability.
  - On `HelloRetryRequest`, the client reuses the same HPKE context (next sequence nonce) with empty `enc` (prevents HRR hijack attacks).
- **ClientHelloInner Rules**: MUST NOT offer TLS 1.2 or below; MUST generate a fresh `ClientHelloOuter.random` independent of `ClientHelloInner.random` (prevents client reaction attacks); SHOULD include GREASE `pre_shared_key` in `ClientHelloOuter` when offering a PSK in `ClientHelloInner`; MUST mirror `early_data` in `ClientHelloOuter` when offered in `ClientHelloInner`.

## 4. Acceptance Confirmation, Rejection, Retry, and GREASE

- **ServerHello Confirmation (Section 7.2)**: Backend server zeroes the last 8 bytes of `ServerHello.random`, computes `transcript_ech_conf` over `ClientHelloInner..ServerHello`, and overwrites those 8 bytes with `HKDF-Expand-Label(HKDF-Extract(0, ClientHelloInner.random), "ech accept confirmation", transcript_ech_conf, 8)`.
- **HRR Confirmation (Section 7.2.1)**: Backend server places 8-byte `HKDF-Expand-Label(HKDF-Extract(0, ClientHelloInner1.random), "hrr ech accept confirmation", transcript_hrr_ech_conf, 8)` in the HRR `encrypted_client_hello` extension.
- **Rejection & Retry (Sections 6.1.6-6.1.7)**: On rejection, the client authenticates the outer connection against `public_name` (sending an empty client `Certificate` if requested, ignoring tickets/session IDs, never enabling False Start), aborts with `ech_required`, and retries once on a new transport connection using `retry_configs` (or with ECH disabled if the authenticated server omitted supported `retry_configs`).
- **GREASE ECH (Section 6.2 & Section 11.3)**: Clients without an `ECHConfig` SHOULD send GREASE `encrypted_client_hello` to prevent middlebox ossification; IANA reserves `0x0000` and `0x1A1A..0xFAFA` in the new `TLS ECHConfig Extension` registry for server greasing.
