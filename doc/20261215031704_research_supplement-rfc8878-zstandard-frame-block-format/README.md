# Research Supplement: RFC 8878 Zstandard (`application/zstd`) -- Frame & Block Wire Format

- **Batch**: `21513-b187` (`code-producer-seat`)
- **Track / Cells**: Track C (`C247`-`C249`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 8878: Zstandard Compression and the `application/zstd` Media Type](https://www.rfc-editor.org/info/rfc8878/) and its final working-group draft [draft-kucherawy-rfc8478bis-05](https://datatracker.ietf.org/doc/draft-kucherawy-rfc8478bis/05/), covering frame-level multiplexing, header fields, block types, and integrity checks.

## 2. Zstandard Frames, Skippable Frames, & Concatenation (`C247`)

- **Two standardized frame formats**: RFC 8878 defines Zstandard frames (carrying compressed data, starting with little-endian `Magic_Number` `0xFD2FB528`) and skippable frames (carrying custom user metadata, ignored transparently by standard decoders).
- **Concatenated frame streams**: Multiple frames may be concatenated back-to-back in a single stream or file; the decompressed output of concatenated frames is the exact concatenation of each frame's decompressed content, enabling parallel chunk compression and seekable archives via skippable index frames.

## 3. Frame Header Fields: `Window_Descriptor` & `Frame_Content_Size` (`C248`)

- **Optional `Window_Descriptor` (0--1 byte)**: Present when `Single_Segment_Flag == 0` to specify the decoder's sliding-window memory requirement; omitted when `Single_Segment_Flag == 1`, in which case the entire decompressed frame fits in `Frame_Content_Size`.
- **Optional `Dictionary_ID` & `Frame_Content_Size`**: Header flags indicate whether a `Dictionary_ID` (0, 1, 2, or 4 bytes) and uncompressed `Frame_Content_Size` (0, 1, 2, 4, or 8 bytes) are present so decoders can pre-allocate or enforce memory ceilings before decoding blocks.

## 4. Block Framing & Optional `Content_Checksum` (`C249`)

- **2-bit `Block_Type` header**: Each block inside a Zstandard frame carries a 3-byte block header containing `Last_Block` (1 bit), `Block_Type` (2 bits: `Raw_Block`, `RLE_Block`, `Compressed_Block`, or `Reserved`), and `Block_Size` (21 bits).
- **Optional 4-byte `Content_Checksum`**: When flagged in the frame header descriptor, the frame terminates with a 32-bit `Content_Checksum` (low 32 bits of `xxHash-64` of the uncompressed content) for end-to-end corruption detection.

## 5. Actionable Engineering Takeaways

1. **Enforce a maximum `Window_Descriptor` / window log limit on untrusted `zstd` inputs**: Prevents small crafted frames from forcing gigabyte-scale decoder window allocations.
2. **Enable `Content_Checksum` for archival and RPC payloads**: Adds only 4 bytes per frame while catching bit flips and truncated transfers during decompression.
3. **Use concatenated frames + skippable index frames for large log/archive files**: Enables streaming parallel writes and random-access reads while remaining 100% compatible with standard `zstd` decoders.

## 6. References

- [RFC 8878: Zstandard Compression and the `application/zstd` Media Type -- RFC Editor](https://www.rfc-editor.org/info/rfc8878/)
- [draft-kucherawy-rfc8478bis-05: Zstandard Frame & Skippable Frame Specification](https://datatracker.ietf.org/doc/draft-kucherawy-rfc8478bis/05/)
