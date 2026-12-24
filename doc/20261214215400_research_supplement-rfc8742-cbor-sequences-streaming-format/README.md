# Research Supplement: RFC 8742 -- Concise Binary Object Representation (CBOR) Sequences

- **Batch**: `21513-b176` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C232`-`C234`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 8742: Concise Binary Object Representation (CBOR) Sequences](https://www.rfc-editor.org/info/rfc8742/) (C. Bormann, February 2020, Standards Track, DOI `10.17487/RFC8742`) and [CBOR Sequences: Streaming Independent Data Items](https://cborbook.com/part_1/cbor_sequences.html), detailing how `application/cbor-seq` serves as a compact binary counterpart to NDJSON/JSONL for append-only logs, telemetry streams, and incremental pipelines.

## 2. Recursive Grammar & Concatenation Closure (`C232`)

- **Formal definition (Section 2)**: A CBOR Sequence is either an empty (zero-length) byte sequence, or a single well-formed encoded CBOR data item immediately followed by another CBOR Sequence.
- **No wrapper array or end-of-sequence marker**: Because every CBOR data item is self-delimiting, items can be appended directly to a file or stream without knowing the total item count upfront and without rewriting a top-level array header. Concatenating any two valid CBOR Sequences yields another valid CBOR Sequence.
- **When to use a CBOR array instead**: RFC 8742 explicitly notes that if an explicit end-of-sequence indicator is required (to distinguish normal completion from truncation), encoding a definite- or indefinite-length CBOR array as a single CBOR data item is more appropriate.

## 3. Media Type, Structured Syntax Suffix & Diagnostic Notation (`C233`)

- **IANA registrations (Section 6)**:
  - Media type: `application/cbor-seq` (no required parameters, no fragment identifier syntax defined).
  - Structured syntax suffix: `+cbor-seq` (registered alongside `+cbor` so derived formats `xxx/yyy+cbor-seq` can be parsed by generic CBOR Sequence tooling before domain-specific processing).
- **Incremental decoding & pause/resume**: Producers and consumers can emit or decode one complete CBOR item at a time without needing a sub-item streaming CBOR parser. When a streaming decoder encounters a truncated trailing item, it can pause and resume once additional bytes arrive.
- **Diagnostic notation**: Represented in CBOR diagnostic notation as a comma-separated list of items (or enclosed in `<< ... >>` when embedded as a CBOR byte string).

## 4. Transport Framing & Untrusted-Input Guardrails (`C234`)

- **No built-in message framing over raw byte streams**: While individual items are self-delimiting, CBOR Sequences do not provide error-recovery resynchronization boundaries like newline delimiters in NDJSON; over raw TCP or untrusted streams, protocols either rely on message-framed transports (e.g., WebSockets) or add explicit framing/length prefixes if skipping or recovery is required.
- **Untrusted input safety**: RFC 8742 emphasizes that decoders MUST treat incoming sequences as untrusted and fail gracefully on malformed or deeply nested adversarial inputs.

## 5. Actionable Engineering Takeaways

1. **Use `application/cbor-seq` for binary append-only logs, IoT sensor feeds, and record exports**: Avoids NDJSON text/Base64 overhead while allowing direct file/stream concatenation.
2. **Use a definite-length CBOR array instead when truncation detection is mandatory**: CBOR Sequences have no end-of-sequence sentinel by design.
3. **Tag media types explicitly with `application/cbor-seq` or `+cbor-seq`**: Ensures receivers select an iterative sequence decoder rather than rejecting trailing bytes after the first CBOR item.

## 6. References

- [RFC 8742: Concise Binary Object Representation (CBOR) Sequences (RFC Editor)](https://www.rfc-editor.org/info/rfc8742/)
- [CBOR Book: CBOR Sequences -- Streaming Independent Data Items](https://cborbook.com/part_1/cbor_sequences.html)
- [IETF Datatracker: `draft-ietf-cbor-sequence-00`](https://datatracker.ietf.org/doc/html/draft-ietf-cbor-sequence-00)
