# RFC 9923: The FNV Non-Cryptographic Hash Algorithm

## 1. Document Metadata

- **RFC Number:** RFC 9923
- **Title:** The FNV Non-Cryptographic Hash Algorithm
- **Authors:** L. Noll, K. Vo, D. Eastlake 3rd, T. Hansen
- **Published:** February 2026
- **Category:** Informational (Independent Submission; not an Internet Standard)
- **Stream:** Independent Submission
- **DOI:** `10.17487/RFC9923`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9923/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 2. Overview and Algorithm Definition

RFC 9923 documents the Fowler/Noll/Vo (**FNV**) non-cryptographic hash family, focusing on **FNV-1a** across six power-of-two output widths: **32, 64, 128, 256, 512, and 1024 bits**. FNV is designed for high throughput, minimal code footprint, and strong dispersion on similar short inputs such as URLs, hostnames, filenames, IP addresses, and MAC addresses.

### 2.1 FNV-1a Pseudocode (Section 2)

```text
hash = offset_basis
for each octet_of_data to be hashed:
    hash = hash XOR octet_of_data
    hash = (hash * FNV_Prime) mod 2**HashSize
return hash
```

- **FNV-1:** Uses identical `offset_basis` and `FNV_Prime` constants but performs multiplication before XOR. Operational experience shows better dispersion for short inputs with **FNV-1a**, which RFC 9923 recommends for general use.
- **FNV-0:** Equivalent to FNV-1 with `offset_basis = 0` (used solely to derive the standard `offset_basis` constants).

### 2.2 Prime Selection Rule and Offset Basis Derivation (Sections 2.1 and 2.2)

- **FNV Primes:** For `HashSize = 2**s` with integer `4 < s < 11`, `FNV_Prime` is the smallest prime `p` of the form:
  `p = 256**int((5 + 2**s) / 12) + 2**8 + b`
  where `0 < b < 256`, `b` has 4 or 5 set bits, and `(p mod (2**40 - 2**24 - 1)) > (2**24 + 2**8 + 2**7)`.
- **Offset Basis:** Computed by applying n-bit **FNV-0** to the 32-octet ASCII string:
  `chongo <Landon Curt Noll> /\../\` (C literal `"chongo <Landon Curt Noll> /\\../\\"`).

### 2.3 Endianness and Interoperability (Section 2.3)

- For persistent storage or cross-platform interchange, FNV hashes MUST be represented in **little-endian** byte order (`hash[0]` is least significant byte).
- Single-process or homogeneous-endianness systems may use native integer endianness consistently, but integer return helpers (`FNV32INT*`, `FNV64INT*`) are byte-reversed relative to little-endian byte vectors on big-endian hosts.

## 3. Standard Constants (Section 5)

### 3.1 FNV Primes (Table 1)

| Size     | Expression           | Hexadecimal                                                                 |
| -------- | -------------------- | --------------------------------------------------------------------------- |
| 32-bit   | `2^24 + 2^8 + 0x93`  | `0x01000193` (decimal `16,777,619`)                                         |
| 64-bit   | `2^40 + 2^8 + 0xB3`  | `0x00000100 000001B3` (decimal `1,099,511,628,211`)                         |
| 128-bit  | `2^88 + 2^8 + 0x3B`  | `0x00000000 01000000 00000000 0000013B`                                     |
| 256-bit  | `2^168 + 2^8 + 0x63` | `0x0000000000000000 0000010000000000 0000000000000000 0000000000000163`     |
| 512-bit  | `2^344 + 2^8 + 0x57` | `0x0000000000000000 0000000000000000 0000000001000000 ... 0000000000000157` |
| 1024-bit | `2^680 + 2^8 + 0x8D` | `0x0000000000000000 ... 0000010000000000 ... 000000000000018D`              |

### 3.2 FNV Offset Basis Values (Table 2)

| Size     | Hexadecimal                                                                                                                                                                                        |
| -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 32-bit   | `0x811C9DC5` (decimal `2,166,136,261`)                                                                                                                                                             |
| 64-bit   | `0xCBF29CE4 84222325` (decimal `14,695,981,039,346,656,037`)                                                                                                                                       |
| 128-bit  | `0x6C62272E 07BB0142 62B82175 6295C58D`                                                                                                                                                            |
| 256-bit  | `0xDD268DBCAAC55036 2D98C384C4E576CC C8B1536847B6BBB3 1023B4C8CAEE0535`                                                                                                                            |
| 512-bit  | `0xB86DB0B1171F4416 DCA1E50F309990AC AC87D059C9000000 0000000000000D21 E948F68A34C192F6 2EA79BC942DBE7CE 182036415F56E34B AC982AAC4AFE9FD9`                                                        |
| 1024-bit | `0x0000000000000000 005F7A76758ECC4D 32E56D5A591028B7 4B29FC4223FDADA1 6C3BF34EDA3674DA 9A21D90000000000 ... 000000000004C6D7 EB6E73802734510A 555F256CC005AE55 6BDE8CC9C6A93B21 AFF4B16C71EE90B3` |

## 4. Non-Standard Widths, XOR Folding, and Incremental Hashing

### 4.1 XOR Folding and Range Reduction (Section 3)

- **Non-Standard Bit Width (`k < 1024`):** Compute the smallest standard FNV size `S > k`, then XOR-fold:
  `k_bit_hash = (temp XOR (temp >> k)) & ((1 << k) - 1)`
- **Unbiased Modulo Range (`0..max`):** When `max + 1` is not a power of 2, plain `FNV_S mod (max + 1)` has bias against larger values. To eliminate bias, set `X = int((2**S - 1) / (max + 1)) * (max + 1)` and re-step `hash = (hash * FNV_Prime) + offset_basis` while `hash >= X` before taking `mod (max + 1)`.

### 4.2 Multi-Value and Incremental Composition (Section 4)

- Variable-length component concatenations (`X | Y | Z`) should include length prefixes or unambiguous delimiters to avoid boundary ambiguity.
- FNV supports **streaming state reuse**: `FNV(X | Y)` equals `FNV_with_basis(FNV(X), Y)`. Pre-hashing a constant prefix (such as a host's source IPv6 address for RFC 6437 Flow Label calculation) and using it as `offset_basis` avoids re-hashing the constant prefix per packet.

## 5. Non-Cryptographic Properties and Security Considerations (Sections 1.2, 1.4, 6)

RFC 9923 explicitly states FNV is **NOT RECOMMENDED** for any security application requiring collision resistance, first pre-image resistance, or second pre-image resistance. Three structural properties make FNV non-cryptographic:

1. **Sticky Zero State:** If the intermediate hash reaches zero, consecutive zero input bytes leave the state unchanged at zero.
2. **Limited Low-Bit Diffusion:** The least significant bit of a raw FNV output is strictly the XOR of the least significant bits of every input byte (bits 0..6 have reduced diffusion); XOR folding mitigates this for non-cryptographic dispersion.
3. **Low Work Factor:** FNV requires only 2 operations per byte (XOR + multiply). Appendix A estimates SHA-1 requires ~15.5x (or 218x for a 4-byte IPv4 address) and SHA-256 requires ~24x (or 514x for a 4-byte IPv4 address) the operations of FNV.

- **Hash-Table Collision Mitigation (Section 6.1):** Against offline collision attacks on hash tables, using an unpredictable non-standard `offset_basis` prevents precomputed collisions. If an adversary can observe bucket-degradation timing and adaptively collect colliding inputs, systems should detect excessive collisions and rehash with a fresh `offset_basis` (or switch to a keyed cryptographic/PRF construction).

## 6. Reference C API and Test Vectors (Section 8)

- **Headers and Modules:** `FNVconfig.h` (auto-detects `FNV_64bitIntegers` via `UINT64_MAX`), `FNVErrorCodes.h` (`fnvSuccess = 0`, `fnvNull = 1`, `fnvStateError = 2`, `fnvBadParam = 3`), `fnv-private.h`, and per-width pairs `FNV{32,64,128,256,512,1024}.{h,c}` plus CLI driver `main.c` (`FNVhash [-a] [-h] [-t nnn] [-u nnn] [-v] [-f filename] [token ...]`).
- **Selected FNV-1a Reference Vectors (from Section 8.3 `main.c`, string without trailing NUL):**
  - `""` -> FNV-32: `0x811c9dc5`, FNV-64: `0xcbf29ce484222325`
  - `"a"` -> FNV-32: `0xe40c292c`, FNV-64: `0xaf63dc4c8601ec8c`
  - `"foobar"` -> FNV-32: `0xbf9cf968`, FNV-64: `0x85944171f73967e8`
- **IANA Considerations (Section 9):** RFC 9923 has no IANA actions.

## 7. Implementation Checklist for Repo Consumers

- Use **FNV-1a** (XOR then multiply) and serialize persistent/interchange hashes in **little-endian** byte order.
- Verify implementations against the Section 8.3 reference vectors for `""`, `"a"`, and `"foobar"`.
- Never use FNV for cryptographic integrity, password hashing, MACs, or adversarial security boundaries; use FIPS 202 (SHA-3) or RFC 6234 (SHA-2) instead.
