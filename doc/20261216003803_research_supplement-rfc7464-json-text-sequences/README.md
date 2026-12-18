# RFC 7464: JavaScript Object Notation (JSON) Text Sequences (`application/json-seq`)

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track C (`C304`-`C306`)
- **Batch**: `21513-b230` (`offset-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Wire Format

RFC 7464 (Williams; February 2015; Proposed Standard) defines a streaming format (`application/json-seq`) for sequences of independent JSON texts (logs, event streams, incremental exports) without wrapping them in a single outer JSON array:

- **Framing**: Each sequence element is prefixed with an ASCII Record Separator (`RS`, `0x1E`) and terminated with an ASCII Line Feed (`LF`, `0x0A`):
  ```text
  <0x1E><UTF-8 JSON text><0x0A>
  ```
- **Strict UTF-8**: JSON text sequences **MUST** use UTF-8 encoding; UTF-16 and UTF-32 **MUST NOT** be used.

## 2. Truncation Detection Canary (`0x0A`) for Top-Level Primitives

Section 2.4 highlights a subtle JSON parsing trap: while JSON objects (`{...}`), arrays (`[...]`), and strings (`"..."`) are self-delimited, top-level **numbers** (`12345`), **`true`**, **`false`**, and **`null`** are not. If a stream is truncated mid-number (`123` instead of `12345`), a naive parser could accept the truncated prefix as valid JSON.

- RFC 7464 solves this by requiring the trailing `0x0A` (`LF`) as a **canary octet** (or whitespace delimiter) after every encoded element: if a top-level number/boolean/null ends at `RS` or EOF without trailing whitespace (`LF`), the parser detects truncation.

## 3. Non-Fatal Error Recovery (Section 2.3)

- Unlike a single monolithic JSON document where one syntax error invalidates the entire payload, `application/json-seq` parsers **should not abort** on a malformed or truncated element.
- Instead, the parser reports or skips the invalid record and resynchronizes at the next `0x1E` (`RS`) octet, allowing log pipelines and append-only writers to recover cleanly after crashes or partial writes.
- Parsers should expose an option to warn or surface errors for truncated elements rather than silently dropping them.

## 4. Security and Signature Caveats (Section 3)

1. `application/json-seq` provides no cryptographic integrity protection and inherits all standard JSON parser risks (deep nesting, duplicate keys, resource exhaustion).
2. Repeated parsing and re-encoding can add or strip trailing `LF` bytes on individual elements, and JSON itself has no canonical byte form -- never compute detached signatures over re-serialized `json-seq` streams without an explicit canonicalization layer (e.g., RFC 8785 JCS) or raw-byte framing.

## 5. Primary Sources

- RFC 7464, JavaScript Object Notation (JSON) Text Sequences: https://www.rfc-editor.org/info/rfc7464/
