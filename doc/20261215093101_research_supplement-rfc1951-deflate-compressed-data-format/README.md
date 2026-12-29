# RFC 1951: DEFLATE Compressed Data Format Specification v1.3

- **Track / Cells**: Track C (`C262`, `C263`, `C264`)
- **Batch**: `21513-b199` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Stream and Block Framing

RFC 1951 defines the lossless **DEFLATE** compressed data format combining **LZ77** sliding-window matching and **canonical Huffman coding** (used as the core payload inside RFC 1950 ZLIB and RFC 1952 GZIP):

- **Block sequence**: A DEFLATE stream consists of one or more variable-size blocks. Multi-byte integers are stored little-endian, and data elements are packed starting from the least-significant bit of each byte.
- **3-bit block header**: Every block begins with:
  1. `BFINAL` (1 bit): Set to `1` if and only if this is the final block of the stream.
  2. `BTYPE` (2 bits): Selects the block encoding mode:
     - `00` -- **No compression (stored)**: Aligns to the next byte boundary, followed by 16-bit `LEN` and its one's complement `NLEN` plus up to 65,535 literal bytes.
     - `01` -- **Compressed with fixed Huffman codes**: Uses the RFC-defined static literal/length and distance Huffman tables.
     - `10` -- **Compressed with dynamic Huffman codes**: Prepends run-length-encoded code-length tables in the block header before compressed symbols.
     - `11` -- Reserved (invalid; decoders must reject).
- **Bounded worst-case expansion**: Because incompressible input can fall back to stored (`BTYPE=00`) blocks, worst-case expansion is bounded to **5 bytes per 32K-byte block** (approximately 0.015%).

## 2. LZ77 Back-References and Canonical Huffman Coding

- **Overlapping back-references**: An LZ77 `<length, backward distance>` pair may reference bytes whose range overlaps the current output position (for example, distance 1 with length 10 repeats the previous byte 10 times).
- **Canonical Huffman rules**: Instead of transmitting full trees, dynamic blocks transmit only symbol bit lengths. Decoders reconstruct identical prefix codes using two canonical rules:
  1. All codes of a given bit length have lexicographically consecutive values in the same order as the symbols they represent.
  2. Shorter codes lexicographically precede longer codes.
- **End-of-block marker**: Compressed blocks terminate with literal/length symbol `256` (`end-of-block`), allowing multiple blocks with different compression strategies to be concatenated in a single stream.

## 3. Primary Sources

- RFC 1951 -- DEFLATE Compressed Data Format Specification version 1.3: https://www.rfc-editor.org/info/rfc1951/
- W3C / IETF RFC 1951 Specification Text: https://www.w3.org/Graphics/PNG/RFC-1951
