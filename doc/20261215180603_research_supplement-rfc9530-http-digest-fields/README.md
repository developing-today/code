# Research Supplement: RFC 9530 HTTP Digest Fields

- **Batch**: `21513-b217` (`code-producer-seat`)
- **Track / Tasks**: Track E (`E286`, `E287`, `E288`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 9530, _Digest Fields_, Proposed Standard, February 2024 (obsoletes RFC 3230): https://www.rfc-editor.org/info/rfc9530/
  - HTTPBIS Digest Headers Specification Draft (`draft-ietf-httpbis-digest-headers-13`): https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-digest-headers-13

## 1. Field Taxonomy: Content vs. Representation (E286)

RFC 9530 obsoletes RFC 3230 and its legacy `Digest` and `Want-Digest` headers, replacing them with four HTTP Structured Field Dictionaries that explicitly separate wire message content from selected representation data:

| Field Name            | Category                   | Scope                                                                                                                                                                        |
| :-------------------- | :------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Content-Digest`      | Integrity field            | Covers the actual HTTP message content bytes transferred in this message (HTTP Semantics Section 6.4).                                                                       |
| `Repr-Digest`         | Integrity field            | Covers the full selected representation data (HTTP Semantics Section 8.1), including across partial/range requests (`206 Partial Content`) or `Content-Location` references. |
| `Want-Content-Digest` | Integrity preference field | Expresses sender preference for algorithms to include in `Content-Digest`.                                                                                                   |
| `Want-Repr-Digest`    | Integrity preference field | Expresses sender preference for algorithms to include in `Repr-Digest`.                                                                                                      |

Both `Content-Digest` and `Repr-Digest` are tied to the representation's `Content-Encoding` and `Content-Type`: changing content coding (for example, applying `gzip`) changes the digest bytes.

## 2. Structured Field Dictionary Encoding (E287)

All four fields use RFC 8941 / RFC 9651 Structured Field **Dictionary** syntax:

- **Integrity fields (`Content-Digest`, `Repr-Digest`)**: Each dictionary key is an IANA-registered hash algorithm identifier (such as `sha-256` or `sha-512`), and its value is a Structured Field **Byte Sequence** (Base64 delimited by colons `:...:`).

```http
Content-Digest: sha-256=:X48E9qOokqqrvdts8nOJRJN3OWDUoyWxBf7kbu9DBPE=:
Repr-Digest: sha-512=:WZDPaVn/7XgHaAy8pmojAkGWoRx2UFChF41A2svX+TaPm+AbwAgBWnrIiYllu7BNNyealdVLvRwEmTHWXvJwew==:
```

- **Integrity preference fields (`Want-Content-Digest`, `Want-Repr-Digest`)**: Each dictionary key is a hash algorithm identifier mapped to an **Integer** in the inclusive range `0..=10` representing ascending relative weighted preference, where `0` explicitly means "do not use":

```http
Want-Repr-Digest: sha-512=3, sha-256=10, unixsum=0
```

### Algorithm Registry Lifecycle

The IANA HTTP Digest Algorithm Values registry tracks algorithm status across three states:

- `Active` (recommended for current deployments, such as `sha-256` and `sha-512`)
- `Provisional` (experimental or pending stabilization)
- `Deprecated` (legacy algorithms retained for interoperability diagnostics, such as `md5` or `sha`)

## 3. Trailers and Security Boundaries (E288)

- **HTTP Trailers**: `Content-Digest` and `Repr-Digest` may be sent in HTTP trailer sections (for example, when streaming dynamically generated payloads whose final digest is only known at end-of-stream) and merged into the message header fields per HTTP trailer rules.
- **No Header or Message-Level Authentication**: Digest fields protect only the payload bytes (content or representation), not HTTP header fields, status codes, or request targets. When end-to-end authenticity of both headers and payload is required, RFC 9530 integrity fields are intended to be paired with HTTP Message Signatures (RFC 9421) by signing the `content-digest` or `repr-digest` component.

## 4. Implementation Checklist for Spec-Gen Tooling

- Parse all four fields with a compliant Structured Field Dictionary parser; reject bare RFC 3230 `=` Base64 values lacking `:...:` Byte Sequence delimiters.
- Validate `Want-*` preference integers are strictly within `0..=10` and treat `0` as an explicit exclusion.
- Compute `Content-Digest` over encoded transfer content (post-`Content-Encoding`, pre-`Transfer-Encoding`) and `Repr-Digest` over the complete selected representation.
- Support receiving digest fields in HTTP trailers for chunked/streaming bodies.
