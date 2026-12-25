# Research Supplement: RFC 9110 Section 8.7 HTTP `Content-Location` vs `Location`

- **Batch**: `21513-b161` (`code-producer-seat`)
- **Track / Cells**: Track E (`E211`-`E213`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics, Section 8.7 (`Content-Location`)](https://datatracker.ietf.org/doc/html/rfc9110) alongside its application in modern HTTPbis specifications such as [HTTP `QUERY` Method (`draft-ietf-httpbis-safe-method-w-body`)](https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-safe-method-w-body-05), clarifying how `Content-Location` differs from `Location` and why it does not alter relative-reference base URIs.

## 2. `Content-Location` vs. `Location` (`E211`)

- **Different roles in HTTP Semantics**: RFC 9110 explicitly distinguishes `Content-Location` (Section 8.7) from `Location` (Section 10.2.2):
  - **`Content-Location`** supplies a direct URI for the _representation enclosed in the response payload_ (for example, a specific negotiated variant or a direct URI where the returned result can be fetched via `GET`).
  - **`Location`** identifies a target URI for redirection (`3xx`) or a newly created/located resource (`201 Created`) rather than describing the enclosed payload itself.
- **Concrete contrast in HTTP `QUERY` responses**: A successful `QUERY` response can include `Content-Location` pointing to a resource representing the _results_ of the query operation, whereas `Location` points to a resource representing the _query operation itself_ so a client can `GET` it later to repeat the query without resending parameters.

## 3. Base URI Non-Mutation (`E212`)

- **Does not alter the base URI**: Unlike legacy assumptions from RFC 2616, under RFC 9110 Section 8.7 (and reaffirmed in HTTPbis drafts), `Content-Location` does NOT change the base URI for resolving relative references inside the response payload. Relative links continue to resolve against the request's effective target URI unless overridden by an in-band base element (such as HTML `<base>`).

## 4. Security & Privacy Considerations for Generated URIs (`E213`)

- **Avoid leaking sensitive request payloads in generated URIs**: When a server synthesizes a temporary or direct resource URI for `Content-Location` (or `Location`) -- such as in response to a `POST` or `QUERY` carrying sensitive filter parameters -- the generated URI SHOULD NOT expose the original request content in plaintext (because URIs routinely appear in proxy logs, browser history, and `Referer` headers).
- **Same-origin and trust boundaries**: Clients and caches must not blindly trust a cross-origin `Content-Location` header as authoritative proof that the response came from that other origin.

## 5. Actionable Engineering Takeaways

1. **Never use `Content-Location` as a redirect instruction**: Use `Location` with an appropriate `3xx` status code (or `201 Created`) when directing clients to another URI.
2. **Keep relative-link resolution anchored to the request target URI**: Do not rewrite base URIs from `Content-Location` headers in HTTP clients or crawlers.
3. **Mint opaque identifiers for `Content-Location` result URIs**: Never echo raw query bodies or sensitive parameters into `Content-Location` URLs.

## 6. References

- [RFC 9110: HTTP Semantics (Section 8.7 `Content-Location` & Section 10.2.2 `Location`)](https://datatracker.ietf.org/doc/html/rfc9110)
- [HTTP `QUERY` Method (`draft-ietf-httpbis-safe-method-w-body-05`)](https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-safe-method-w-body-05)
  - **`Content-Location`** supplies a direct URI for the *representation enclosed in the response payload* (for example, a specific negotiated variant or a direct URI where the returned result can be fetched via `GET`).
- **Concrete contrast in HTTP `QUERY` responses**: A successful `QUERY` response can include `Content-Location` pointing to a resource representing the *results* of the query operation, whereas `Location` points to a resource representing the *query operation itself* so a client can `GET` it later to repeat the query without resending parameters.
