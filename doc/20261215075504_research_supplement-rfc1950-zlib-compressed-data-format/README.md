# RFC 1950: ZLIB Compressed Data Format Specification Version 3.3

- **Track / Cells**: Track C (`C259`, `C260`, `C261`)
- **Batch**: `21513-b196` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Compact Framing Around DEFLATE

RFC 1950 (Deutsch & Gailly) specifies the **ZLIB** compressed data wrapper (version 3.3) -- a lightweight container designed for in-memory and network framing around RFC 1951 DEFLATE streams, contrasting with the heavier file-metadata header of RFC 1952 GZIP. Multi-byte integers in ZLIB are stored in **most-significant-byte-first (big-endian / network) byte order**.

## 2. Header (`CMF`, `FLG`, optional `DICTID`) and Payload

1. **`CMF` (Compression Method and flags, 1 byte)**:
   - Bits `0..3` (`CM`): Compression method (`8` = DEFLATE with window size up to 32 KB).
   - Bits `4..7` (`CINFO`): For `CM = 8`, base-2 logarithm of the LZ77 window size minus `8` (e.g., `CINFO = 7` indicates a 32K window; values above `7` are not permitted in v3.3).
2. **`FLG` (Flags, 1 byte)**:
   - Bits `0..4` (`FCHECK`): Check bits chosen so the 16-bit unsigned big-endian integer `(CMF * 256 + FLG)` is a multiple of `31`.
   - Bit `5` (`FDICT`): Preset dictionary flag. When set, a 4-byte `DICTID` (the Adler-32 checksum of the preset dictionary) immediately follows `FLG`.
   - Bits `6..7` (`FLEVEL`): Informational compression-level hint (`0` fastest through `3` maximum; not required for decompression).
3. **Compressed data blocks**: Encoded according to `CM` (RFC 1951 DEFLATE).

## 3. `ADLER32` Integrity Trailer

A ZLIB stream terminates with a **4-byte big-endian `ADLER32` checksum** over the uncompressed data (excluding any preset dictionary):

- Maintains two 16-bit running sums modulo **`65521`** (the largest prime smaller than `65536`): `s1` initialized to **`1`** (sums each byte) and `s2` initialized to **`0`** (sums `s1` after each byte).
- Encoded as `s2 * 65536 + s1` in network byte order.
- Initializing `s1 = 1` instead of `0` embeds input length into `s2`, distinguishing all-zero payloads of different lengths (unlike a raw zero-initialized Fletcher checksum).
- Compliant compressors MUST emit valid `CMF`, `FLG`, and `ADLER32`, though preset dictionary support is optional.

## 4. Primary Sources

- RFC 1950 -- ZLIB Compressed Data Format Specification version 3.3: https://www.rfc-editor.org/rfc/rfc1950.html
