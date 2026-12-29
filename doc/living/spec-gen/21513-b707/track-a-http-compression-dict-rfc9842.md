# Track A (A937-A939): HTTP Compression Dictionary Transport (RFC 9842)

- **Source**: [RFC 9842](https://www.rfc-editor.org/info/rfc9842/) (Proposed Standard, September 2025, HTTPBIS / WIT Area; P. Meenan, Ed., Y. Weiss, Ed.)
- **Batch / Seat**: `21513-b707` / `primary-producer-seat`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Dictionary Negotiation & Matching Rules (Sections 2-3)

RFC 9842 defines HTTP Structured Field (`RFC 9651`) headers and content encodings allowing designated HTTP responses to serve as external compression dictionaries for subsequent delta-compressed or template-compressed responses across all HTTP versions (HTTPS secure contexts only).

- **`Use-As-Dictionary` (Response Header, Structured Dictionary)**:
  - `match` (required String): Same-origin WHATWG URL Pattern on percent-encoded paths; MUST NOT contain regexp groups.
  - `match-dest` (optional Inner List of Strings, default empty = match all Fetch destinations).
  - `id` (optional String, up to 1024 chars): Opaque server identifier; MUST NOT replace SHA-256 validation.
  - `type` (optional Token, default `raw`): Clients MUST ignore dictionaries with unknown `type`.
- **`Available-Dictionary` & `Dictionary-ID` (Request Headers)**: Client sends at most one `Available-Dictionary` Structured Byte Sequence containing the 32-byte SHA-256 hash of the best fresh/stale-allowed matching dictionary (precedence: matching `match-dest` > longest `match` > most recently fetched) and MUST echo `Dictionary-ID` if `id` was non-empty.
- **Link Relation**: `rel="compression-dictionary"` triggers deferred dictionary prefetch (response still requires `Use-As-Dictionary` and caching headers).

## Registered Content Encodings (Sections 4-7)

- **`dcb` (Dictionary-Compressed Brotli)**: 36-byte fixed header (`0xff 0x44 0x43 0x42` + 32-byte SHA-256 dictionary hash) followed by a Shared Brotli (`RFC 9841`) stream using `raw` prefix dictionary and window `<= 16 MB`. Clients advertising `dcb` MUST support up to 16 MB windows.
- **`dcz` (Dictionary-Compressed Zstandard)**: 40-byte fixed Zstandard skippable-frame header (`0x5e 0x2a 0x4d 0x18 0x20 0x00 0x00 0x00` + 32-byte SHA-256 hash) followed by a Zstandard (`RFC 8878`) stream using a raw dictionary. Clients advertising `dcz` MUST support windows of `max(8 MB, 1.25 * dict_size)` capped at `128 MB`.
- **Content Negotiation & Caching**: Clients MUST NOT send `dcb`/`dcz` in `Accept-Encoding` unless a matching dictionary is available. Cacheable dictionary-compressed responses MUST include `Vary: accept-encoding, available-dictionary`.
- **IANA**: Permanent registrations for `dcb`, `dcz`, `Use-As-Dictionary`, `Available-Dictionary`, `Dictionary-ID`, and `compression-dictionary`.

## Security & Privacy Invariants (Sections 8-10)

- **HTTPS-Only & Drop-on-Failure**: MUST only be used in secure contexts; if any mitigation fails, clients MUST drop the response and return an error.
- **Same-Origin / CORS Readability**: Both dictionary and compressed response must be same-origin or pass CORS (`Sec-Fetch-Site` / `Sec-Fetch-Mode` / `Access-Control-Allow-Origin` server check).
- **Cookie-Equivalent Privacy Partitioning**: Clients MUST partition dictionary storage at least as strictly as cookies (`RFC 6265`) and clear dictionaries whenever cookies are cleared.
