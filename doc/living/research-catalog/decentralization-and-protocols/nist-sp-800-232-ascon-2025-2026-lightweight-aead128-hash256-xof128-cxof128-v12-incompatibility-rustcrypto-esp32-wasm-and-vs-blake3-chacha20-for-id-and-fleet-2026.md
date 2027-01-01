# NIST SP 800-232 Ascon (2025–2026): Lightweight AEAD128, Hash256, XOF128, CXOF128, Ascon v1.2 Wire Incompatibility, COSE Standardization, and vs. BLAKE3 / ChaCha20-Poly1305 / AES-GCM for `id` and Fleet

- **Status**: Researched (`2026-12-30`)
- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Primary Targets**: `id`, `fleet`, `launchpad`, homelab embedded/ESP32/mesh firmware
- **Tracking**: `Refs #20785`
- **Next Refresh**: `2027-06-30` (track IETF `draft-ochkas-cose-ascon` RFC publication, OpenSSL/BoringSSL/RustCrypto crate stabilization, and hardware-accelerated MCU benchmarks)

## Executive Summary

On **August 13, 2025**, NIST finalized **Special Publication 800-232**, _Ascon-Based Lightweight Cryptography Standards for Constrained Devices_, standardizing four permutation-based primitives built on a single 320-bit sponge construction: **`Ascon-AEAD128`**, **`Ascon-Hash256`**, **`Ascon-XOF128`**, and **`Ascon-CXOF128`** ([NIST CSRC SP 800-232](https://csrc.nist.gov/pubs/sp/800/232/final), [NIST SP 800-232 PDF](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-232.pdf)). Designed by Christoph Dobraunig, Maria Eichlseder, Florian Mendel, and Martin Schläffer (originally a CAESAR portfolio winner and selected by NIST in February 2023), Ascon provides an **online, single-pass, inverse-free** authenticated cipher and hash/XOF suite tailored for resource-constrained microcontrollers, IoT/IIoT sensors, and RFID/BLE/LoRa links where AES hardware acceleration is absent or code-size/RAM budgets are tight ([Ascon Specification — TU Graz](https://ascon.isec.tugraz.at/specification.html), [Ascon — Wikipedia](<https://en.wikipedia.org/wiki/Ascon_(cipher)>)).

Two 2025–2026 developments matter immediately for engineering teams:

1. **Wire-breaking incompatibility with Ascon v1.2**: NIST SP 800-232 switches byte ordering from **big-endian to little-endian**, updates **initial values (IVs)** for extensibility, standardizes **128-bit block rate (`r = 128`)** for `Ascon-AEAD128`, adds optional **tag truncation** and **nonce masking**, and introduces **`Ascon-CXOF128`**. Any older library still implementing the submitted Ascon v1.2 candidate produces incompatible test vectors and ciphertexts ([ascon/ascon_collection](https://github.com/ascon/ascon_collection), [NIST SP 800-232 PDF](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-232.pdf)).
2. **Active IETF COSE/JOSE wire registration (`2026`)**: **`draft-ochkas-cose-ascon-05`** (October 26, 2026) maps `Ascon-AEAD128` (128-bit and 64-bit tags recommended; 32-bit filter-only), `Ascon-Hash256`, and `Ascon-MAC` into COSE (`RFC 9052`), enabling standardized compact CBOR-encrypted payloads for constrained devices ([IETF draft-ochkas-cose-ascon-05](https://www.ietf.org/archive/id/draft-ochkas-cose-ascon-05.html)).

For `developing-today/code`, the boundary is crisp: **keep BLAKE3/Bao** (see [BLAKE3 / Bao verified streaming](./bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md)) and **AES-256-GCM / ChaCha20-Poly1305** for servers, QUIC/Iroh/NATS, browsers, and Android apps (where SIMD/AES-NI and WebCrypto dominate), and reserve **NIST SP 800-232 Ascon** for constrained **`no_std` Rust** / C microcontrollers (such as ESP32 homelab controllers and low-power mesh/radio nodes) where a single tiny 320-bit permutation replaces separate cipher, MAC, hash, and KDF codebases.

## Architecture & Standardized Primitives

### 1. Unified 320-Bit Sponge Permutation

All four SP 800-232 algorithms share one 320-bit permutation (five 64-bit words: `x0..x4`) composed of round-constant addition, a 5-bit bitsliced substitution layer (S-box with algebraic degree 2, friendly to side-channel masking), and a linear diffusion layer of word rotations/XORs ([NIST SP 800-232 PDF](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-232.pdf), [Ascon Specification](https://ascon.isec.tugraz.at/specification.html)).

- **Inverse-free**: Decryption uses the exact same forward permutation as encryption, avoiding separate inverse S-box/round logic in flash or ASIC gates.
- **Online & single-pass**: Each ciphertext block depends only on the key, nonce, associated data, and preceding plaintext blocks, enabling streaming without buffering full messages in RAM.
- **Extensibility**: SP 800-232 defines round constants for up to **16 rounds** to support future standardized extensions ([NIST SP 800-232 PDF](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-232.pdf)).

### 2. The Four NIST SP 800-232 Algorithms

| Primitive           | Key / Nonce / Tag                                                                                  | Rate / Rounds                                        | Security Strength            | Primary Role                                                                                                 |
| ------------------- | -------------------------------------------------------------------------------------------------- | ---------------------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------ |
| **`Ascon-AEAD128`** | 128-bit key, 128-bit nonce, 128-bit tag (optional truncation `32 <= λ <= 128`; `< 64` discouraged) | `r = 128` bits; `a = 12` outer, `b = 8` inner rounds | 128-bit (single-key)         | Constrained authenticated encryption with associated data (duplex mode); supports optional **nonce masking** |
| **`Ascon-Hash256`** | 256-bit fixed digest                                                                               | Sponge hash                                          | 128-bit collision & preimage | General lightweight hashing without SHA-2/SHA-3 code footprint                                               |
| **`Ascon-XOF128`**  | Variable-length output                                                                             | Sponge XOF                                           | Up to 128-bit                | Key derivation, PRNG expansion, commitment schemes                                                           |
| **`Ascon-CXOF128`** | Variable-length output + user customization string                                                 | Customized sponge XOF                                | Up to 128-bit                | Built-in **domain separation** when hashing/deriving across distinct protocol contexts                       |

Sources: [NIST SP 800-232 PDF](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-232.pdf), [IETF draft-ochkas-cose-ascon-03](https://www.ietf.org/archive/id/draft-ochkas-cose-ascon-03.html), [IETF draft-ochkas-cose-ascon-05](https://www.ietf.org/archive/id/draft-ochkas-cose-ascon-05.html).

## Critical 2025–2026 Implementation & Interoperability Pitfalls

1. **Ascon v1.2 vs. NIST SP 800-232 Wire Breakage**:
   - The submitted Ascon v1.2 candidate (widely implemented in 2021–2024 libraries and tutorials) is **incompatible** with finalized NIST SP 800-232. SP 800-232 switched to **little-endian** byte ordering (matching ARM Cortex-M, RISC-V, and x86 microcontrollers), revised IVs, added tag truncation/nonce masking, and added `Ascon-CXOF128` ([ascon/ascon_collection](https://github.com/ascon/ascon_collection), [NIST SP 800-232 PDF](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-232.pdf)).
   - **Rule**: Verify that any C, Rust, or embedded library explicitly targets **NIST SP 800-232** test vectors—never mix a v1.2 crate with an SP 800-232 peer.
2. **Strict Nonce Uniqueness**: Like AES-GCM and ChaCha20-Poly1305, `Ascon-AEAD128` is a **nonce-based AEAD** (not nonce-misuse-resistant). Reusing a `(key, nonce)` pair leaks plaintext XORs and undermines authenticity. SP 800-232's optional **nonce masking** helps harden against physical side-channel leakage during initialization, not logical nonce reuse.
3. **128-Bit Single-Key Security Ceiling**: `Ascon-AEAD128` and `Ascon-Hash256` target **128-bit classical security** (not 256-bit post-quantum Grover-margin symmetric security). For long-lived high-value server/archive encryption or post-quantum key-hierarchy roots (cf. Keyhive / Peergos), prefer 256-bit keys (AES-256-GCM / XChaCha20-Poly1305) and 256-bit-security hashes (BLAKE3 / SHA-3-256 / SHA-512).
4. **Tag Truncation Hazard**: While SP 800-232 permits tags down to 32 bits (`Ascon-AEAD128/32` in COSE), `draft-ochkas-cose-ascon-05` explicitly marks 32-bit tags as `Filter Only` and discourages `< 64`-bit tags outside tightly rate-limited, risk-analyzed radio links ([draft-ochkas-cose-ascon-05](https://www.ietf.org/archive/id/draft-ochkas-cose-ascon-05.html)).
5. **No Native WebCrypto / TLS 1.3 Cipher Suite**: As of late 2026, browsers (`SubtleCrypto`), TLS 1.3, and QUIC/HTTP/3 do not standardize Ascon cipher suites; running Ascon in JavaScript/Wasm forfeits hardware AES-NI/ARMv8-Crypto acceleration available to WebCrypto AES-GCM.

## Ecosystem, Standards & Library State (Late 2026)

- **Standards**:
  - **NIST SP 800-232** (finalized Aug 13, 2025) ([NIST CSRC](https://csrc.nist.gov/pubs/sp/800/232/final)).
  - **IETF COSE/JOSE**: `draft-ochkas-cose-ascon-05` (Oct 26, 2026) requesting IANA COSE algorithm IDs `35` (`Ascon-AEAD128`), `36` (`Ascon-AEAD128/64`), `37` (`Ascon-AEAD128/32`), plus `Ascon-Hash256` and `Ascon-MAC` ([IETF draft-ochkas-cose-ascon-05](https://www.ietf.org/archive/id/draft-ochkas-cose-ascon-05.html)).
- **Implementations (`SP 800-232`-compliant)**:
  - **C**: `ascon/ascon-c` (official reference and 64-bit optimized Init-Update-Final C implementations) and **wolfSSL** (added April 2025) ([ascon_collection](https://github.com/ascon/ascon_collection), [IoT Security Oct 2026](https://medium.com/fmisec/iot-security-securing-file-transfers-over-untrusted-channels-b5daabe66713)).
  - **Rust**: `sebastinas/ascon-aead` and `sebastinas/ascon-hash` implementing RustCrypto traits for NIST SP 800-232 ([ascon_collection](https://github.com/ascon/ascon_collection)).
  - **Other languages**: TypeScript/JS (`playascon`), pure OCaml (`ocaml-ascon`), Cython/Python (`cyascon`) ([ascon_collection](https://github.com/ascon/ascon_collection)).

## Comparison: Ascon (SP 800-232) vs. BLAKE3, ChaCha20-Poly1305 & AES-GCM

| Dimension                              | NIST SP 800-232 Ascon                                                              | BLAKE3 + Bao ([catalog](./bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md)) | ChaCha20-Poly1305 / XChaCha20               | AES-256-GCM                                                                   |
| -------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------- | ----------------------------------------------------------------------------- |
| **Primitive Scope**                    | Unified AEAD + Hash + XOF + CXOF (one 320-bit permutation)                         | Parallel Merkle-tree Hash + MAC + KDF + XOF (no AEAD)                                      | AEAD only (needs separate hash/KDF)         | AEAD only (needs separate hash/KDF)                                           |
| **Serial vs. Parallel**                | Serial sponge (single-pass, tiny state: 40 bytes)                                  | Tree-parallel (SIMD AVX2/AVX-512/NEON)                                                     | Stream-parallel (SIMD)                      | Block-parallel (AES-NI / ARMv8-Crypto)                                        |
| **Constrained MCU Footprint**          | **Best** (tiny flash/RAM, inverse-free, 64-bit/32-bit bitsliced, masking-friendly) | Good hash, still needs separate AEAD                                                       | Moderate (larger state than Ascon, no hash) | Poor without hardware AES peripheral; software AES vulnerable to cache-timing |
| **Server / Android / Wasm Throughput** | Modest (serial, no hardware ISA instructions yet)                                  | **Best** for large-blob hashing & verified streaming                                       | Fast in software/Wasm/ARM                   | **Best** on AES-NI / ARMv8-Crypto / WebCrypto                                 |
| **Protocol / Standard Fit**            | COSE (`draft-ochkas-cose-ascon`), constrained IoT/MCU framing                      | Iroh blobs, content addressing, verified streaming                                         | WireGuard, Noise, TLS 1.3, QUIC             | TLS 1.3, QUIC, HTTP/3, WebCrypto                                              |

## Cross-Platform, Wasm, Android & `developing-today/code` Relevance

1. **Keep `id` / `fleet` / `launchpad` Web, Android, and Server Crypto on AES-GCM / ChaCha20-Poly1305 + BLAKE3**:
   - In browsers (Cloudflare Workers, WebCrypto), Android, and Linux servers (Iroh, NATS, [Fly.io Corrosion / Quinn QUIC](./flyio-corrosion-cr-sqlite-foca-swim-gossip-and-quinn-quic-global-state-mesh-vs-raft-iroh-gossip-and-nats-for-fleet-and-id-2026.md), [Any-Sync](./any-sync-and-any-store-2025-2026-anytype-e2ee-crdt-dag-drpc-quic-acl-consensus-mit-vs-asal-boundary-and-vs-iroh-willow-automerge-for-id-2026.md)), AES-256-GCM, ChaCha20-Poly1305, and BLAKE3 remain strictly faster, better supported in WebCrypto/TLS/QUIC, and carry 256-bit key margins.
2. **Use NIST SP 800-232 Ascon + COSE for Homelab Embedded & Constrained Mesh Nodes**:
   - For constrained **`no_std` Rust** firmware (such as 3-ESP32 homelab ATX power-control Raft nodes or low-power sensor/mesh frames where flash, RAM, and lack of AES-GCM acceleration matter—note [MDPI Jan 2026 ESP32 measurements](https://www.mdpi.com/2078-2489/17/1/33) showing software AES-GCM dominating per-packet prep latency at ~29.5 ms out of 41.75 ms), pairing **X25519** key exchange with **`Ascon-AEAD128`** + **`Ascon-CXOF128`** (for domain-separated session KDFs) gives a single audited NIST standard with minimal code size and clean COSE framing (`draft-ochkas-cose-ascon-05`).
3. **Domain Separation via `Ascon-CXOF128`**: When building tiny embedded protocols, prefer `Ascon-CXOF128` over ad-hoc prefix concatenation on `Ascon-Hash256` to enforce clean domain separation between MACs, KDF labels, and state hashes.

## Facts vs. Vendor Claims vs. Open Questions

- **Verified Facts**: NIST SP 800-232 published August 13, 2025; four standardized algorithms (`Ascon-AEAD128`, `Ascon-Hash256`, `Ascon-XOF128`, `Ascon-CXOF128`); 320-bit permutation, `r = 128`, `a = 12`, `b = 8`, little-endian byte order, tag truncation (`32–128` bits), optional nonce masking; wire incompatibility with Ascon v1.2; `draft-ochkas-cose-ascon-05` (Oct 26, 2026) COSE registration; `ascon/ascon-c`, `sebastinas/ascon-aead`/`ascon-hash`, and wolfSSL (April 2025) support.
- **Open Questions / Gaps for Next Refresh**: Final IANA COSE/JOSE algorithm numbers upon RFC publication; official RustCrypto org adoption timeline for SP 800-232 crates; head-to-head ESP32-S3 / RP2350 / Cortex-M4 cycle benchmarks comparing SP 800-232 `Ascon-AEAD128` against hardware-accelerated ESP32 AES-GCM and ChaCha20-Poly1305.

## Primary Citations

- [NIST CSRC — SP 800-232: Ascon-Based Lightweight Cryptography Standards for Constrained Devices (Aug 2025)](https://csrc.nist.gov/pubs/sp/800/232/final)
- [NIST SP 800-232 Full Specification PDF (Aug 2025)](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-232.pdf)
- [Ascon Official Specification — TU Graz](https://ascon.isec.tugraz.at/specification.html)
- [ascon/ascon_collection — Official Index of SP 800-232 vs. v1.2 Implementations](https://github.com/ascon/ascon_collection)
- [IETF `draft-ochkas-cose-ascon-05` — Ascon-AEAD128 and Ascon-Hash256 for COSE (Oct 2026)](https://www.ietf.org/archive/id/draft-ochkas-cose-ascon-05.html)
- [IETF `draft-ochkas-cose-ascon-03` — Ascon-AEAD128 for COSE and JOSE (Mar 2026)](https://www.ietf.org/archive/id/draft-ochkas-cose-ascon-03.html)
- [MDPI Information (Jan 2026) — AES-GCM Packet-Preparation Latency on ESP32 IIoT Pipelines](https://www.mdpi.com/2078-2489/17/1/33)
- [Ascon (cipher) — Wikipedia](<https://en.wikipedia.org/wiki/Ascon_(cipher)>)
