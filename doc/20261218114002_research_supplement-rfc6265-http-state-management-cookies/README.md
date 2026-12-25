# Research Supplement: RFC 6265 HTTP State Management Mechanism (Cookies)

- **Batch**: `21513-b345` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C457`-`C459`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Barth, _HTTP State Management Mechanism_, RFC 6265, April 2011 -- https://www.rfc-editor.org/rfc/rfc6265
- **Scope Note**: Covers the core RFC 6265 wire syntax, lenient user-agent parsing, domain/path matching, and cookie-store eviction model; distinct from cookie-prefix hardening (`21513-b60`).

## 1. Wire Grammar and Lenient User-Agent Parsing (C457)

RFC 6265 intentionally separates strict **origin-server generation grammar** (Section 4) from lenient **user-agent parsing rules** (Section 5):

- **Origin-Server `Set-Cookie` Syntax (Section 4.1.1)**:
  - `set-cookie-string = cookie-pair *( ";" SP cookie-av )`
  - `cookie-name` is an HTTP `token`; `cookie-value` is either `*cookie-octet` or `DQUOTE *cookie-octet DQUOTE`, where `cookie-octet` excludes CTLs, whitespace, DQUOTE, comma, semicolon, and backslash.
  - Standard attributes: `Expires=<sane-cookie-date>`, `Max-Age=<non-zero-digit *DIGIT>`, `Domain=<domain-value>`, `Path=<path-value>`, `Secure`, `HttpOnly`, and opaque `extension-av`.
  - Origin servers must not fold multiple `Set-Cookie` headers into a single comma-separated header field because `Expires` dates contain unquoted commas.
- **User-Agent `Set-Cookie` Parsing (Section 5.2)**:
  - Split on the first `;` to isolate `name-value-pair` from `unparsed-attributes`.
  - Ignore the header if `name-value-pair` lacks `=`. Strip leading/trailing WSP around name and value; ignore if the resulting name is empty.
  - Process attributes sequentially; if both `Max-Age` and `Expires` appear, **`Max-Age` takes precedence** regardless of attribute order (Section 5.3 step 3). A `Max-Age <= 0` expires the cookie immediately (earliest representable date).
  - **Date Parsing (Section 5.1.1)**: Tokenizes date strings on delimiter characters (`0x09`, `0x20-0x2F`, `0x3B-0x40`, `0x5B-0x60`, `0x7B-0x7E`) to extract time (`HH:MM:SS`), day-of-month (`1-31`), month (`jan`-`dec`), and year (2-digit years `70-99` map to `1970-1999`, `00-69` map to `2000-2069`, rejecting years `< 1601`).

## 2. Domain Matching, Path Matching, and Defaulting (C458)

### Domain Matching (Section 5.1.3)

A canonicalized request host string matches a cookie domain string if and only if:

1. Both strings are identical (case-insensitive ASCII after canonicalization), **or**
2. The domain string is a suffix of the request host, the character immediately preceding the suffix in the request host is `.` (`0x2E`), and the request host is **not an IP address**.

When `Domain` is omitted, the cookie is marked `host-only-flag = true` and scoped strictly to the canonicalized request host. When `Domain` is present, a leading `.` is stripped, the domain is rejected if it is a public suffix (unless it equals the request host, in which case `host-only-flag` becomes `true`), and it is rejected if the request host does not domain-match it.

### Path Matching and Default Path (Section 5.1.4)

- **Default Path**: If `Path` is absent or does not start with `/`, compute from `uri-path`: return `/` if `uri-path` is empty, does not start with `/`, or contains only one `/`; otherwise return the substring up to (excluding) the rightmost `/`.
- **Path-Match**: A `request-path` matches `cookie-path` if they are identical, if `cookie-path` is a prefix of `request-path` ending in `/`, or if `cookie-path` is a prefix of `request-path` and the next character in `request-path` is `/`.

## 3. Cookie Store Model, Serialization, and Spec-Gen Invariants (C459)

- **Identity Key and Replacement (Section 5.3)**: A cookie is uniquely keyed in the store by the 3-tuple `(name, domain, path)`. Inserting a cookie with an existing tuple removes the old cookie while preserving its original `creation-time` (unless an `HttpOnly` cookie is targeted by a non-HTTP API, which must be rejected).
- **Eviction Priority (Section 5.3 step 12)**: When capacity limits are reached (RFC 6265 Section 6.1 recommends at least 3000 total cookies, 50 per domain, and 4096 bytes per cookie), evict in strict order: (1) expired cookies, (2) cookies sharing a domain exceeding per-domain limits, (3) all cookies ordered by oldest `last-access-time`.
- **`Cookie` Header Serialization Order (Section 5.4)**: Matching cookies (respecting `host-only-flag`, `secure-only-flag`, `http-only-flag`, domain-match, and path-match) are sorted:
  1. Longer `path` first.
  2. Among equal path lengths, earlier `creation-time` first.
     Serialized as `name=value` joined by `; ` (`0x3B 0x20`).
- **Parser & Store Test Targets**:
  1. Verify `Max-Age` overrides `Expires` even when `Expires` appears later in `Set-Cookie`.
  2. Verify IP literal request hosts never domain-match suffix `Domain` attributes.
  3. Verify `path=/app` does not match `/application` (boundary `/` check).
  4. Verify `Cookie` header ordering preserves longer path before shorter path and older `creation-time` before newer on equal paths.
- **Primary Source**: A. Barth, *HTTP State Management Mechanism*, RFC 6265, April 2011 -- https://www.rfc-editor.org/rfc/rfc6265
  Serialized as `name=value` joined by `; ` (`0x3B 0x20`).
