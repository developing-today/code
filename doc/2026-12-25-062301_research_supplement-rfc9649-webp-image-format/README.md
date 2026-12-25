# Research Supplement: IETF RFC 9649 - WebP Image Format

- **Track / Cells**: Track E (`E880-E882`)
- **Batch**: `21513-b666` (`offset-producer-seat`)
- **Primary Source**: IETF RFC 9649, _WebP Image Format_ (November 2024, Informational), https://www.rfc-editor.org/info/rfc9649/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9649 formally documents the WebP image file format and registers its `image/webp` media type. Built on top of the Resource Interchange File Format (RIFF) container, WebP unifies lossy compression (VP8 intra-frame encoding, RFC 6386), lossless compression (LZ77 + Huffman prefix coding + color cache), alpha transparency, and multi-frame animation in a single chunked container format covering use cases traditionally split across JPEG, PNG (RFC 2083), and GIF.

## 2. Core Container & Compression Mechanisms

1. **RIFF Chunk Container Layout**:
   - Files begin with a 12-byte RIFF header (`RIFF` + 32-bit little-endian size + `WEBP` form type) followed by typed chunks (such as `VP8 `, `VP8L`, `VP8X`, `ALPH`, `ANIM`, `ANMF`, `ICCP`, `EXIF`, `XMP `).
   - Extended header (`VP8X`) advertises canvas dimensions and feature flags (ICC profile, alpha, EXIF, XMP, animation) so parsers can validate bounds before decoding image payloads.
2. **Dual Lossy and Lossless Codecs**:
   - **Lossy (`VP8 `)**: Uses VP8 intra-frame (keyframe-only) encoding (RFC 6386), optionally paired with a separate `ALPH` chunk for alpha transparency.
   - **Lossless (`VP8L`)**: Preserves exact RGBA pixel values (including RGB values under fully transparent pixels) using spatial transforms, LZ77 backward references, prefix (Huffman) coding, and a local color cache.
3. **Animation & Metadata Chunks**:
   - Supports frame-by-frame compositing (`ANIM` / `ANMF`) and standard metadata sidecars (`ICCP`, `EXIF`, `XMP `) within strict chunk-length framing.

## 3. Design Implications for `developing-today/code`

- **Attachment & Media Sniffing**: In `pkgs/id` attachment handling and web/Android preview pipelines, validating both the RIFF/`WEBP` magic bytes and `VP8X` canvas dimensions up front prevents decompression bombs and misclassified media uploads.
- **Metadata Stripping & Privacy**: Because WebP carries discrete `EXIF` and `XMP ` RIFF chunks, privacy-preserving image ingestion can strip location/device metadata at the RIFF chunk layer without re-encoding pixel data.
- **Exact Alpha Preservation**: Lossless WebP (`VP8L`) preserves color channels even on fully transparent pixels, which is useful for game sprites, UI icons, and premultiplied-alpha texture pipelines in Roc arcade apps.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9649/`), and claims match RFC 9649.
