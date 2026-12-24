# RFC 9180: Hybrid Public Key Encryption (HPKE)

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b216` / Track B (`B286`-`B288`)
- **Primary References**:
  - R. Barnes, K. Bhargavan, B. Lipp, C. Wood, _Hybrid Public Key Encryption_, IRTF CFRG RFC 9180, Informational, February 2022 (`https://www.rfc-editor.org/info/rfc9180/`).
  - IETF HPKE Working Group successor draft (`https://datatracker.ietf.org/doc/html/draft-ietf-hpke-hpke-05`).

## 1. Modular Construction (KEM + KDF + AEAD)

RFC 9180 defines a standard two-step Hybrid Public Key Encryption construction -- first establishing a shared encryption context, then encrypting or decrypting arbitrary-length plaintexts -- composed from three independent cryptographic primitives:

1. **KEM (Key Encapsulation Mechanism)**: Produces an encapsulated key `enc` and shared keying material (e.g., DHKEM over ECDH / X25519).
2. **KDF (Key Derivation Function)**: Combines KEM output, mode byte, application `info`, and optional PSK inputs via a common `KeySchedule` (e.g., HKDF-SHA2).
3. **AEAD (Authenticated Encryption with Associated Data)**: Encrypts and authenticates plaintexts with tag length `Nt = 16` bytes for all RFC 9180 AEADs (e.g., AES-128-GCM, ChaCha20Poly1305).

## 2. Four Operational Modes

1. **`mode_base` (`0x00`)**: Encryption to a recipient public key (`SetupBaseS` / `SetupBaseR`). Does **not** authenticate sender identity.
2. **`mode_psk` (`0x01`)**: Authenticates sender possession of a pre-shared key (`psk` and `psk_id` MUST appear together or not at all, enforced by `VerifyPSKInputs()`).
3. **`mode_auth` (`0x02`)**: Authenticates sender via a sender KEM key pair (requires a KEM supporting `AuthEncap()` / `AuthDecap()`).
4. **`mode_auth_psk` (`0x03`)**: Combines both sender asymmetric authentication and PSK authentication.

## 3. Unidirectional Contexts and Sequence-Number Nonce Safety

- **Strict Directionality**: A sender context (`ContextS.Seal`) MUST NOT be used for decryption, and a recipient context (`ContextR.Open`) MUST NOT be used for encryption. Higher-level protocols needing bidirectional or auxiliary keys MUST use the key-export interface instead.
- **Deterministic Nonce Derivation**: Each AEAD operation computes its nonce by XORing `base_nonce` with the big-endian encoding of a monotonic sequence number `seq` (starting at `0`), incrementing `seq` on every call.
- **Overflow Fail-Closed**: If `IncrementSeq()` would overflow `seq`, `ContextS.Seal()` and `ContextR.Open()` MUST fail with an error rather than reusing a nonce. Applications are responsible for preserving message order so sender and recipient sequence numbers stay aligned.

## 4. Spec-Gen and Verification Implications

- Protocol specs embedding HPKE should explicitly declare the `(KEM, KDF, AEAD)` suite tuple, verify `AuthEncap`/`AuthDecap` availability before selecting `Auth`/`AuthPSK` modes, enforce paired `psk`/`psk_id` validation, and mandate fail-closed `seq` overflow checks and unidirectional context separation.
