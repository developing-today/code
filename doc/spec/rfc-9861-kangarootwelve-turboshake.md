# RFC 9861: KangarooTwelve and TurboSHAKE

- **RFC**: [RFC 9861](https://www.rfc-editor.org/info/rfc9861/) (DOI `10.17487/RFC9861`)
- **Published**: October 2025
- **Authors**: B. Viguier, D. Wong (Ed.), G. Van Assche (Ed.), Q. Dang (Ed.), J. Daemen (Ed.)
- **Stream / Research Group**: IRTF / Crypto Forum Research Group (CFRG)
- **Category**: Informational (IRTF consensus; not an IETF Standard)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785` (Batch `21513-b712`, Track A `A943-A945`)

## 1. Overview and Family Parameters

RFC 9861 defines four eXtendable-Output Functions (XOFs) built on the 12-round reduced permutation `Keccak-p[1600, n_r=12]` (the last 12 rounds of the 24-round permutation in NIST FIPS 202): **TurboSHAKE128**, **TurboSHAKE256**, **KT128**, and **KT256** (Sections 1-3). Halving the round count yields roughly 2x throughput over SHAKE128/SHAKE256 while preserving the same claimed security strength, avoiding length-extension weaknesses, and retaining algebraic degree 2 per round for side-channel masking suitability (Section 1).

| Function        | Underlying Primitive             | Rate `r`                 | Capacity `c`        | Claimed Security Strength   | PQ Level (at min collision output) |
| --------------- | -------------------------------- | ------------------------ | ------------------- | --------------------------- | ---------------------------------- |
| `TurboSHAKE128` | `Keccak-p[1600, 12]` sponge      | 168 bytes (1344 bits)    | 32 bytes (256 bits) | 128 bits (same as SHAKE128) | NIST PQ Level 2 (`L >= 32` bytes)  |
| `TurboSHAKE256` | `Keccak-p[1600, 12]` sponge      | 136 bytes (1088 bits)    | 64 bytes (512 bits) | 256 bits (same as SHAKE256) | NIST PQ Level 5 (`L >= 64` bytes)  |
| `KT128`         | Sakura tree over `TurboSHAKE128` | 168 bytes (chunk 8192 B) | 32 bytes (CV 32 B)  | 128 bits (same as SHAKE128) | NIST PQ Level 2 (`L >= 32` bytes)  |
| `KT256`         | Sakura tree over `TurboSHAKE256` | 136 bytes (chunk 8192 B) | 64 bytes (CV 64 B)  | 256 bits (same as SHAKE256) | NIST PQ Level 5 (`L >= 64` bytes)  |

## 2. TurboSHAKE Specification (Section 2)

- **Interface**: `TurboSHAKE(M, D, L)` accepts message byte string `M`, optional domain separation byte `D` in `[0x01..0x7F]` (default `0x1F`; MUST be `0x1F` if the API omits `D`), and positive integer output byte length `L` (Section 2.1).
- **XOF Prefix Property**: For `L1 < L2`, `TurboSHAKE(M, D, L1)` equals the first `L1` bytes of `TurboSHAKE(M, D, L2)`. Incremental input and incremental output APIs MUST produce identical results to single-shot calls.
- **Padding and Sponge Operation (Section 2.2)**: Form `M' = M || D`. Pad `M'` with zero bytes to a multiple of the rate (`168` bytes for TurboSHAKE128, `136` bytes for TurboSHAKE256; no zero bytes added if already a multiple), then XOR `0x80` into the final byte of the padded buffer. This implements `pad10*1` while embedding domain separation in `D` (which cannot be `0x00` and cannot have its MSB set). Initialize the 200-byte state to all zeros, absorb each rate-sized block via XOR followed by `KP(state)`, then squeeze `r` bytes per `KP(state)` call until `L` bytes are produced.

## 3. KangarooTwelve (`KT128` and `KT256`) Tree Hashing (Section 3)

- **Interface**: `KT(M, C, L)` accepts message `M`, optional customization string `C` (default empty byte string `""`), and output byte length `L` (Section 3.1).
- **Reversible Input Merge**: `S = M || C || length_encode(|C|)` where `length_encode(x)` encodes `0 <= x < 256**255` in big-endian minimal bytes followed by the byte count `n` (e.g., `length_encode(0) = 0x00`, `length_encode(12) = 0x0C 0x01`, `length_encode(65538) = 0x01 0x00 0x02 0x03`, Section 3.3).
- **Short Message Path (`|S| <= 8192` bytes)**: Zero tree overhead. Output is `TurboSHAKE(S, 0x07, L)` (`SingleNode` domain byte `0x07`).
- **Parallel Tree Path (`|S| > 8192` bytes)**: Split `S` into `n` chunks `S_0 || S_1 || ... || S_(n-1)` of 8192 bytes (`|S_(n-1)| <= 8192`). For `i = 1..n-1`, compute chaining values in parallel (e.g., via SIMD):
  - `KT128`: `CV_i = TurboSHAKE128(S_i, 0x0B, 32)` (Section 3.2)
  - `KT256`: `CV_i = TurboSHAKE256(S_i, 0x0B, 64)` (Section 3.4)
    Construct `FinalNode = S_0 || 0x03 0x00^7 || CV_1 || ... || CV_(n-1) || length_encode(n - 1) || 0xFF 0xFF` and return `TurboSHAKE(FinalNode, 0x06, L)`.

### Tree Mode Domain Separation Bytes (Table 2)

| Node Role          | Domain Separation Byte |
| ------------------ | ---------------------- |
| `SingleNode`       | `0x07`                 |
| `IntermediateNode` | `0x0B`                 |
| `FinalNode`        | `0x06`                 |

## 4. HopMAC Construction (Section 4)

RFC 9861 recommends **HopMAC** for MAC computation with KT128/KT256:

- `HopMAC128(Key, M, C, L) = KT128(Key, KT128(M, C, 32), L)`
- `HopMAC256(Key, M, C, L) = KT256(Key, KT256(M, C, 64), L)`

Because the inner call is keyless, side-channel attack (SCA) protection is required only on the outer call (a single permutation execution when `|Key| <= 69` bytes). For short messages, keyed MACs may also place `Key` in the customization string (`KT128(M, Key, L)`).

## 5. Selected Canonical Test Vectors (Section 5)

- `TurboSHAKE128(M="", D=0x1F, L=32)`: `1E 41 5F 1C 59 83 AF F2 16 92 17 27 7D 17 BB 53 8C D9 45 A3 97 DD EC 54 1F 1C E4 1A F2 C1 B7 4C`
- `TurboSHAKE256(M="", D=0x1F, L=64)`: `36 7A 32 9D AF EA 87 1C 78 02 EC 67 F9 05 AE 13 C5 76 95 DC 2C 66 63 C6 10 35 F5 9A 18 F8 E7 DB 11 ED C0 E1 2E 91 EA 60 EB 6B 32 DF 06 DD 7F 00 2F BA FA BB 6E 13 EC 1C C2 0D 99 55 47 60 0D B0`
- `KT128(M="", C="", L=32)`: `1A C2 D4 50 FC 3B 42 05 D1 9D A7 BF CA 1B 37 51 3C 08 03 57 7A C7 16 7F 06 FE 2C E1 F0 EF 39 E5`
- `KT256(M="", C="", L=64)`: `B2 3D 2E 9C EA 9F 49 04 E0 2B EC 06 81 7F C1 0C E3 8C E8 E9 3E F4 C8 9E 65 37 07 6A F8 64 64 04 E3 E8 B6 81 07 B8 83 3A 5D 30 49 0A A3 34 82 35 3F D4 AD C7 14 8E CB 78 28 55 00 3A AE BD E4 A9`

## 6. IANA Considerations (Section 6)

- **Named Information Hash Algorithm Registry**: `k12-256` (`KT128` with `C=""`, `L=32`) and `k12-512` (`KT256` with `C=""`, `L=64`).
- **COSE Algorithms Registry (Table 3)**:

| Name            | Value  | Description         | Capabilities |
| --------------- | ------ | ------------------- | ------------ |
| `TurboSHAKE128` | `-261` | `TurboSHAKE128 XOF` | `[kty]`      |
| `TurboSHAKE256` | `-262` | `TurboSHAKE256 XOF` | `[kty]`      |
| `KT128`         | `-263` | `KT128 XOF`         | `[kty]`      |
| `KT256`         | `-264` | `KT256 XOF`         | `[kty]`      |

## 7. Security Considerations (Section 7)

- **Output Length Sizing**: For `s`-bit security (`s = 128` or `256`), `L` MUST be at least `s` bits for (second) preimage resistance, `s + log_2(T)` bits against multi-target preimage attacks with `T` targets, and `2*s` bits for collision resistance.
- **KDF Usage**: All four XOFs may serve directly as KDFs when the input is an injective encoding of secret material (with sufficient min-entropy, e.g., DH/ECDH shared secrets) and diversification context.
- **Domain Separation Collision Avoidance**: Protocols combining `KT128` with `TurboSHAKE128` (or `KT256` with `TurboSHAKE256`) SHOULD avoid choosing `D` in `{0x06, 0x07, 0x0B}` for direct TurboSHAKE calls because KangarooTwelve reserves those three bytes.

## 8. Primary References

- [RFC 9861](https://www.rfc-editor.org/info/rfc9861/): KangarooTwelve and TurboSHAKE
- NIST FIPS 202: SHA-3 Standard: Permutation-Based Hash and Extendable-Output Functions
- NIST SP 800-185: SHA-3 Derived Functions: cSHAKE, KMAC, TupleHash and ParallelHash
