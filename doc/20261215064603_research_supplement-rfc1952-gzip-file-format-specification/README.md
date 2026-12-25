# RFC 1952: GZIP File Format Specification Version 4.3

- **Track / Cells**: Track C (`C256`, `C257`, `C258`)
- **Batch**: `21513-b194` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Member Container Structure

RFC 1952 defines the `application/gzip` container format (version 4.3) that wraps a compressed byte stream -- customarily RFC 1951 DEFLATE (`CM = 8`) -- with metadata and integrity checks. All multi-byte integer fields (`MTIME`, `XLEN`, `CRC32`, `ISIZE`) are stored in **little-endian** byte order.

- **Fixed 10-byte header**:
  - `ID1 = 0x1F`, `ID2 = 0x8B`: Fixed magic bytes identifying a gzip member.
  - `CM = 0x08`: Compression method (`0`--`7` reserved; `8` = DEFLATE).
  - `FLG`: Bitflags controlling optional header extensions: `FTEXT` (bit 0), `FHCRC` (bit 1), `FEXTRA` (bit 2), `FNAME` (bit 3), `FCOMMENT` (bit 4); bits 5--7 are reserved and must be zero.
  - `MTIME` (4 bytes): Unix modification timestamp in seconds since 1970-01-01T00:00:00Z (`0` means no timestamp).
  - `XFL` (1 byte) and `OS` (1 byte): Extra compression-level hint and originating filesystem identifier.
- **Optional header fields** (in strict order when enabled by `FLG`): `FEXTRA` (`XLEN`-prefixed subfield payload), zero-terminated ISO 8859-1 `FNAME`, zero-terminated ISO 8859-1 `FCOMMENT`, and `FHCRC` (the 2 least-significant bytes of the CRC-32 over all preceding header bytes).
- **Fixed 8-byte trailer**:
  - `CRC32` (4 bytes): ISO 3309 / ITU-T V.42 CRC-32 computed over the uncompressed payload bytes.
  - `ISIZE` (4 bytes): Uncompressed input size **modulo `2^32`**.

## 2. Concatenated Multi-Member Streams and Practical Pitfalls

- **Zero-delimiter concatenation**: A valid gzip file may consist of multiple complete members concatenated back-to-back with no framing between them. Compliant decoders must continue reading after a member's 8-byte trailer until true EOF rather than stopping after the first member (a common bug in custom streaming wrappers and BGZF/indexed log readers).
- **4 GiB `ISIZE` wraparound**: Because `ISIZE` is stored modulo `2^32`, readers must never treat `ISIZE` as an exact allocation size for files larger than 4 GiB; it is strictly a modulo integrity check alongside `CRC32`.
- **Single-stream semantics**: Plain `.gz` compresses one byte stream (not a directory tree), which is why multi-file archives pair `tar` with `gzip` (`.tar.gz`).

## 3. Primary Sources

- RFC 1952: GZIP File Format Specification version 4.3: https://www.rfc-editor.org/info/rfc1952/
- Library of Congress Format Description (`GZIP`): https://www.loc.gov/preservation/digital/formats/fdd/fdd000599.shtml?loclr=blogsig
