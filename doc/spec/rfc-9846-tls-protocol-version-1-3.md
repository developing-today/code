# RFC 9846: The Transport Layer Security (TLS) Protocol Version 1.3

- **Document:** RFC 9846 (Proposed Standard, Internet Standards Track, IETF TLS Working Group, SEC Area)
- **Author:** E. Rescorla (Independent)
- **Published:** July 2026 (formerly `draft-ietf-tls-rfc8446bis`)
- **Obsoletes:** RFC 5077, RFC 5246, RFC 6961, RFC 7627, RFC 8422, RFC 8446
- **Updates:** RFC 5705, RFC 6066
- **Canonical URLs:** https://datatracker.ietf.org/doc/html/rfc9846 , https://www.rfc-editor.org/info/rfc9846/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Relationship to RFC 8446

RFC 9846 is the revised, backward-compatible specification of **TLS 1.3** (`0x0304`) that obsoletes both the original TLS 1.3 specification (RFC 8446) and TLS 1.2 plus legacy TLS extensions (RFCs 5077, 5246, 6961, 7627, 8422). It retains wire compatibility with RFC 8446 while tightening security requirements, fixing vector bounds, generalizing asymmetric key exchange for KEMs, and replacing "master" secret terminology with "main" (while preserving wire HKDF labels such as `"exp master"` and `"res master"` for compatibility).

### 1.1 Specific Technical Changes from RFC 8446 (Section 1.2)

1. **Forbid KeyShare reuse:** Clients and servers MUST NOT reuse a `KeyShare` across multiple connections (peers MUST still tolerate reuse for RFC 8446 interoperability).
2. **Forbid TLS 1.0 and 1.1 negotiation:** Aligned with RFC 8996 deprecation.
3. **PSK + HelloRetryRequest hash clarity:** Clarified transcript hash calculation and binder hash rules when `HelloRetryRequest` occurs.
4. **Ignore NewSessionTicket without resumption:** Clients that do not support resumption MUST silently ignore `NewSessionTicket`.
5. **Mandatory key-usage enforcement:** Upgraded key update / connection closure before exceeding AEAD key usage limits to **MUST** (and clarified that limits apply to early data, where `KeyUpdate` is impossible).
6. **KeyUpdate epoch bound:** Sending implementations MUST NOT allow the key-update epoch to exceed `2^48 - 1` (receivers MUST NOT enforce this cap to allow future wider-key ciphers).
7. **Alert refinements:** Restored `close_notify` level as `warning`; clarified that `user_canceled` MUST be followed by `close_notify` and SHOULD be ignored while reading until `close_notify`; added `general_error(117)` alert.
8. **Vector length bound fixes:** Corrected `CertificateRequest.extensions` lower bound to `0`, `ClientHello.extensions` lower bound to `7`, and `NewSessionTicket.extensions` upper bound.
9. **KEM-ready asymmetric language:** Generalized "(EC)DHE" wording to "asymmetric key exchange" to accommodate post-quantum KEM extensions.
10. **RSA-PSS alignment:** Removed text requiring RSA-PSS per RFC 9963.

## 2. Handshake Protocol and Message Flow

TLS 1.3 separates the handshake into three phases:

1. **Key Exchange:** `ClientHello` -> optional `HelloRetryRequest` (encoded as `ServerHello` with `random = SHA-256("HelloRetryRequest")`, `CF 21 AD 74 ... 33 9C`) + retried `ClientHello` -> `ServerHello`. Everything after `ServerHello` is encrypted under handshake traffic keys.
2. **Server Parameters:** `EncryptedExtensions` (mandatory) and optional `CertificateRequest`.
3. **Authentication:** `Certificate`, `CertificateVerify` (signature over 64x `0x20` + `"TLS 1.3, server CertificateVerify"` or `"TLS 1.3, client CertificateVerify"` + `0x00` + `Transcript-Hash`), and `Finished` (HMAC of `Hash.length` bytes, not 12 bytes).

### 2.1 Version Negotiation and Downgrade Protection

- `ClientHello.legacy_version` and `ServerHello.legacy_version` MUST be `0x0303`; version negotiation uses the `supported_versions(43)` extension (`0x0304` for TLS 1.3).
- `ClientHello.legacy_compression_methods` MUST be a single `0x00` byte; renegotiation is forbidden in TLS 1.3.
- **Downgrade sentinel:** A TLS 1.3 server negotiating TLS 1.2 MUST set the last 8 bytes of `ServerHello.random` to `44 4F 57 4E 47 52 44 01` (`DOWNGRD`); below TLS 1.2 (forbidden), `44 4F 57 4E 47 52 44 00`. TLS 1.3 clients MUST check and abort with `illegal_parameter`.

### 2.2 PSK Resumption and 0-RTT Anti-Replay (Sections 2.2, 2.3, 4.3.10, 4.3.11, 8)

- `pre_shared_key(41)` MUST be the last extension in `ClientHello` and MUST be accompanied by `psk_key_exchange_modes(45)` (`psk_ke(0)` or `psk_dhe_ke(1)`).
- `NewSessionTicket` caps `ticket_lifetime` at `604800` seconds (7 days); `obfuscated_ticket_age` adds a per-ticket random `ticket_age_add` modulo `2^32` to ticket age in milliseconds.
- **0-RTT security:** Provides neither forward secrecy (unless single-use server-DB tickets are deleted on use) nor cross-connection replay protection. Servers MUST guarantee at-most-once 0-RTT acceptance per server instance (via single-use tickets, bounded-window `ClientHello` recording keyed only on validated fields such as `ClientHello.random` or the validated binder, and ticket-age freshness checks). Clients MUST only send replay-safe early data and MUST NOT automatically resend rejected early data if the negotiated ALPN differs.

## 3. Record Protocol and Key Usage Limits (Section 5)

- **Content types:** `change_cipher_spec(20)` (compatibility-only single byte `0x01`, dropped silently between initial `ClientHello` and peer `Finished`), `alert(21)`, `handshake(22)`, `application_data(23)`.
- **AEAD-only protection:** `TLSCiphertext` sets outer `opaque_type = 23` and `legacy_record_version = 0x0303`; authenticates `opaque_type || legacy_record_version || length` as AAD; encrypts `TLSInnerPlaintext = content || inner_type || zeros[padding]`.
- **Size limits:** `TLSPlaintext.length <= 2^14` (16,384 bytes); `TLSCiphertext.length <= 2^14 + 256` (max 1-byte inner type + 255-byte AEAD expansion). Exceeding triggers `record_overflow`.
- **Per-record nonce:** 64-bit sequence number (reset to 0 on every key change; MUST rekey or close before wrapping) zero-padded on the left to `iv_length = max(8, N_MIN)` and XORed with static `[sender]_write_iv`.
- **Key usage limits (Section 5.5):** For AES-GCM, encrypt at most `2^24.5` (~24 million) full-size records per key set (`~2^-57` AE margin); MUST send `KeyUpdate` or close before reaching limits.

## 4. HKDF Key Schedule and Exporters (Section 7)

All key derivation uses HKDF (RFC 5869) with the negotiated cipher suite hash:

- `HKDF-Expand-Label(Secret, Label, Context, Length)` encodes `uint16 length`, `"tls13 " + Label`, and `Context`.
- **Three-stage chain:**
  1. `Early Secret = HKDF-Extract(0, PSK_or_0)` -> `binder_key` (`"ext binder"` / `"res binder"`), `client_early_traffic_secret` (`"c e traffic"`), `early_exporter_secret` (`"e exp master"`).
  2. `Handshake Secret = HKDF-Extract(Derive-Secret(Early, "derived", ""), AsymmetricSharedSecret_or_0)` -> `client_handshake_traffic_secret` (`"c hs traffic"`), `server_handshake_traffic_secret` (`"s hs traffic"`).
  3. `Main Secret = HKDF-Extract(Derive-Secret(Handshake, "derived", ""), 0)` -> `client/server_application_traffic_secret_0` (`"c ap traffic"` / `"s ap traffic"`), `exporter_secret` (`"exp master"`), `resumption_secret` (`"res master"`).
- **Traffic keys:** `[sender]_write_key = HKDF-Expand-Label(Secret, "key", "", key_length)` and `[sender]_write_iv = HKDF-Expand-Label(Secret, "iv", "", iv_length)`.
- **Traffic secret rotation:** `secret_N+1 = HKDF-Expand-Label(secret_N, "traffic upd", "", Hash.length)`.
- **Exporters (updates RFC 5705):** `TLS-Exporter(label, context_value, key_length) = HKDF-Expand-Label(Derive-Secret(Secret, label, ""), "exporter", Hash(context_value), key_length)`. Absent context and empty context now produce identical output.

## 5. Compliance Requirements and Protocol Invariants (Section 9)

- **MTI Cipher Suites:** MUST implement `TLS_AES_128_GCM_SHA256`; SHOULD implement `TLS_AES_256_GCM_SHA384` and `TLS_CHACHA20_POLY1305_SHA256`.
- **MTI Signatures and Groups:** MUST support `rsa_pkcs1_sha256` (certs), `rsa_pss_rsae_sha256` (certs and `CertificateVerify`), `ecdsa_secp256r1_sha256`, and `secp256r1`; SHOULD support `X25519` (RFC 7748, checking for all-zero shared secret). MD5 MUST be rejected (`bad_certificate`); SHA-1 is forbidden in `CertificateVerify` and deprecated in certificates.
- **MTI Extensions:** `supported_versions`, `cookie`, `signature_algorithms`, `signature_algorithms_cert`, `supported_groups`, `key_share`, and `server_name`.
- **Invariants (Section 9.3):** Clients MUST support all non-GREASE (RFC 8701) parameters they advertise; servers MUST ignore unrecognized cipher suites/extensions; non-terminating middleboxes MUST forward unknown parameters and all subsequent traffic unmodified.

## 6. Alert Protocol and IANA Considerations

- All Section 6.2 error alerts (including newly added `general_error(117)`) MUST be sent with `AlertLevel = fatal(2)` and treated as fatal on receipt regardless of level.
- `decode_error(50)` signals syntax/length/trailing-data errors; `illegal_parameter(47)` signals syntactically valid but semantically invalid values; `decrypt_error(51)` signals handshake crypto verification failure; `bad_record_mac(20)` signals record AEAD failure.
- **IANA:** Replaces RFC 8446/8447 references across TLS Cipher Suites, ContentType, Alerts, HandshakeType, ExtensionType, SignatureScheme, NamedGroup, and related registries.
