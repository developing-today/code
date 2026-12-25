# Research Supplement: RFC 9110 Section 10.2.2 `Location` Header -- URI References, `201`/`3xx` & Fragments

- **Batch**: `21513-b177` (`code-producer-seat`)
- **Track / Cells**: Track E (`E232`-`E234`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110) (Sections 4.2.5, 8.2/8.7, 10.2.2, 15.3.2, 15.4, and 17.11) alongside the [Zalando RESTful API Guidelines](http://opensource.zalando.com/restful-api-guidelines/), clarifying `Location = URI-reference` syntax, distinct semantics across `201` and `3xx` responses, and security considerations around fragment disclosure after redirects.

## 2. Syntax & Status-Code Semantics (`E232`)

- **Single `URI-reference` grammar**: RFC 9110 Section 10.2.2 defines `Location = URI-reference`, meaning the value is a single URI reference that may be either an absolute URI or a relative reference resolved against the effective request URI.
- **Semantics depend on method + status code**:
  - **`201 Created` (Section 15.3.2)**: `Location` identifies the primary newly created resource resulting from the request (for example, `Location: /orders/42` after `POST /orders`).
  - **`3xx` Redirection (Section 15.4)**: `Location` provides the preferred target URI for automatic or user-guided redirection (`301`, `302`, `303`, `307`, `308`).
  - **`Location` vs `Content-Location`**: `Location` points to a newly created resource or redirect target, whereas `Content-Location` identifies a direct URI for the specific representation enclosed in the message payload.

## 3. Fragment Identifiers & Redirect Privacy (`E233`)

- **Fragment handling across redirects (Section 4.2.5 & 17.11)**: Because fragment identifiers (`#section`) are client-side and not transmitted on the wire in HTTP requests, when a redirect `Location` omits a fragment, user agents preserve the original request's fragment on the redirected target URI. If `Location` itself includes a fragment, it overrides the original fragment.
- **Disclosure of fragments after redirects (Section 17.11)**: Carrying a fragment across a cross-origin redirect can expose client-side fragment state (such as OAuth/SPA tokens or internal anchor IDs) to the destination origin's scripts; servers issuing cross-origin redirects should be aware of fragment carry-over and avoid placing sensitive data in URI fragments or query parameters (Section 17.9).

## 4. API & Proxy Operational Guardrails (`E234`)

- **Never emit multiple `Location` headers**: Because `Location` is a single `URI-reference` (not a comma-separated list), duplicate `Location` fields create ambiguous client behavior and must be rejected or deduplicated at gateways.
- **Use relative references carefully behind reverse proxies**: Relative `Location` values avoid scheme/host mismatches when TLS terminates at a proxy, provided the client resolves against the public request URI; absolute URIs require accurate `Forwarded` / `X-Forwarded-Proto` reconstruction.

## 5. Actionable Engineering Takeaways

1. **Always return `Location` on `201 Created` pointing to the canonical resource URI**: Lets API clients fetch or update the newly created entity without parsing custom JSON fields.
2. **Validate redirect `Location` targets against an allowlist**: Prevents open-redirect vulnerabilities and unintended cross-origin fragment carry-over.
3. **Keep `Location` and `Content-Location` distinct**: Use `Location` for creation/redirect targets and `Content-Location` for content-negotiated representation addresses.

## 6. References

- [IETF RFC 9110: HTTP Semantics (Sections 10.2.2, 15.3.2, 15.4, 17.11)](https://datatracker.ietf.org/doc/html/rfc9110)
- [Zalando RESTful API and Event Guidelines (`Location` & `201`/`202` usage)](http://opensource.zalando.com/restful-api-guidelines/)
