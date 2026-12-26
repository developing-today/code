# Track I (I934-I936): Shared Brotli Compressed Data Format (RFC 9841)

- **Source**: [RFC 9841](https://www.rfc-editor.org/info/rfc9841/) (Informational, September 2025, WIT Area, updates RFC 7932; J. Alakuijala, T. Duong, E. Kliuchnikov, Z. Szabadka, L. Vandevenne, Ed.)
- **Batch / Seat**: `21513-b707` / `primary-producer-seat`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Core Extensions Over Brotli (RFC 7932)

RFC 9841 specifies backwards-compatible extensions to Brotli (`RFC 7932`) covering serialized shared dictionaries, large sliding windows (>16 MiB), and a multi-resource framing container. Multi-byte integers are unsigned little-endian; base-128 varints cap at 63 bits (if a 9th byte has MSB=1, the stream is invalid).

- **Shared Dictionaries (Sections 3 & 5)**:
  - *LZ77 Prefix Dictionaries*: Back-references in `(max_allowed_distance + 1)..(LZ77_DICTIONARY_LENGTH + max_allowed_distance)` copy from the dictionary at `dictionary_address = LZ77_DICTIONARY_LENGTH + max_allowed_distance - distance`, continuing into the regular sliding window if length exceeds remaining dictionary bytes.
  - *Custom Static Dictionaries*: Serialized stream starts with 2-byte signature `0x91 0x00`, optional LZ77 bytes, up to 64 custom word lists (28-byte `SIZE_BITS_BY_LENGTH` for lengths 4..31, max 15 bits), up to 64 custom transform lists (operations `0..20` from RFC 7932 plus `21 = ShiftFirst` and `22 = ShiftAll` with 16-bit signed-extended `PARAMETER` on 7/11/16/21-bit `SCALAR` encodings), and optional 64-byte literal `CONTEXT_MAP`.
- **Large Window Brotli (Section 6)**:
  - 14-bit stream header WBITS pattern: 8-bit marker `00010001` followed by 6-bit `WBITS` in `10..62`.
  - Max extra distance bits = `62`; theoretical distance alphabet size = `16 + NDIRECT + (124 << NPOSTFIX)`, with no symbol permitted to represent a distance exceeding `(1 << 63) - 4`. Decoders without 64-bit integer support may reject `WBITS > 30` or distances `> 2147483644`.

## Framing Container & Chunk Invariants (Section 8)

- **Header**: 4-byte signature `0x91 0x0a 0x42 0x52` + 1-byte container flags (`bits 0..1` MUST be `b'00`; `bit 2 = 0` single resource, no metadata/central-dir/footer; `bit 2 = 1` multi-resource with final footer).
- **Chunk Types**: `0` padding, `1` metadata (`id` UTF-8 name, `mt` 64-bit signed LE microseconds), `2` data, `3/4/5` first/middle/last partial data, `6` footer metadata, `7` global metadata, `8` repeat metadata, `9` central directory (uncompressed), `10` final footer (reversed varints for total file size and central directory offset).
- **Codecs & Dictionary References**: `0` uncompressed, `1` keep decoder, `2` brotli, `3` shared brotli (max 1 serialized + 15 prefix dictionaries, no circular references; hash references use type `3` = 256-bit HighwayHash). Lowercase unknown metadata codes MUST be rejected; uppercase codes are custom/ignorable.

## Security & IANA

- **CRIME / Cross-Origin Oracle Mitigations**: Never mix public and private/secret data in shared dictionaries or compressed payloads; restrict dictionary use to same-origin/CORS-authorized responses; do not let untrusted users influence dictionary contents; HighwayHash is non-cryptographic (use a cryptographic hash in adversarial environments). No IANA actions.
