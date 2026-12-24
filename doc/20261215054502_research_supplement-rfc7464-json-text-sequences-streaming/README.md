# RFC 7464: JavaScript Object Notation (JSON) Text Sequences

- **Track / Cells**: Track C (`C253`, `C254`, `C255`)
- **Batch**: `21513-b192` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Framing Format and Media Type

RFC 7464 defines the `application/json-seq` media type for streaming an unbounded sequence of independent UTF-8 encoded JSON texts (objects, arrays, strings, numbers, booleans, or `null`):

- **Record framing**: Every JSON text in the sequence is prefixed by a single ASCII Record Separator byte (`0x1E`, `RS`) and terminated by an ASCII Line Feed byte (`0x0A`, `LF`).
- **Why `0x1E` + `0x0A` matters**: Because `0x1E` is an unescaped control character that is illegal inside valid RFC 8259 JSON strings, a streaming parser can unambiguously resynchronize on the next `0x1E` boundary even if an earlier record was truncated or malformed. Meanwhile, the trailing `0x0A` ensures top-level primitive JSON values (such as numbers or booleans) terminate cleanly without ambiguity and allows line-oriented tooling to inspect records.

## 2. Incremental Streaming and Error Recovery

Compared to wrapping records in a single JSON array or using ad-hoc newline-delimited JSON (NDJSON):

- **Bounded memory**: Producers can emit records incrementally as events arrive without buffering the entire dataset, and consumers can parse each record as soon as its `0x0A` terminator (or the next `0x1E`) arrives.
- **Truncation detection**: If a writer crashes mid-record, the incomplete fragment lacks valid JSON termination (or lacks `0x0A` for top-level numbers/literals) and is isolated from subsequent records once the next `0x1E` appears.
- **Pretty-printed compatibility**: Unlike strict NDJSON, an individual JSON text inside an `application/json-seq` frame may contain embedded newlines (`0x0A`) because `0x1E` -- not newline -- is the authoritative start-of-record delimiter.

## 3. Practical Implementation Notes

- **Control character visibility**: Because `0x1E` is non-printable in most editors and terminals, CLI tooling (such as `jq --seq`) and HTTP clients should explicitly declare `Accept: application/json-seq` and handle `0x1E` framing rather than assuming plain `application/json`.
- **Consecutive `0x1E` handling**: Parsers should ignore empty frames caused by repeated `0x1E` bytes and report or skip malformed JSON texts without aborting the entire stream when fault-tolerant log/event ingestion is desired.

## 4. Primary Sources

- RFC 7464: JavaScript Object Notation (JSON) Text Sequences: https://www.rfc-editor.org/info/rfc7464/
- OpenAPI v3.2.0 JSON Streaming (`application/json-seq` overview): https://bump.sh/blog/json-streaming-openapi-3-2/
