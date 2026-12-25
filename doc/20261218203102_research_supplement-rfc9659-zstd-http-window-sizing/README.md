# Research Supplement: RFC 9659 -- Window Sizing for Zstandard Content Encoding

- **Batch**: `21513-b363` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C481`-`C483`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: N. Jaju and W. F., _Window Sizing for Zstandard Content Encoding_, RFC 9659 (September 2024) -- https://www.rfc-editor.org/info/rfc9659/

## 1. Updating RFC 8878 from Recommendation to Normative Requirement (C481)

Zstandard (`zstd`, RFC 8878) frames declare a `Window_Size` (minimum `1 KB`, theoretical maximum `(1 << 41) + 7 * (1 << 38)` bytes = `3.75 TB`) specifying the maximum back-reference distance and therefore the decompression memory buffer required:

- **Interoperability Problem**: RFC 8878 Section 3.1.1.1.2 only _recommended_ an `8 MB` window size without imposing normative bounds. Because web browsers and HTTP user agents cap decompression memory to prevent OOM / decompression-bomb attacks, servers emitting `Content-Encoding: zstd` frames with windows larger than `8 MB` caused client decode failures.
- **Normative RFC 9659 Rule (Section 3)**: When using the HTTP `zstd` content coding:
  - **Decoders MUST** support a `Window_Size` of up to and including **`8 MB`** (`8,388,608` bytes).
  - **Encoders MUST NOT** generate frames requiring a `Window_Size` larger than **`8 MB`**.

## 2. Security Considerations and IANA HTTP Content Coding Update (C482)

- **Oversized Frame Handling**: RFC 9659 Section 4 explicitly reminds implementers that HTTP decoders MUST still defend against non-compliant or malicious peers sending frames with `Window_Size > 8 MB` by **failing decoding** rather than blindly allocating unbounded memory.
- **Single-Segment Frames (`Single_Segment_Flag`)**: Under RFC 8878, when `Single_Segment_Flag` is set, the `Window_Descriptor` byte is omitted and `Frame_Content_Size` determines the effective window; HTTP encoders using `Single_Segment_Flag` must ensure `Frame_Content_Size` does not exceed the `8 MB` limit unless a bounded window is used.
- **IANA Registry Update (Section 5.1)**: Updates the `zstd` entry in the HTTP Content Coding Registry to: _"A stream of bytes compressed using the Zstandard protocol with a Window_Size of not more than 8 MB"_ referencing both RFC 9659 and RFC 8878.

## 3. Spec-Gen Invariants and Test Targets (C483)

- **HTTP `Content-Encoding: zstd` Test Targets**:
  1. Verify an HTTP `zstd` decoder successfully decompresses valid frames with `Window_Size` equal to `1 KB`, `1 MB`, and exactly `8 MB` (`8,388,608` bytes).
  2. Verify an HTTP `zstd` decoder rejects a frame advertising `Window_Size > 8 MB` (e.g., `16 MB` or `128 MB`) with a decode error without allocating the requested window buffer.
  3. Verify an HTTP `zstd` encoder configured for `Content-Encoding: zstd` caps `windowLog` at `<= 23` (`2^23 = 8 MB`) across all compression levels (including ultra/high levels that default to larger windows in standalone `zstd`).
  4. Verify multi-frame concatenated `Content-Encoding: zstd` responses enforce the `8 MB` ceiling independently on every frame in the stream.
- **Primary Source**: N. Jaju and W. F., *Window Sizing for Zstandard Content Encoding*, RFC 9659 (September 2024) -- https://www.rfc-editor.org/info/rfc9659/
- **Interoperability Problem**: RFC 8878 Section 3.1.1.1.2 only *recommended* an `8 MB` window size without imposing normative bounds. Because web browsers and HTTP user agents cap decompression memory to prevent OOM / decompression-bomb attacks, servers emitting `Content-Encoding: zstd` frames with windows larger than `8 MB` caused client decode failures.
- **IANA Registry Update (Section 5.1)**: Updates the `zstd` entry in the HTTP Content Coding Registry to: *"A stream of bytes compressed using the Zstandard protocol with a Window_Size of not more than 8 MB"* referencing both RFC 9659 and RFC 8878.
