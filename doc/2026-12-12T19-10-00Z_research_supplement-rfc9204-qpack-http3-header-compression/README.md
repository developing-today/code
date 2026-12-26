# Track C Supplement (C97-C99): RFC 9204 QPACK Field Compression for HTTP/3

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (HTTP, Networking & Web Standards) -- `C97`, `C98`, `C99`
- **Created**: 2026-12-12T19:10:00Z

## 1. Scope & Motivation

HTTP/2's HPACK relies on TCP's single-stream total ordering so encoder and
decoder dynamic tables stay strictly synchronized. Over QUIC (HTTP/3),
independent streams can arrive out of order; applying HPACK directly would
reintroduce head-of-line blocking across streams. RFC 9204 (June 2022) defines
QPACK, decoupling dynamic-table updates onto dedicated unidirectional streams
with explicit insert-count tracking and bounded blocked streams.

## 2. Unidirectional Streams & Indexing Model (`C97`)

| Component                   | QUIC Stream / Scope                                     | Role in QPACK                                                                                                 |
| --------------------------- | ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| **Static Table**            | Connection-wide immutable                               | Predefined common HTTP/3 field lines (e.g., `:method`, `:status`, `:scheme`) usable with zero synchronization |
| **Encoder Stream (`0x02`)** | Single unidirectional stream (encoder -> decoder)       | Carries dynamic-table insertion, duplication, and capacity-update instructions                                |
| **Decoder Stream (`0x03`)** | Single unidirectional stream (decoder -> encoder)       | Carries Section Acknowledgment, Stream Cancellation, and Insert Count Increment instructions                  |
| **Request / Push Streams**  | Independent bidirectional/unidirectional HTTP/3 streams | Carry encoded field sections prefixed with `Required Insert Count` and `Base`                                 |

- **Absolute, Relative, and Post-Base Indexing**: Every dynamic-table entry
  receives a monotonically increasing `Absolute Index`. Encoded field sections
  encode references relative to a per-section `Base` so they remain valid even
  while new entries are concurrently inserted on the Encoder Stream.

## 3. Blocked Streams & Error Handling (`C98`)

- **Required Insert Count (`RIC`)**: When a decoder receives an encoded field
  section whose `Required Insert Count` exceeds the decoder's current
  `Insert Count`, that request stream becomes _blocked_ and must buffer data
  until the Encoder Stream delivers the missing dynamic-table insertions.
- **Bounded Blocking**: The decoder advertises `SETTINGS_QPACK_BLOCKED_STREAMS`
  to cap how many streams may be simultaneously blocked. An encoder that wants
  zero cross-stream head-of-line blocking can reference only _acknowledged_
  dynamic-table entries (or set `SETTINGS_QPACK_MAX_TABLE_CAPACITY = 0` for
  static-table-only compression).
- **Fatal Connection Errors**: Invalid static-table indices or malformed
  representations trigger `QPACK_DECOMPRESSION_FAILED` on a request stream or
  `QPACK_ENCODER_STREAM_ERROR` on the encoder stream, terminating the HTTP/3
  connection.

## 4. Operational Best Practices (`C99`)

- **Tune `SETTINGS_QPACK_BLOCKED_STREAMS` for Lossy Networks**: On high-loss
  mobile links, referencing unacknowledged dynamic-table entries risks stalling
  multiple streams if an encoder-stream packet is lost; prefer acknowledged
  entries for latency-sensitive APIs.
- **Avoid Evicting Referenced Entries**: The encoder MUST NOT evict dynamic
  entries still referenced by unacknowledged field sections; track
  `Known Received Count` from Decoder Stream acknowledgments before reusing
  table capacity.

## 5. Primary References

- RFC 9204 -- QPACK: Field Compression for HTTP/3 (IETF Standards Track, June 2022):
  https://www.rfc-editor.org/info/rfc9204/
  | Component | QUIC Stream / Scope | Role in QPACK |
  | --- | --- | --- |
  | **Static Table** | Connection-wide immutable | Predefined common HTTP/3 field lines (e.g., `:method`, `:status`, `:scheme`) usable with zero synchronization |
  | **Encoder Stream (`0x02`)** | Single unidirectional stream (encoder -> decoder) | Carries dynamic-table insertion, duplication, and capacity-update instructions |
  | **Decoder Stream (`0x03`)** | Single unidirectional stream (decoder -> encoder) | Carries Section Acknowledgment, Stream Cancellation, and Insert Count Increment instructions |
  | **Request / Push Streams** | Independent bidirectional/unidirectional HTTP/3 streams | Carry encoded field sections prefixed with `Required Insert Count` and `Base` |
  `Insert Count`, that request stream becomes _blocked_ and must buffer data
  zero cross-stream head-of-line blocking can reference only _acknowledged_
