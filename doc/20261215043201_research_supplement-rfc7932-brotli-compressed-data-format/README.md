# Research Supplement: RFC 7932 Brotli Compressed Data Format -- Prefix Codes, Meta-Blocks, & Static Dictionary

- **Batch**: `21513-b190` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C250`-`C252`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 7932: Brotli Compressed Data Format](https://www.rfc-editor.org/info/rfc7932/), the [RFC Editor Brotli specification index](https://www.rfc-editor.org/subjects/brotli/), and the shared-dictionary extension draft [draft-vandevenne-shared-brotli-format-00](https://datatracker.ietf.org/doc/draft-vandevenne-shared-brotli-format/00/), detailing Brotli's bit-level stream layout, bounded prefix alphabets, and static dictionary design.

## 2. LZ77 + Bounded-Length Prefix Coding (`C250`)

- **Combined lossless coding**: RFC 7932 defines a lossless format combining LZ77 backward-reference matching with canonical Huffman prefix codes. Prefix codes for each alphabet are constrained by maximum code lengths, requiring length-limited Huffman tree construction rather than unconstrained frequency trees.
- **Distinct alphabet sizes**: Brotli separates symbol coding into specialized alphabets:
  - **256** symbols for literal bytes.
  - **704** symbols for joint insert-and-copy length codes (combining literal run length and match copy length into one symbol).
  - **26** symbols for block count codes.
- **Simple vs complex prefix codes & repeat codes**: Small alphabets use compact simple prefix code encodings; larger alphabets use complex prefix codes where repeat symbols `16` (repeat non-zero length) and `17` (repeat zero length) can chain consecutively, with each repeat modifying the previous count only when the same repeat code repeats.

## 3. Backward Distances & Meta-Block Framing (`C251`)

- **Distance encoding**: Each backward reference in a compressed meta-block is represented as a `<distance code, extra bits>` pair (or omitted entirely when implicitly encoded by the insert-and-copy length symbol).
- **Stream & meta-block headers**: A Brotli stream opens with a compact stream header encoding the sliding window size (`WBITS`), followed by a sequence of meta-blocks. Section 11 of RFC 7932 specifies how encoders can align compressed meta-blocks to byte boundaries and construct self-contained parts within a compressed stream for streaming flushes or parallel chunking.

## 4. Built-In Static Dictionary & Shared Dictionary Extensions (`C252`)

- **Section 8 static dictionary**: Unlike DEFLATE (`gzip`), RFC 7932 embeds a fixed static dictionary (word lists in Appendix A plus word transforms in Appendix B) directly into every compliant compressor and decompressor, giving high compression ratios on small web payloads (HTML, CSS, JS, JSON) before the LZ77 sliding window warms up.
- **Shared Brotli extensibility**: Extensions such as Shared Brotli ([draft-vandevenne-shared-brotli-format-00](https://datatracker.ietf.org/doc/draft-vandevenne-shared-brotli-format/00/)) build on RFC 7932 by allowing encoders and decoders to replace or switch the static dictionary with a custom shared dictionary indexed by the literal context ID, while falling back cleanly to standard RFC 7932 behavior when no shared dictionary is configured.

## 5. Actionable Engineering Takeaways

1. **Prefer Brotli (`br`) over `gzip` for static text assets and small JSON/HTML responses**: The built-in static dictionary and 704-symbol insert-and-copy alphabet yield substantial savings even on payloads too small to benefit from LZ77 self-similarity.
2. **Use lower quality levels (e.g., 4--5) for dynamic on-the-fly HTTP compression and high levels (9--11) only for pre-compressed static builds**: High Brotli quality levels trade significant CPU time during encoding for marginal ratio gains while decompression speed stays fast.
3. **Align meta-blocks to byte boundaries for streaming RPCs**: Enables clean flush boundaries without resetting the entire stream.

## 6. References

- [RFC 7932: Brotli Compressed Data Format -- RFC Editor](https://www.rfc-editor.org/info/rfc7932/)
- [RFC Editor: Brotli Specifications Overview](https://www.rfc-editor.org/subjects/brotli/)
- [IETF Datatracker: Shared Brotli Format (`draft-vandevenne-shared-brotli-format-00`)](https://datatracker.ietf.org/doc/draft-vandevenne-shared-brotli-format/00/)
