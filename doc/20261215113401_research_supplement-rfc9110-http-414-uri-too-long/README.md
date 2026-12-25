# Track E Research Supplement: RFC 9110 Section 15.5.15 (`414 URI Too Long`)

- **Cells**: `E268`, `E269`, `E270`
- **Batch**: `21513-b204` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Normative Semantics (E268)

RFC 9110 Section 15.5.15 defines `414 (URI Too Long)` as a `4xx` client error indicating that the server refuses to service the request because the target URI exceeds what the server is willing to interpret.

- **Typical Triggers**:
  - Improper client conversion of a `POST` form or payload into a `GET` request carrying an oversized query string.
  - Infinite redirection loops where a redirected URI prefix repeatedly appends a suffix of itself (for example, nested `return_url` query parameters).
  - Adversarial probing targeting fixed-size request-line parsers or buffer-overflow flaws.
- **Minimum Interoperability Floor**: RFC 9110 Section 4.1 RECOMMENDS that all senders and recipients support URIs of at least **8,000 octets** in protocol elements, noting that on-wire representations (such as the HTTP/1.1 request line including method and protocol version) will be correspondingly larger.
- **Reason Phrase Variants**: Legacy stacks emit `414 Request-URI Too Long` (Apache httpd) or `414 Request-URI Too Large` (nginx `NGX_HTTP_REQUEST_URI_TOO_LARGE`); clients MUST branch on the numeric status code `414` rather than the reason phrase.

## 2. Caching, Retries, and Boundary Distinctions (E269)

- **Heuristic Cacheability**: Per RFC 9110 Section 15.5.15 and RFC 9111 Section 4.2.2, a `414` response is **heuristically cacheable** unless overridden by method semantics or explicit `Cache-Control` directives (contrasting with `429 Too Many Requests`).
- **Retry Discipline**: Clients MUST NOT blindly retry the identical URI; recovery requires shortening the URI, moving parameters into a `POST`/`PUT` request body, or persisting large filter state server-side behind a short opaque handle.
- **Status Code Disambiguation**:
  - `414 URI Too Long`: target URI / request line exceeds server limit.
  - `431 Request Header Fields Too Large` (RFC 6585 Section 5): one or more request header fields (or the total header block) exceed server limits.
  - `413 Content Too Large` (RFC 9110 Section 15.5.14): request message body exceeds server limits.

## 3. Proxy and Origin Enforcement Points (E270)

Every hop in the request path enforces its own ceiling, so raising an origin limit alone does not resolve edge rejections:

- **nginx**: `large_client_header_buffers` (default `4 8k`) bounds the entire HTTP/1.1 request line to a single buffer; exceeding it returns `414`.
- **Apache httpd**: `LimitRequestLine` bounds the request line (default 8190 bytes).
- **CDNs and Gateways**: Edge proxies (e.g., Cloudflare 16 KB URL ceiling) enforce independent limits; shareable links are conventionally kept below ~2,000 characters for broad client and middleware compatibility.

## Sources

- IETF RFC 9110, _HTTP Semantics_, Section 4.1 (URI References) and Section 15.5.15 (`414 URI Too Long`): https://datatracker.ietf.org/doc/rfc9110/
- IETF RFC 9111, _HTTP Caching_, Section 4.2.2 (Calculating Heuristic Freshness): https://datatracker.ietf.org/doc/rfc9111/
- IETF RFC 9110, *HTTP Semantics*, Section 4.1 (URI References) and Section 15.5.15 (`414 URI Too Long`): https://datatracker.ietf.org/doc/rfc9110/
- IETF RFC 9111, *HTTP Caching*, Section 4.2.2 (Calculating Heuristic Freshness): https://datatracker.ietf.org/doc/rfc9111/
