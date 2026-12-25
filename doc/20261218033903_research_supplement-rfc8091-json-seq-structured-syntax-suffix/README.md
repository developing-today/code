# RFC 8091: `+json-seq` Structured Syntax Suffix for JSON Text Sequences

Refs #21513, #18437, #20785

## Primary Sources

- [RFC 8091: A Media Type Structured Syntax Suffix for JSON Text Sequences](https://www.rfc-editor.org/info/rfc8091/)
- [RFC 7464: JavaScript Object Notation (JSON) Text Sequences](https://www.rfc-editor.org/rfc/rfc7464)

## Purpose & Registration Semantics

RFC 8091 (February 2017, E. Wilde) registers the **`+json-seq`** structured syntax suffix in the IANA Structured Syntax Suffix Registry (following RFC 6839 conventions).

- **When to use `+json-seq`**: Media types SHOULD use `+json-seq` (analogous to `+json`) when the representation is a sequence of JSON texts framed per RFC 7464 and generic JSON Text Sequence parsing produces a meaningful result for consumers that do not implement the more specific media type.
- **Framing inherited from RFC 7464**: Each element is UTF-8 encoded (UTF-16 and UTF-32 MUST NOT be used), preceded by an ASCII Record Separator (`RS`, `0x1E`) and terminated by a Line Feed (`LF`, `0x0A`) acting as a truncation canary for non-self-delimited top-level values (`number`, `true`, `false`, `null`). Parsers should skip malformed records to the next `RS` rather than aborting the entire stream.

## Security & Canonicalization Considerations

- **No integrity protection**: Like RFC 7464 and JSON (RFC 7159 / RFC 8259), `+json-seq` provides no cryptographic integrity protection; parsers must treat all inputs as untrusted and fail gracefully on malformed or malicious streams.
- **Trailing LF mutation & signature fragility**: Repeated parsing and re-encoding of a JSON text sequence can add or strip trailing `LF` bytes on individual sequence elements. Because neither JSON nor JSON Text Sequences define a canonical serialization form, naive parse-and-reencode pipelines can break cryptographic signature verification over raw sequence payloads.
