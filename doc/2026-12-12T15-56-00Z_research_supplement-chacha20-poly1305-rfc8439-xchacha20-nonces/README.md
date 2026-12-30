# Track B Supplement (B88-B90): ChaCha20-Poly1305 (RFC 8439) & XChaCha20-Poly1305 Nonce Boundaries

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, Identity & Protocol Security) -- `B88`, `B89`, `B90`
- **Created**: 2026-12-12T15:56:00Z

## 1. Scope & Motivation

`AEAD_CHACHA20_POLY1305` (RFC 8439) is a constant-time, software-friendly
authenticated encryption scheme widely deployed in TLS 1.3, QUIC, WireGuard,
and SSH -- especially on CPUs without AES-NI hardware acceleration. Because
ChaCha20 is a stream cipher and Poly1305 is a polynomial one-time MAC derived
from block counter 0, **nonce reuse under the same 256-bit key is catastrophic**
for both confidentiality and authenticity. Choosing between RFC 8439's 96-bit
nonce and XChaCha20-Poly1305's 192-bit nonce depends directly on whether your
protocol maintains a strict monotonic counter or generates random nonces.

## 2. RFC 8439 Construction & One-Time Poly1305 Keying (`B88`)

| Component         | RFC 8439 Specification                                                                                         | Security Boundary                                                                                                             |
| ----------------- | -------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| **Key Size**      | 256 bits (32 bytes)                                                                                            | Single session key used for both ChaCha20 encryption and Poly1305 one-time key derivation                                     |
| **Nonce Size**    | **96 bits (12 bytes)**                                                                                         | MUST be unique per message under a given key; RFC 8439 explicitly warns **NOT** to generate 96-bit nonces randomly at scale   |
| **Block Counter** | **32 bits** (counter `0` derives the 256-bit Poly1305 `(r, s)` one-time key; encryption starts at counter `1`) | Caps a single message at `(2^32 - 1) * 64` bytes (~256 GiB) before counter wrap                                               |
| **Poly1305 Tag**  | 128 bits (16 bytes) over padded AAD, padded ciphertext, and 64-bit little-endian lengths                       | Reusing `(key, nonce)` leaks XOR of plaintexts AND enables recovery of the Poly1305 key `r`, allowing arbitrary tag forgeries |

## 3. Random Nonces & XChaCha20-Poly1305 (`B89`)

- **Why 96-Bit Random Nonces Fail**: By the birthday bound, randomly chosen
  96-bit nonces reach a `2^-32` collision probability after only `~2^32` (~4.3
  billion) messages under one key -- unacceptable for multi-writer stateless
  encryption (e.g., encrypted tokens, object storage, or multi-node databases).
- **XChaCha20-Poly1305 (`draft-irtf-cfrg-xchacha`)**:
  1. Uses a **192-bit (24-byte)** nonce safe for CSPRNG random generation.
  2. Derives a per-message 256-bit subkey via `HChaCha20(key, nonce[0..16])`.
  3. Invokes standard RFC 8439 `AEAD_CHACHA20_POLY1305` with that subkey and
     the remaining 8 nonce bytes prefixed with 4 zero bytes (`0x00000000 || nonce[16..24]`).

## 4. Operational Selection Guide (`B90`)

- **Transport Streams (TLS 1.3, QUIC, WireGuard)**: Use standard **RFC 8439
  ChaCha20-Poly1305** with a strict monotonic sequence counter (or per-sender
  prefix + counter) and rekey well before counter exhaustion.
- **Stateless / Storage / Multi-Producer Encryption**: Use
  **XChaCha20-Poly1305** (192-bit random nonces) or **AES-GCM-SIV** (RFC 8452)
  when monotonic nonce state cannot be reliably synchronized across restarts or
  replicas.
- **Key Commitment Warning**: Like AES-GCM, ChaCha20-Poly1305 is **not**
  key-committing by default; in multi-recipient or password-encrypted envelopes
  where an attacker controls the ciphertext, bind a key-commitment tag (e.g.,
  deriving a commitment block via HKDF) if multi-key collision attacks matter.

## 5. Primary References

- IETF RFC 8439 -- ChaCha20 and Poly1305 for IETF Protocols:
  https://datatracker.ietf.org/doc/html/rfc8439
- IRTF CFRG `draft-irtf-cfrg-xchacha-03` -- XChaCha: eXtended-nonce ChaCha and AEAD_XChaCha20_Poly1305:
  https://datatracker.ietf.org/doc/html/draft-irtf-cfrg-xchacha-03
  | Component | RFC 8439 Specification | Security Boundary |
  | --- | --- | --- |
  | **Key Size** | 256 bits (32 bytes) | Single session key used for both ChaCha20 encryption and Poly1305 one-time key derivation |
  | **Nonce Size** | **96 bits (12 bytes)** | MUST be unique per message under a given key; RFC 8439 explicitly warns **NOT** to generate 96-bit nonces randomly at scale |
  | **Block Counter** | **32 bits** (counter `0` derives the 256-bit Poly1305 `(r, s)` one-time key; encryption starts at counter `1`) | Caps a single message at `(2^32 - 1) * 64` bytes (~256 GiB) before counter wrap |
  | **Poly1305 Tag** | 128 bits (16 bytes) over padded AAD, padded ciphertext, and 64-bit little-endian lengths | Reusing `(key, nonce)` leaks XOR of plaintexts AND enables recovery of the Poly1305 key `r`, allowing arbitrary tag forgeries |
