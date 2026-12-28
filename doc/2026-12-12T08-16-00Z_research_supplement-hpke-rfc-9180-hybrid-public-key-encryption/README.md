# Track B Supplement (B70-B72): Hybrid Public Key Encryption (HPKE, RFC 9180) -- Modes, APIs & PQC Readiness

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Auth, Identity, Cryptography & Access Control) -- `B70`, `B71`, `B72`
- **Created**: 2026-12-12T08:16:00Z

## 1. Scope & Motivation

Bespoke combinations of ECDH, HKDF, and AES-GCM (or ad-hoc ECIES constructions)
are a perennial source of nonce reuse, domain-separation bugs, and missing
sender authentication. Hybrid Public Key Encryption (HPKE, RFC 9180; being
advanced to Standards Track in `draft-ietf-hpke-hpke`) standardizes a clean,
composable asymmetric-plus-symmetric encryption primitive used by TLS Encrypted
Client Hello (ECH), Messaging Layer Security (MLS), and Oblivious HTTP (OHTTP).

## 2. Ciphersuite Primitives & Operating Modes (`B70`)

An HPKE ciphersuite is an explicit triple of 2-byte algorithm identifiers:
`(KEM, KDF, AEAD)` (for example, `DHKEM(X25519, HKDF-SHA256)` + `HKDF-SHA256` +
`ChaCha20Poly1305` or `AES-256-GCM`).

| HPKE Mode                     | Authentication Properties                                             | Typical Use Case                                                                      |
| ----------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| **Base (`mode_base`)**        | Encrypts to recipient public key only; no sender authentication       | Anonymous submission, TLS ECH, OHTTP requests                                         |
| **PSK (`mode_psk`)**          | Mixes a pre-shared key (`psk` + `psk_id`) into the key schedule       | Provisioned devices or services sharing a symmetric key alongside asymmetric rotation |
| **Auth (`mode_auth`)**        | Authenticates sender's KEM private key (requires an Auth-capable KEM) | Mutual-identity sealed envelopes without separate signature overhead                  |
| **AuthPSK (`mode_auth_psk`)** | Combines sender KEM authentication and pre-shared key binding         | High-assurance point-to-point channels                                                |

Primary references:

- IETF RFC 9180 -- Hybrid Public Key Encryption (HPKE): https://www.rfc-editor.org/info/rfc9180/
- IETF HPKE Working Group -- `draft-ietf-hpke-hpke` (Standards Track update): https://datatracker.ietf.org/doc/draft-ietf-hpke-hpke/

## 3. Single-Shot vs. Streaming Contexts & Pitfalls (`B71`)

- **Context Lifecycle & Sequence Limits**: `SetupBaseS`/`SetupBaseR` establish
  a stateful encryption context that derives per-message nonces from a monotonic
  sequence counter. Exceeding the AEAD message limit raises
  `MessageLimitReachedError` and requires re-encapsulation; reusing a context
  state across forks causes catastrophic nonce reuse.
- **Single-Shot APIs (`SealBase`/`OpenBase`)**: Prefer single-shot helpers for
  independent messages/envelopes so each message generates a fresh encapsulated
  key (`enc`) and avoids persisting sequence-number state.
- **Post-Quantum Migration**: Because HPKE abstracts the KEM layer behind a
  clean interface, migrating from classical X25519/P-256 to post-quantum or
  hybrid KEMs (e.g., X-Wing / ML-KEM) only swaps the KEM identifier without
  redesigning the framing or key schedule.

## 4. Applied Cryptography Guidelines for ID (`B72`)

1. **Replace Bespoke ECIES/ECDH+AEAD Wrappers with RFC 9180 HPKE**: Always bind
   application protocol context via HPKE `info` and per-message `aad` parameters
   for explicit domain separation.
2. **Use Single-Shot HPKE for Independent Envelopes & Explicit `mode_auth` or
   Signatures When Sender Identity Matters**: Remember that `mode_base` provides
   confidentiality to the recipient, not sender authenticity.
3. **Serialize Explicit `(KEM, KDF, AEAD)` Suite Identifiers in Envelope
   Headers**: Keep ciphersuite negotiation agile to support future post-quantum
   KEM transitions without breaking wire compatibility.
   | HPKE Mode | Authentication Properties | Typical Use Case |
   | --- | --- | --- |
   | **Base (`mode_base`)** | Encrypts to recipient public key only; no sender authentication | Anonymous submission, TLS ECH, OHTTP requests |
   | **PSK (`mode_psk`)** | Mixes a pre-shared key (`psk` + `psk_id`) into the key schedule | Provisioned devices or services sharing a symmetric key alongside asymmetric rotation |
   | **Auth (`mode_auth`)** | Authenticates sender's KEM private key (requires an Auth-capable KEM) | Mutual-identity sealed envelopes without separate signature overhead |
   | **AuthPSK (`mode_auth_psk`)** | Combines sender KEM authentication and pre-shared key binding | High-assurance point-to-point channels |
