# RFC 9841: Shared Brotli Compressed Data Format

- **Document:** RFC 9841 (Informational, IETF Individual Submission, WIT Area)
- **Updates:** RFC 7932 (Brotli Compressed Data Format)
- **Authors:** J. Alakuijala, T. Duong, E. Kliuchnikov, Z. Szabadka, L. Vandevenne (Ed.) (Google, Inc.)
- **Published:** September 2025
- **DOI:** `10.17487/RFC9841`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9841/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Extensions to RFC 7932

RFC 9841 extends Brotli (RFC 7932) in a backwards-compatible manner with three major capabilities:

1. **Shared Dictionaries:** Out-of-band or container-referenced LZ77 prefix dictionaries and custom static word/transform dictionaries (up to 64 combinations, optionally context-dependent across Brotli's 64 literal contexts).
2. **Large Window Brotli:** Extends sliding-window back-reference distances beyond RFC 7932's 24-bit limit (16 MiB) up to `WBITS = 62`.
3. **Shared Brotli Framing Format:** A multi-resource container format supporting metadata, partial/streaming chunks, dictionary references (internal pointers or 256-bit HighwayHash), repeat metadata, a central directory, and a reverse-varint final footer.

### 1.1 Bit and Byte Conventions

- All multi-byte integers are unsigned little-endian (least significant byte first).
- Inside bit-packed compressed streams, integer values pack LSB-first while prefix codes pack MSB-first.
- **Varint encoding (Section 4):** Base-128 little-endian (MSB `1` = continuation, MSB `0` = final byte), maximum 63 payload bits; if a 9th byte has its MSB set, the decoder MUST reject the stream as invalid.

## 2. Shared Dictionaries

When no shared dictionary is configured, decoding is identical to RFC 7932. A shared dictionary may supply:

- **LZ77 Dictionary:** Bytes logically positioned immediately before the regular sliding window. Distance values in `(max_allowed_distance + 1)..(LZ77_DICTIONARY_LENGTH + max_allowed_distance)` address `dictionary_address = LZ77_DICTIONARY_LENGTH + max_allowed_distance - distance`; copies extending past the dictionary end continue from the start of the regular LZ77 window. Static dictionary `word_id` shifts to `distance - (max_allowed_distance + 1 + LZ77_DICTIONARY_LENGTH)`.
- **Custom Static Dictionaries:** Replace RFC 7932 Appendices A and B with up to 64 custom word lists (lengths `4..31`, power-of-two counts per length via 28-byte `SIZE_BITS_BY_LENGTH`, max 15 bits) and up to 64 custom transform lists (1..256 prefix/suffix stringlets, terminated by a 0-length entry).
- **Context Mapping:** When `CONTEXT_ENABLED == 1`, a 64-byte `CONTEXT_MAP` maps each RFC 7932 literal Context ID to the primary entry in `DICTIONARY_MAP` (1..64 `(word_list_idx, transform_list_idx)` pairs, where `NUM_CUSTOM_*` selects the built-in RFC 7932 default).

### 2.1 Transform Operations (IDs 0..22)

- IDs `0..20` match RFC 7932 Section 8 (`Identity`, `OmitLast1..9`, `FermentFirst`, `FermentAll`, `OmitFirst1..9`).
- IDs `21` (`ShiftFirst`) and `22` (`ShiftAll`) add a sign-extended 16-bit unsigned `PARAMETER` (`ADDEND = param + (0xFF0000 if param >= 0x8000 else 0)`) to UTF-8-like 1-, 2-, 3-, or 4-byte `SCALAR` patterns (7-, 11-, 16-, or 21-bit payloads), writing the low bits back while preserving framing bits (`0`, `1`, `X`).

### 2.2 Serialized Shared Dictionary Stream (Section 5)

| Offset / Type | Field                                                                  | Constraints                                                                                                             |
| ------------- | ---------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| 2 bytes       | Signature                                                              | `0x91 0x00` (bytes 91 and 0)                                                                                            |
| varint        | `LZ77_DICTIONARY_LENGTH`                                               | `0` if none; bounded by max sliding window                                                                              |
| N bytes       | LZ77 dictionary bytes                                                  | Raw prefix bytes                                                                                                        |
| 1 byte        | `NUM_CUSTOM_WORD_LISTS`                                                | `0..64`, followed by each 28-byte `SIZE_BITS_BY_LENGTH` + word bytes                                                    |
| 1 byte        | `NUM_CUSTOM_TRANSFORM_LISTS`                                           | `0..64`, followed by `PREFIX_SUFFIX_LENGTH` (>= 1), stringlets, `NTRANSFORMS` triplets, optional 2-byte `Shift*` params |
| Conditional   | `NUM_DICTIONARIES`, `DICTIONARY_MAP`, `CONTEXT_ENABLED`, `CONTEXT_MAP` | Present when custom word or transform lists > 0                                                                         |

## 3. Large Window Brotli (Section 6)

- **Header signal:** A 14-bit `WBITS` pattern consisting of 8-bit prefix `00010001` followed by a 6-bit `WBITS` value in range `10..62`.
- **Distance alphabet:** Maximum extra bits increases to `62`; theoretical alphabet size becomes `16 + NDIRECT + (124 << NPOSTFIX)`. No symbol may encode a distance exceeding `(1 << 63) - 4`.
- **32-bit decoder limit:** Decoders lacking 64-bit integer support may reject streams with `WBITS > 30` or any distance symbol capable of exceeding `2,147,483,644`.

## 4. Shared Brotli Framing Format (Section 8)

### 4.1 Container Header

- **4-byte signature:** `0x91 0x0A 0x42 0x52` (first byte is an invalid Brotli `WBITS` value).
- **1-byte container flags:**
  - Bits `0..1`: Version, MUST be `00` (otherwise reject).
  - Bit `2`: Single-resource vs. full-container mode (Note: Section 8.1 specifies bit 2 = `0` for single-resource without footer/metadata/central directory and `1` for multi-resource with mandatory final footer; Section 8.4.12 contains an inverted wording note -- implementors should verify alignment with reference decoders and flag discrepancies).

### 4.2 Chunk Types and Codecs

Each chunk starts with a `varint` length (excluding itself; length `0` is a 1-byte padding chunk with omitted type byte) and a 1-byte `CHUNK_TYPE`:

| Type | Name                      | Notes                                                                                                                                                                                   |
| ---- | ------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0    | Padding chunk             | All body bytes MUST be `0x00`.                                                                                                                                                          |
| 1    | Metadata chunk            | Immediately precedes its resource; lowercase fields `id` (UTF-8 path, `/` separator) and `mt` (8-byte LE signed microseconds since epoch); uppercase 2-char fields for custom metadata. |
| 2    | Data chunk                | Flags bit 0 = dictionary-only (do not extract); bit 1 = 256-bit HighwayHash (type `3`, 32 bytes) present; bits `2..7` MUST be `0`.                                                      |
| 3    | First partial data chunk  | Bit 1 MUST be `0` (no hash).                                                                                                                                                            |
| 4    | Middle partial data chunk | Bits `0..1` MUST be `0`.                                                                                                                                                                |
| 5    | Last partial data chunk   | Bit 0 MUST be `0`; optional hash covers full concatenated resource.                                                                                                                     |
| 6    | Footer metadata chunk     | Immediately follows resource; uppercase custom fields only.                                                                                                                             |
| 7    | Global metadata chunk     | Applies to whole container; uppercase custom fields only.                                                                                                                               |
| 8    | Repeat metadata chunk     | Extra 1-byte repeated chunk type; must be self-contained for decompression without reading data chunks.                                                                                 |
| 9    | Central directory chunk   | Always uncompressed (no codec byte); pointer to repeat metadata + `(offset, header_len, header_copy)` per chunk.                                                                        |
| 10   | Final footer chunk        | Always uncompressed; two **reversed varints** (total file size or `0`, central directory pointer or `0`) parsed from EOF backward.                                                      |

**Codecs** (present on all chunks except types 0, 9, 10): `0` = uncompressed, `1` = keep decoder (resume prior chunk's decoder state), `2` = brotli (RFC 7932), `3` = shared brotli (followed by dictionary reference count: at most 1 serialized dictionary + 15 prefix dictionaries; no circular references; source `00` = internal resource pointer, `01` = internal single-chunk pointer, `10` = external 256-bit HighwayHash type `3`).

## 5. Security and IANA Considerations

- **Dictionary integrity:** Modifying a dictionary alters decompressed output; dictionaries require the same integrity protection as payload data.
- **Compression oracles (CRIME, CVE-2012-4929):** Never compress mixed public/private data (e.g., secret cookies or PII) with shared or public dictionaries. Enforce same-origin (CORS) boundaries so adversaries cannot bind cross-origin dictionaries to private responses; build dictionaries only from operator-controlled or generic corpora refreshed on slow cadences (days, not seconds).
- **HighwayHash non-cryptographic limit:** 256-bit HighwayHash identifies dictionaries only within a trusted set; adversarial environments MUST validate negotiated dictionaries with a cryptographic hash (e.g., SHA-256).
- **IANA:** RFC 9841 defines no IANA actions.
