# RFC 6839: Additional Media Type Structured Syntax Suffixes

- **Batch**: `21513-b295` (`Track C`, cells `C391`-`C393`)
- **Primary Source**:
  - [RFC 6839: Additional Media Type Structured Syntax Suffixes](https://www.rfc-editor.org/info/rfc6839/) (January 2013, T. Hansen, A. Melnikov; updates RFC 3023; companion to BCP 13 / RFC 6838)

## 1. Structured Syntax Suffix Registry & Initial Suffixes (C391)

Building on the `+xml` convention introduced in RFC 3023 and the registry framework in BCP 13 (RFC 6838), RFC 6839 registers six foundational structured syntax suffixes for MIME media types:

- `+json`: Media types whose underlying representation is JSON, enabling generic JSON parsing and inspection (e.g., `application/problem+json`, `application/merge-patch+json`).
- `+ber` and `+der`: Media types encoded with ITU-T X.690 ASN.1 Basic Encoding Rules (BER) or Distinguished Encoding Rules (DER).
- `+fastinfoset` and `+wbxml`: Binary XML representations (ITU-T X.891 Fast Infoset and OMA WAP Binary XML).
- `+zip`: Container media types packaged in PKWARE ZIP format (e.g., OpenDocument and Office Open XML formats).

## 2. Generic Processing & Fallback Semantics (C392)

- **Layered dispatch**: A suffix signals to generic tools, proxies, and editors that if a specific subtype handler is unavailable, the payload can still be parsed according to the underlying structured syntax.
- **Change control & extensibility**: IESG holds change control over the initial suffix registrations, and later RFCs extend the registry using the same pattern (for example, `+json-seq` in RFC 8091 and `+cbor` in RFC 8949).

## 3. Security Considerations & Engineering Takeaways (C393)

- **Subtype-specific security risks**: Each concrete media type carrying a suffix (especially `+zip` containers or `+xml`/`+json` domain payloads) inherits both the generic syntax's parsing hazards (zip bombs, path traversal, deeply nested structures) and its own application-layer security model.
- **Engineering takeaways for `developing-today/code`**:
  - When implementing HTTP `Content-Type` dispatchers, match exact subtype first and fall back to structured suffix matching (`+json`, `+zip`, etc.) only for generic serialization/deserialization helpers -- never bypass subtype-specific schema or security validation.
  - Apply strict decompression/nesting limits uniformly whenever handling `+zip` or `+json` suffixed payloads.

Refs #21513
Refs #18437
Refs #20785

## Follow-up

- [SPEC.md](SPEC.md) -- structured-suffix dispatch spec (#27240).
