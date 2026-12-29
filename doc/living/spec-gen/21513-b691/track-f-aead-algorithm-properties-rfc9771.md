# RFC 9771: Properties of Authenticated Encryption with Associated Data (AEAD) Algorithms

- **Batch**: `21513-b691` (Track F, cells `F913-F915`)
- **Primary Source**: [RFC 9771](https://www.rfc-editor.org/info/rfc9771/) -- _Properties of Authenticated Encryption with Associated Data (AEAD) Algorithms_, A. Bozhko, Ed., Crypto Forum Research Group (CFRG), IRTF Stream, Informational, May 2025.
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Scope and Conventional AEAD Baseline

RFC 9771 establishes a shared vocabulary for additional properties of nonce-based AEAD algorithms (building on RFC 5116) so that algorithm specifications and protocol designs using AEAD primitives (such as TLS 1.3, IPsec ESP, QUIC, and `pkgs/id` encrypted envelopes) state exact security and implementation requirements without folklore ambiguity.

Under the conventional RFC 5116 interface:

- **Authenticated Encryption**: deterministic mapping `(K, N, A, P) -> C`, where `K` is a fixed-length secret key, `N` is a nonce that MUST be unique per invocation under a given `K`, `A` is associated data (authenticated only), and `P` is plaintext (encrypted and authenticated). By default in RFC 9771, the authentication tag is treated as part of `C`.
- **Authenticated Decryption**: deterministic mapping `(K, N, A, C) -> P | FAIL`, returning `FAIL` if integrity verification fails.
- **Conventional Properties (Section 4.2)** under an active, nonce-respecting adversary in a single-key setting:
  - **Confidentiality**: `IND-CCA` / `IND-CCA2` (passive: `IND-CPA`).
  - **Data Integrity**: `INT-CTXT` (or `AUTH`) over both ciphertext and associated data.
  - **Authenticated Encryption Security**: combined `IND-CPA` + `INT-CTXT` (equivalently `IND-CCA3`).

## 2. Classification of Additional Properties (Section 4.1)

RFC 9771 partitions non-conventional AEAD properties into three classes:

1. **Security properties (Section 4.3)**: address extended threats or stronger adversarial capabilities beyond a single-key, nonce-respecting adversary. Only properties with a published game-based formalization are catalogued.
2. **Implementation properties (Section 4.4)**: enable efficient execution in specific hardware, memory, or streaming regimes without altering the standard AEAD interface.
3. **Additional functionality properties (Appendix A)**: extend the conventional AEAD interface itself (for example, Incremental AEAD with Append/Chop operations, or Robust Authenticated Encryption such as AEZ with caller-selected ciphertext stretch), requiring redefinition of conventional security notions for the new class.

## 3. Security Properties Matrix (Section 4.3)

| Property                          | Formal Notion(s)                                                | Key Guarantee & Distinctions                                                                                                                                                         | Reference Examples / Uses                                                 |
| :-------------------------------- | :-------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------ |
| Blockwise Security (4.3.1)        | `D-LORS-BCPA`, `B-INT-CTXT`, `OAE1` / `OAE2`                    | Security holds when an adversary adaptively chooses later plaintext blocks from earlier ciphertext blocks.                                                                           | Deoxys, SAEF; streaming & constrained devices                             |
| Full Commitment (4.3.2)           | `CMT-4` (or restricted `CMT`)                                   | Hard to find distinct `(K, N, A, P)` tuples yielding the same ciphertext; restrictions MUST be stated explicitly.                                                                    | Ascon, committing GCM / GCM-SIV; message franking                         |
| Key Commitment (4.3.3)            | `CMT-1`                                                         | Hard to find distinct keys encrypting tuples to the same ciphertext. Follows from Full Commitment, not vice versa.                                                                   | Ascon, generic transforms; PAKE, envelope encryption, key rotation        |
| Leakage Resistance (4.3.4)        | `CIL1`, `CIML2`, `CCAL1`, `CCAmL2`                              | Security despite side-channel leakage; MUST NOT require full masking of every primitive; mild implementation assumptions SHOULD be listed; confidentiality still needs fresh nonces. | Ascon, TEDT; smart cards & IoT                                            |
| Multi-user Security (4.3.5)       | `mu-ind` (also multi-user key recovery)                         | Advantage degrades slower than linearly with user count; nonce randomization helps counter-based modes.                                                                              | AES-GCM (with randomized nonces), ChaCha20-Poly1305, AES-GCM-SIV, AEGIS   |
| Nonce Hiding (4.3.6)              | `AE2`                                                           | Ciphertext conceals the nonce; decryption does not take `N` as an external input.                                                                                                    | Hide-Nonce (HN) transforms; privacy-sensitive transports                  |
| Nonce Misuse (4.3.7)              | Resilience: CPA/authenticity/CCA resilience; Resistance: `MRAE` | Resilience protects fresh-nonce messages after repeats; Resistance (stronger, e.g. SIV) protects all non-identical `(N, A, P)` messages.                                             | Resilience: ChaCha20-Poly1305; Resistance: AES-GCM-SIV, Deoxys-II         |
| Quantum Security (4.3.8)          | `Q1` (classical oracle access) vs `Q2` (superposition queries)  | `Q1` covers post-quantum "harvest now, decrypt later"; `Q2` implies `Q1`, not vice versa.                                                                                            | `Q1`: AES-GCM, ChaCha20-Poly1305, OCB, MGM, AES-GCM-SIV, AEGIS; `Q2`: QCB |
| Reforgeability Resilience (4.3.9) | `j-Int-CTXT`                                                    | Finding one forgery does not make subsequent forgeries easy.                                                                                                                         | Deoxys, AEGIS, Ascon; short-tag VoIP/streaming                            |
| RUP Integrity (4.3.10)            | `INT-RUP` (confidentiality: Plaintext Awareness)                | Integrity holds even when unverified plaintext is released on decryption failure.                                                                                                    | GCM, GCM-RUP; bounded-memory streaming                                    |

## 4. Implementation Properties Matrix (Section 4.4)

- **Hardware Efficient (4.4.1)**: optimal area/throughput on target hardware; specifications SHOULD declare minimum platform requirements.
- **Inverse-Free (4.4.2)**: avoids invoking the inverse of the underlying block cipher or sponge permutation (e.g., AES-GCM, ChaCha20-Poly1305, MGM, AEGIS).
- **Lightweight (4.4.3)**: meets NIST Lightweight Cryptography resource-constrained criteria (e.g., OCB, Ascon).
- **Parallelizable / Pipelineable (4.4.4)**: independent computation of ciphertext/plaintext segments (e.g., AES-GCM, ChaCha20-Poly1305, OCB, MGM, AEGIS).
- **Setup-Free (4.4.5)**: negligible per-key setup/storage overhead when switching keys (e.g., ChaCha20-Poly1305, AEGIS, Ascon).
- **Single Pass (4.4.6)**: encryption/decryption completes in one pass over input.
- **Static Associated Data Efficient (4.4.7)**: supports precomputation over repeating `A` (e.g., AES-GCM, ChaCha20-Poly1305, OCB).
- **Streamable / Online (4.4.8)**: constant memory, single one-directional pass emitting output incrementally; pairs closely with Blockwise Security and RUP Integrity.

## 5. Normative Security & Documentation Rules (Section 5 & Section 6)

- Every claimed security property of an AEAD algorithm MUST undergo security analysis under a relevant game-based notion (RFC 9771 RECOMMENDED notions, or an alternative notion with a proof of equivalence or explicit non-equivalence disclosure).
- Specifications SHOULD state separately whether an extended security property covers confidentiality, integrity, or both.
- Applications requesting additional AEAD properties SHOULD justify the deployment and interoperability trade-offs, especially when non-standardized constructions are implied.
- **IANA Considerations (Section 6)**: RFC 9771 defines no IANA actions.

## 6. Conformance Checklist for `developing-today/code`

1. **Envelope & Key-Rotation Specs (`pkgs/id`)**: Any multi-recipient or key-rotating encrypted envelope MUST explicitly declare whether Key Commitment (`CMT-1`) or Full Commitment (`CMT-4`) is required rather than assuming AES-GCM or ChaCha20-Poly1305 provides it natively.
2. **Nonce & Multi-User Accounting**: Protocols sharing a cipher suite across many peers MUST document multi-user usage limits and whether nonce misuse resilience or `MRAE` resistance (e.g., AES-GCM-SIV) is required.
3. **Streaming Decryption Guardrails**: Any streaming decryption path that cannot buffer full ciphertext before tag check MUST either disallow unverified plaintext release or require an `INT-RUP` and `OAE1`/`OAE2` analyzed construction.
4. **Terminology Consistency**: Living crypto docs and design specs in `developing-today/code` SHOULD adopt RFC 9771 Section 4 property names verbatim and separate security properties from implementation properties.
