# Track B Supplement (B58-B60): Zstandard (zstd) Frames, Dictionary Compression (RFC 8878) & RFC 9842

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Storage, Blobs & Content Addressing) -- `B58`, `B59`, `B60`
- **Created**: 2026-12-12T03:51:00Z

## 1. Scope & Motivation

Content-addressed ID stores accumulate thousands of small JSON manifests, CRDT delta
chunks, and structured metadata blobs (often 200 bytes to 8 KiB). Standard per-blob
compression struggles on small payloads because each blob must rebuild its symbol
tables from scratch. Zstandard (`zstd`, RFC 8878) solves this with independent
concatenable frames, explicit decoder memory bounds, and pre-trained shared
dictionaries -- extended for HTTP delta transport by RFC 9842.

## 2. Zstandard Frame & Dictionary Standards (`B58`)

| Standard                                        | Scope                                        | Key Wire-Format Elements                                                                                                                      | Operational Benefit                                                                          |
| ----------------------------------------------- | -------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| **RFC 8878** (`application/zstd`)               | Core Zstandard compression format            | Independent Zstandard frames + skippable metadata frames; `Window_Descriptor`, `Frame_Content_Size`, optional `Dictionary_ID` (little-endian) | Concatenated frames decompress independently; decoder knows minimum memory window up front   |
| **RFC 9842** (Compression Dictionary Transport) | HTTP dictionary-compressed transport (`dcz`) | 40-byte header: 8-byte fixed magic (`0x5e 0x2a 0x4d 0x18 0x20 0x00 0x00 0x00`) + 32-byte SHA-256 hash of external dictionary                  | Enables cross-version delta compression over HTTP with cryptographically pinned dictionaries |

Primary references:

- RFC 8878 (Zstandard Compression and the `application/zstd` Media Type): https://www.rfc-editor.org/info/rfc8878/
- RFC 9842 (Compression Dictionary Transport): https://www.rfc-editor.org/info/rfc9842/
- RFC Editor Zstandard RFC index (including RFC 9659 Window Sizing): https://www.rfc-editor.org/subjects/zstd/

## 3. Window Sizing & Security Considerations (`B59`)

- **Decoder Memory Safety (`Window_Descriptor`)**: Every multi-segment Zstandard frame
  declares its required sliding window so decoders can bound allocation and reject
  untrusted frames requesting excessive RAM. For RFC 9842 dictionary-compressed HTTP
  responses, using a window of ~1.25x the dictionary size allows full delta compression
  even when a resource grows by 25% between versions while keeping client memory bounded.
- **Dictionary Attribution**: Within private blob stores any `Dictionary_ID` may be
  assigned, but in public or cross-tenant exchanges dictionaries must be pinned by
  content hash (as in RFC 9842's 32-byte SHA-256 header).
- **Compression Oracle Warning**: Per RFC 9842, compressing attacker-controlled input
  together with sensitive data -- or allowing an adversary to control the dictionary --
  can leak plaintext bytes through compressed length side channels (CRIME/BREACH class).

## 4. Storage & Sync Recommendations for ID (`B60`)

1. **Train Domain Dictionaries for Small Blobs**: Train versioned `zstd` dictionaries
   on representative small ID metadata/delta corpora, store dictionaries as immutable
   content-addressed blobs, and tag compressed frames with explicit `Dictionary_ID`.
2. **Use Skippable Frames for Seek Tables**: Leverage RFC 8878 skippable frames when
   bundling multi-frame snapshot archives so random-access indexes stay compatible with
   standard `zstd` decoders.
3. **Never Mix Cross-Tenant Secrets in Shared Dictionaries**: Train dictionaries strictly
   on public schemas or single-tenant corpora, and never compress secret tokens alongside
   untrusted user input in the same dictionary-compressed frame.
   | Standard | Scope | Key Wire-Format Elements | Operational Benefit |
   | --- | --- | --- | --- |
   | **RFC 8878** (`application/zstd`) | Core Zstandard compression format | Independent Zstandard frames + skippable metadata frames; `Window_Descriptor`, `Frame_Content_Size`, optional `Dictionary_ID` (little-endian) | Concatenated frames decompress independently; decoder knows minimum memory window up front |
   | **RFC 9842** (Compression Dictionary Transport) | HTTP dictionary-compressed transport (`dcz`) | 40-byte header: 8-byte fixed magic (`0x5e 0x2a 0x4d 0x18 0x20 0x00 0x00 0x00`) + 32-byte SHA-256 hash of external dictionary | Enables cross-version delta compression over HTTP with cryptographically pinned dictionaries |
