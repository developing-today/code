# Track C Supplement (C70-C72): HTTP Digest Fields (RFC 9530) -- Content-Digest, Repr-Digest & Negotiation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Web Protocols, APIs, Caching & HTTP Semantics) -- `C70`, `C71`, `C72`
- **Created**: 2026-12-12T09:11:00Z

## 1. Scope & Motivation

TLS protects HTTP messages hop-by-hop on the wire, not end-to-end across TLS-
terminating CDNs, reverse proxies, message queues, or cached responses. Legacy
RFC 3230 `Digest`/`Want-Digest` headers had ambiguous semantics across
`Content-Encoding`, partial `206` responses, and `HEAD` requests. RFC 9530
obsoletes RFC 3230 with four Structured-Field headers that separate message-
content integrity (`Content-Digest`) from full-representation integrity
(`Repr-Digest`).

## 2. RFC 9530 Header Taxonomy (`C70`)

| Header                    | Scope                                                                                                                                | Structured Field Representation                                                                                             |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- |
| **`Content-Digest`**      | Digest of the exact **HTTP message content** transferred in this message (e.g., the compressed bytes or `206` partial range payload) | Dictionary of `alg=:base64:` byte sequences, e.g., `Content-Digest: sha-256=:X48E9qOokqqrvdts8nOJRJN3OWDUoyWxBf7kbu9DBPE=:` |
| **`Repr-Digest`**         | Digest of the **selected representation** as a whole (independent of `206` range slicing or `HEAD` empty body)                       | Dictionary of `alg=:base64:` byte sequences; survives range requests and `HEAD` metadata checks                             |
| **`Want-Content-Digest`** | Sender's algorithm preferences for `Content-Digest`                                                                                  | Dictionary of `alg=<priority 0..10>` integers (e.g., `Want-Content-Digest: sha-256=8, sha-512=3`)                           |
| **`Want-Repr-Digest`**    | Sender's algorithm preferences for `Repr-Digest`                                                                                     | Dictionary of `alg=<priority 0..10>` integers (`0` = explicitly not wanted)                                                 |

Primary references:

- IETF RFC 9530 -- Digest Fields (`Content-Digest`, `Repr-Digest`, `Want-Content-Digest`, `Want-Repr-Digest`): https://www.rfc-editor.org/info/rfc9530/

## 3. Integrity vs. Authenticity & Proxy Pitfalls (`C71`)

- **Integrity Alone Does Not Authenticate**: Without a signature or MAC, an
  on-path attacker or compromised proxy that modifies the body can simply
  recompute `Content-Digest`. Pair `Content-Digest` with RFC 9421 HTTP Message
  Signatures (`Signature` + `Signature-Input` covering `content-digest`) when
  cryptographic authenticity is required.
- **Avoid Deprecated Algorithms**: Reject legacy `md5` and `sha` (SHA-1)
  digests from RFC 3230 era; standardize on `sha-256` and `sha-512`.
- **Transparent Compression & `Content-Digest` Mismatch**: If an intermediary
  applies or strips `Content-Encoding` (e.g., gzip/brotli), `Content-Digest`
  of the encoded bytes changes; verify which layer computes `Content-Digest`
  vs. `Repr-Digest`.

## 4. Payload Integrity Guidelines for ID (`C72`)

1. **Use RFC 9530 `Content-Digest` (`sha-256`) Instead of Legacy `Digest` or
   Custom `X-Content-SHA256` Headers**: Follow Structured Field byte-sequence
   syntax (`sha-256=:...:`).
2. **Pair `Content-Digest` with HTTP Message Signatures (RFC 9421) for Signed
   Webhooks & Write APIs**: Bind payload integrity directly into the signed
   header set rather than inventing custom HMAC body-hashing schemes.
3. **Use `Repr-Digest` on Resumable / `206 Partial Content` Artifact Downloads**:
   Allow clients to verify the complete reassembled artifact hash across
   chunked or resumed transfers.
