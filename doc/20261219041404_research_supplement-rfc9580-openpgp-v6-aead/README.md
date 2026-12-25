# Research Supplement: RFC 9580 OpenPGP (B502-B504)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b378` / `B502-B504` (Track B)
- **Primary Sources**:
  - IETF RFC 9580, _OpenPGP_ (July 2024; obsoletes RFC 4880, RFC 5581, RFC 6637): https://www.rfc-editor.org/info/rfc9580/
  - IETF Datatracker Document and History for RFC 9580: https://datatracker.ietf.org/doc/rfc9580/ and https://datatracker.ietf.org/doc/rfc9580/history/
  - Follow-on Extension, IETF RFC 9980, _Post-Quantum Cryptography in OpenPGP_: https://www.rfc-editor.org/info/rfc9980/

## 1. Packet Framing and Cryptographic Composition

RFC 9580 (the OpenPGP Crypto Refresh, published July 2024) obsoletes RFC 4880, RFC 5581, and RFC 6637. OpenPGP messages, keyrings, certificates, and detached signatures are streams of typed packets using unsigned big-endian scalars and four body-length encodings (1-octet lengths 0-191, 2-octet lengths 192-8383, 4-octet lengths, or partial/indeterminate-length streaming).

For confidentiality and authentication:

- **Hybrid Single-Use Session Keys**: Each encrypted message generates a fresh random session key; the session key is wrapped per recipient in Public-Key Encrypted Session Key (PKESK) or Symmetric-Key Encrypted Session Key (SKESK) packets, while the payload is encrypted under a message key derived from that session key.
- **Sign-Then-Encrypt**: When combining signatures and confidentiality, the signature is computed over the message and attached first, then message plus signature are encrypted together.
- **Fingerprints vs. Key IDs**: Key IDs are 8-octet scalars and MUST NOT be assumed unique; implementations rely on full key fingerprints, whose derivation depends on the key version.

## 2. Version 6 Packets, v2 SEIPD AEAD, and Modern Curves

RFC 9580 modernizes the packet and algorithm suite:

- **Version 6 Keys, Signatures, PKESK, and SKESK**: Introduces v6 key/certificate formats and v6 PKESK/SKESK packets with clean algorithm-specific layouts.
- **Native Modern Elliptic Curves**: Defines dedicated algorithm-specific wire formats for `X25519` (Section 5.5.5.7), `X448` (Section 5.5.5.8), `Ed25519` (Section 5.5.5.9), and `Ed448` (Section 5.5.5.10).
- **v2 SEIPD AEAD**: Replaces legacy CFB+MDC framing with Authenticated Encryption with Associated Data (`OCB`, `EAX`) in Version 2 Symmetrically Encrypted and Integrity Protected Data (SEIPDv2) packets.
- **Post-Quantum Extensibility**: RFC 9580's v6 key and signature architecture serves as the foundation for RFC 9980 post-quantum composite algorithms (`ML-DSA-65+Ed25519`, `ML-KEM-768+X25519`).

## 3. Architecture and Verification Notes

- Always match keys by full fingerprint rather than 8-octet Key ID to prevent collision/spoofing attacks.
- Prefer v6 keys with `Ed25519`/`X25519` and v2 SEIPD AEAD encryption for new deployments, and avoid compressing attacker-controlled plaintext before encryption in oracle-exposed contexts.
  - IETF RFC 9580, *OpenPGP* (July 2024; obsoletes RFC 4880, RFC 5581, RFC 6637): https://www.rfc-editor.org/info/rfc9580/
  - Follow-on Extension, IETF RFC 9980, *Post-Quantum Cryptography in OpenPGP*: https://www.rfc-editor.org/info/rfc9980/
