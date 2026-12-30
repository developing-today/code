# Research Supplement: RFC 9110 Section 10.2.1 HTTP `Allow` Header & `405 Method Not Allowed`

- **Batch**: `21513-b163` (`code-producer-seat`)
- **Track / Cells**: Track E (`E214`-`E216`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics, Section 10.2.1 (`Allow`)](https://datatracker.ietf.org/doc/html/rfc9110), covering the normative requirement to include `Allow` in `405 (Method Not Allowed)` responses, method advertisement in `OPTIONS` responses, and how clients and servers handle dynamic method sets.

## 2. Mandatory `Allow` on `405 (Method Not Allowed)` (`E214`)

- **Normative server requirement**: Under RFC 9110 Section 10.2.1, an origin server **MUST** generate an `Allow` header field in a `405 (Method Not Allowed)` response, listing the set of methods currently supported by the target resource.
- **Empty list validity**: An empty `Allow` field value is syntactically valid and indicates that the target resource currently allows no methods (for example, a temporarily disabled or tombstone resource).

## 3. `OPTIONS` Responses & Dynamic Method Sets (`E215`)

- **Capability advertisement**: Servers also use `Allow` in successful `OPTIONS` responses to enumerate the HTTP methods accepted by the target resource (for example, `Allow: GET, HEAD, OPTIONS`).
- **Advisory nature over time**: Because the set of allowed methods for a resource can change dynamically (due to state transitions, authorization, or feature toggles), a client receiving `Allow` treats it as an accurate snapshot at response time rather than a permanent guarantee.

## 4. `405 (Method Not Allowed)` vs. `501 (Not Implemented)` (`E216`)

- **Resource-scoped vs. server-wide**: Return `405 (Method Not Allowed)` (with `Allow`) when the server recognizes the request method in general, but the _target resource_ does not support it. Return `501 (Not Implemented)` when the server does not recognize or support the request method at all.
- **Intermediary preservation**: Proxies and gateways MUST NOT strip or arbitrarily rewrite the origin server's `Allow` header when forwarding a `405` response, except when the intermediary itself enforces a stricter method policy.

## 5. Actionable Engineering & API Takeaways

1. **Test every route's `405` path for a valid `Allow` header**: Web frameworks and custom routers frequently omit `Allow` on fallback handlers, violating RFC 9110's `MUST`.
2. **Keep `Allow` consistent across `405` and `OPTIONS`**: Derive both from the same router method table so advertised methods never drift from actual handlers.
3. **Include `HEAD` whenever `GET` is supported**: Align `Allow` with RFC 9110's expectation that resources supporting `GET` also support `HEAD`.

## 6. References

- [RFC 9110: HTTP Semantics (Section 10.2.1 `Allow` & Section 15.5.6 `405 Method Not Allowed`)](https://datatracker.ietf.org/doc/html/rfc9110)
