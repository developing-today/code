# Research Supplement: RFC 9285 -- The Base45 Data Encoding

- **Batch**: `21513-b277`
- **Track / Cells**: Track C (`C367`-`C369`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Motivation: Matching ISO/IEC 18004 QR Alphanumeric Mode

RFC 9285 (August 2022) specifies the **Base45** binary-to-text encoding scheme optimized specifically for **QR Code Alphanumeric Mode** (ISO/IEC 18004 Section 7.3.4), which natively encodes a 45-character US-ASCII subset at 11 bits per pair of characters. Standard RFC 4648 encodings (Base64, Base32, Base16) either exceed the 45-character alphabet (forcing fallback to less compact 8-bit Byte mode) or underutilize it. Unlike Base64/Base32, Base45 requires **no `=` padding**.

## 2. Encoding Mathematics and Little-Endian Base-45 Digit Order

| Input Chunk                        | Integer Interpretation           | Base-45 Expansion                                                                 | Output Length                     |
| ---------------------------------- | -------------------------------- | --------------------------------------------------------------------------------- | --------------------------------- |
| 2 bytes `[a, b]`                   | `n = (a * 256) + b` (`0..65535`) | `n = c + (d * 45) + (e * 45 * 45)` where `c` is **least significant** (left-most) | 3 characters `[T[c], T[d], T[e]]` |
| Trailing 1 byte `[a]` (odd length) | `n = a` (`0..255`)               | `a = c + (45 * d)` where `c` is least significant                                 | 2 characters `[T[c], T[d]]`       |

- **Length Invariant**: Even-length byte strings produce Base45 strings with length divisible by 3 (`len % 3 == 0`); odd-length byte strings produce strings with `len % 3 == 2`. A Base45 string with `len % 3 == 1` is always invalid.
- **Efficiency**: Base45 encodes 2 bytes into 3 characters (50% character expansion, vs 33% for Base64), but inside QR Alphanumeric Mode those 3 characters pack more densely than Base64 in QR Byte Mode.

## 3. Security and Strict Decoding Requirements (Section 6)

1. **Overflow Rejection**: Three Base-45 digits can represent up to `45^3 - 1 = 91124`, which exceeds the 16-bit maximum `65535` (and two digits can represent up to `2024`, exceeding `255`). Decoders **must** reject any 3-character group decoding to `> 65535` or trailing 2-character group decoding to `> 255` to prevent integer overflow and non-canonical aliasing.
2. **Invalid Character & Length Checks**: Reject any byte outside the 45-character Table 1 alphabet and reject inputs with `len % 3 == 1`.
3. **URL Safety**: Base45 output can contain characters that are not URL-safe (such as space, `%`, `+`, `/`, `:`); embedding Base45 strings in URLs requires percent-encoding.

## 4. Primary Sources

- [RFC 9285: The Base45 Data Encoding](https://www.rfc-editor.org/info/rfc9285/)
- [Multiformats Multibase Issue #64: Base45 / ISO/IEC 18004 Alphanumeric Mode](https://github.com/multiformats/multibase/issues/64)
