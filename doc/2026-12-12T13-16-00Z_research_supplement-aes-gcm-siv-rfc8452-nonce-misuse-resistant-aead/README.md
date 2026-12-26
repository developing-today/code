# Track B Supplement (B82-B84): AES-GCM-SIV (RFC 8452) -- Nonce-Misuse-Resistant AEAD & POLYVAL

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, Authentication & Protocol Security) -- `B82`, `B83`, `B84`
- **Created**: 2026-12-12T13:16:00Z

## 1. Scope & Motivation

Standard AES-GCM is brittle under nonce reuse: encrypting two different
plaintexts with the same key and 96-bit nonce leaks the XOR of the plaintexts
and allows an attacker to recover the GHASH authentication key, enabling
arbitrary ciphertext forgeries. AES-GCM-SIV (RFC 8452 -- Gueron, Langley, and
Lindell, 2019) provides **nonce-misuse-resistant** authenticated encryption
(`AEAD_AES_128_GCM_SIV` and `AEAD_AES_256_GCM_SIV`): repeating a nonce leaks
only whether two `(AAD, plaintext)` inputs are identical, without revealing
plaintext XORs or compromising authentication keys.

## 2. Construction, POLYVAL & AES-GCM Comparison (`B82`)

| Property                         | Standard AES-GCM                                                           | AES-GCM-SIV (RFC 8452)                                                                                                                                      |
| -------------------------------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Per-Nonce Key Derivation**     | Uses the static key directly for CTR and GHASH                             | Derives fresh per-nonce **message-encryption key** and **message-authentication key** from the key-generating key and 96-bit nonce                          |
| **Authenticator & Input**        | GHASH computed over **ciphertext** + AAD                                   | **POLYVAL** (byte-reversed GHASH over $GF(2^{128})$) computed over **plaintext** + AAD                                                                      |
| **Synthetic IV / Counter Block** | Derived directly from nonce + counter                                      | 128-bit tag = `AES_ENC(msg_enc_key, (POLYVAL XOR nonce) & mask)` becomes both the authentication tag and the initial CTR block (with top bit set)           |
| **Nonce-Reuse Failure Mode**     | Catastrophic (plaintext XOR leak + GHASH key recovery / universal forgery) | Minimal deterministic leak (equality of identical `(nonce, AAD, plaintext)` tuples only)                                                                    |
| **Pass Count & Throughput**      | Single-pass streaming encryption/decryption                                | **Two-pass encryption** (must hash full plaintext before encrypting); decryption is ~5% slower than AES-GCM on multi-KB messages, encryption ~2/3 the speed |

Key parameters & usage bounds (RFC 8452):

- **Algorithms**: `AEAD_AES_128_GCM_SIV` (16-byte key) and
  `AEAD_AES_256_GCM_SIV` (32-byte key); both use a **96-bit (12-byte) nonce**
  and produce a **128-bit (16-byte) tag** appended to the ciphertext.
- **Usage Limits**: RFC 8452 recommends random 96-bit nonces, limiting a single
  key to at most $2^{50}$ encrypted messages, and avoiding repeating any
  specific nonce more than $2^8$ times under one key.

Primary references:

- RFC 8452 -- AES-GCM-SIV: Nonce Misuse-Resistant Authenticated Encryption (Gueron, Langley, Lindell, April 2019): https://www.rfc-editor.org/info/rfc8452/
- IETF 127 IPSECME -- Using AES-GCM-SIV in IKEv2 and ESP (design & comparison with AES-GCM): https://datatracker.ietf.org/meeting/127/materials/slides-127-ipsecme-aes-gcm-siv-for-ipsec-00

## 3. Common Usage Pitfalls (`B83`)

- **Attempting Online Streaming Encryption on Huge Payloads**: Because POLYVAL
  authenticates the full plaintext before CTR encryption starts, AES-GCM-SIV
  requires buffering the plaintext (or chunking large files into independent
  AEAD frames with chunk-index AAD).
- **Treating Misuse Resistance as License for Static Nonces**: Using a constant
  all-zero nonce turns AES-GCM-SIV into deterministic encryption, leaking
  message equality across identical plaintexts; still generate fresh random
  96-bit nonces whenever possible.
- **Truncating the 128-Bit Tag**: The tag doubles as the CTR initial counter
  block and must remain 16 bytes; never truncate AES-GCM-SIV tags.

## 4. AEAD Selection Guidelines for ID (`B84`)

1. **Prefer AES-GCM-SIV Over Plain AES-GCM for Stateless, Multi-Writer, or
   Random-Nonce Encryption**: Eliminate catastrophic nonce-collision failure
   modes in database field encryption, KMS envelopes, and stateless tokens
   where strict monotonic counters are hard to maintain across restarts or
   VM snapshots.
2. **Chunk Large Payloads Into Bounded Frames**: For multi-megabyte streams,
   encrypt fixed-size chunks (e.g., 64 KiB) with sequence number and final-chunk
   flag bound in AAD so two-pass memory overhead stays bounded.
3. **Rotate Keys Well Before Volume Bounds**: Enforce automated key rotation
   and key-ID versioning so no single key approaches RFC 8452's $2^{50}$
   message limit.
   | Property | Standard AES-GCM | AES-GCM-SIV (RFC 8452) |
   | --- | --- | --- |
   | **Per-Nonce Key Derivation** | Uses the static key directly for CTR and GHASH | Derives fresh per-nonce **message-encryption key** and **message-authentication key** from the key-generating key and 96-bit nonce |
   | **Authenticator & Input** | GHASH computed over **ciphertext** + AAD | **POLYVAL** (byte-reversed GHASH over $GF(2^{128})$) computed over **plaintext** + AAD |
   | **Synthetic IV / Counter Block** | Derived directly from nonce + counter | 128-bit tag = `AES_ENC(msg_enc_key, (POLYVAL XOR nonce) & mask)` becomes both the authentication tag and the initial CTR block (with top bit set) |
   | **Nonce-Reuse Failure Mode** | Catastrophic (plaintext XOR leak + GHASH key recovery / universal forgery) | Minimal deterministic leak (equality of identical `(nonce, AAD, plaintext)` tuples only) |
   | **Pass Count & Throughput** | Single-pass streaming encryption/decryption | **Two-pass encryption** (must hash full plaintext before encrypting); decryption is ~5% slower than AES-GCM on multi-KB messages, encryption ~2/3 the speed |
