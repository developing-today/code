# IETF RFC 7714: AES-GCM Authenticated Encryption in SRTP

- **Primary Source**: [IETF RFC 7714](https://www.rfc-editor.org/info/rfc7714/) -- _AES-GCM Authenticated Encryption in the Secure Real-time Transport Protocol (SRTP)_, D. McGrew, K. Igoe (December 2015, Proposed Standard)
- **Batch / Track**: `21513-b622` / Track B (`B823-B825`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Motivation

Base SRTP (RFC 3711) encrypts media payloads with AES Counter Mode (AES-CM) and authenticates packets separately with HMAC-SHA1. RFC 7714 specifies how to use **AES-GCM** (`AEAD_AES_128_GCM` and `AEAD_AES_256_GCM`) as an Authenticated Encryption with Associated Data (AEAD) transform in SRTP and SRTCP, providing confidentiality and integrity in a single cryptographic pass without a separate HMAC authentication tag.

## 2. Core Cryptographic and Packet-Processing Rules

1. **Three Data Classes (Section 5.1)**:
   - **Associated Data (AAD)**: Authenticated but not encrypted (e.g., the RTP fixed header and unencrypted header fields).
   - **Plaintext**: Both encrypted and authenticated (e.g., the RTP payload).
   - **Raw Data**: Neither encrypted nor authenticated (where applicable in packet framing).
2. **Full 16-Octet Authentication Tag (No Truncation)**:
   - Unlike legacy HMAC-SHA1 profiles that truncate tags (e.g., to 80 or 32 bits), RFC 7714 mandates that AES-GCM authentication tags **MUST NOT be truncated** and **MUST be a full 16 octets (128 bits)**.
   - Receivers **MUST NOT** decrypt or release plaintext until the AEAD tag has been validated; invalid packets MUST be discarded and a Validation Error flag raised.
3. **Strict Nonce / IV Reuse Prevention**:
   - Reusing an Initialization Vector (IV) under the same AES-GCM key is catastrophic: it breaks not only confidentiality of the colliding packets but also GCM's GHASH integrity key for all future packets under that `encryption_key`. RFC 7714 defines deterministic IV formation rules for both SRTP (Section 8.1) and SRTCP (Section 9.1) to guarantee uniqueness.
4. **SRTCP Optional Encryption and RTP Padding**:
   - All SRTCP compound packets MUST be authenticated, while encryption remains optional and signaled via the 1-bit Encryption (`E`) flag immediately preceding the 31-bit SRTCP index.
   - Because AES-GCM is a counter-mode stream cipher requiring no block-size padding, RFC 7714 recommends omitting RTP padding unless explicitly needed to disguise plaintext length.

## 3. Engineering Takeaways

- **Verify-Before-Decrypt Discipline**: Always validate the 16-octet GCM tag prior to exposing decrypted media bytes to downstream decoders.
- **Key Rotation**: Track SRTP/SRTCP packet index limits carefully so key derivation or DTLS-SRTP rekeying triggers well before any IV wraparound.
