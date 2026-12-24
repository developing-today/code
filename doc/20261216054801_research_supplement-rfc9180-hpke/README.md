# Research Supplement: RFC 9180 Hybrid Public Key Encryption (HPKE) (B313-B315)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track B (`B313`-`B315`)
- **Batch / Seat**: `21513-b237` (`offset-producer-seat`)
- **Primary Sources**:
  - RFC 9180: Hybrid Public Key Encryption: https://www.rfc-editor.org/info/rfc9180/
  - IETF HPKE draft update (`draft-ietf-hpke-hpke-01`): https://datatracker.ietf.org/doc/html/draft-ietf-hpke-hpke-01

## 1. Core Cryptographic Primitives

RFC 9180 defines a modular hybrid public key encryption scheme composed of three orthogonal primitives combined into a ciphersuite triple `(KEM, KDF, AEAD)`:

- **Key Encapsulation Mechanism (KEM)**: Provides `GenerateKeyPair()`, deterministic `DeriveKeyPair(ikm)` (requiring at least `Nsk` bytes of entropy), `SerializePublicKey(pkX)` (`Npk` bytes) / `DeserializePublicKey(pkXm)`, `Encap(pkR)` / `Decap(enc, skR)` producing an encapsulated ephemeral key (`Nenc` bytes) and a fixed-length shared key, plus optional sender-authenticated `AuthEncap(pkR, skS)` / `AuthDecap(enc, skR, pkS)`. Standard DHKEM suites include `DHKEM(P-256, HKDF-SHA256)`, `DHKEM(P-384, HKDF-SHA384)`, `DHKEM(P-521, HKDF-SHA512)`, and `DHKEM(X25519, HKDF-SHA256)`.
- **Key Derivation Function (KDF)**: Provides `Extract(salt, ikm)` (producing `Nh`-byte pseudorandom key `prk`) and `Expand(prk, info, L)` using HKDF-SHA256, HKDF-SHA384, or HKDF-SHA512 with labeled domain separation bound to the ciphersuite ID.
- **AEAD Encryption (RFC 5116)**: Provides `Seal(key, nonce, aad, pt)` and `Open(key, nonce, aad, ct)` with key length `Nk`, nonce length `Nn`, and authentication tag length `Nt` (`16` bytes for AES-128-GCM, AES-256-GCM, and ChaCha20Poly1305).

## 2. Two-Step Context Setup and Key Schedule

HPKE separates asymmetric setup from symmetric message protection so applications can amortize public-key cost across multiple messages:

1. **KeySchedule inputs**: A one-byte `mode` identifier (Base, PSK, Auth, AuthPSK in RFC 9180), the KEM shared key, optional application-supplied `info` (default empty), and optional pre-shared key (`psk` + `psk_id`).
2. **Role-specific stateful contexts**: Setup produces unidirectional `ContextS` (sender) and `ContextR` (recipient) objects storing the derived AEAD key, `base_nonce`, a monotonically increasing sequence number `seq`, and exporter key material.

## 3. Stateful Encryption, Nonce Construction, and Exporter Interface

- **Per-message nonce derivation**: Each `ContextS.Seal(aad, pt)` or `ContextR.Open(aad, ct)` computes the AEAD nonce by XORing `base_nonce` with the big-endian encoding of the current `seq` counter, then increments `seq`.
- **Overflow protection**: If `seq` would overflow, `IncrementSeq()` MUST fail and raise `MessageLimitReachedError`; implementations MUST never wrap or reuse a nonce.
- **Strict directionality and ordering**: `ContextS` MUST NOT be used for decryption and `ContextR` MUST NOT be used for encryption. Applications must preserve message order so sender and recipient sequence numbers remain aligned.
- **Exporter interface**: Higher-level protocols reusing HPKE key exchange can derive independent application keying material via the context's export interface without disturbing AEAD encryption state.

## 4. Spec-Gen Design Implications

1. **Explicit suite binding**: Protocol specs using HPKE must pin the exact `(KEM, KDF, AEAD)` triple and domain-separated `info` string rather than allowing unauthenticated suite negotiation.
2. **Statefulness boundary**: Single-shot encryption requires fresh ephemeral encapsulation per message; multi-message contexts require explicit sequence-order guarantees and overflow error handling.
3. **Buffer sizing**: Ciphertext buffers must always allocate `len(pt) + Nt` (`+ 16` bytes for standard AEADs) to prevent tag truncation or buffer overruns.
