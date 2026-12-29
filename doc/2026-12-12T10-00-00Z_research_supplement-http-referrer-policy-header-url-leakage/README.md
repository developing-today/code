# Track E Supplement (E70-E72): HTTP Referrer-Policy Header -- Browser Defaults, Fallbacks & URL Leakage Prevention

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Platform Security, Browser Isolation & HTTP Headers) -- `E70`, `E71`, `E72`
- **Created**: 2026-12-12T10:00:00Z

## 1. Scope & Motivation

Every outbound navigation, stylesheet fetch, image load, or link click from a
web application can transmit the current page's URL in the `Referer` request
header. When URLs contain tenant slugs, password-reset tokens, internal search
queries, or OAuth state parameters, lax referrer policies leak sensitive paths
and query strings to third-party origins. The W3C `Referrer-Policy` header gives
servers explicit, defense-in-depth control over what browsers disclose.

## 2. Core Policies & Parsing Rules (`E70`)

| Policy Directive                                               | Same-Origin | Cross-Origin (HTTPS -> HTTPS) | Cross-Origin Downgrade (HTTPS -> HTTP) |
| -------------------------------------------------------------- | ----------- | ----------------------------- | -------------------------------------- |
| **`no-referrer`**                                              | Omitted     | Omitted                       | Omitted                                |
| **`same-origin`**                                              | Full URL    | Omitted                       | Omitted                                |
| **`strict-origin`**                                            | Origin only | Origin only                   | Omitted                                |
| **`strict-origin-when-cross-origin`** (modern browser default) | Full URL    | Origin only                   | Omitted                                |
| **`no-referrer-when-downgrade`**                               | Full URL    | Full URL                      | Omitted                                |

Key specification mechanics:

- **Comma-Separated Fallback Lists**: `Referrer-Policy` accepts a
  comma-separated list of policy tokens (for example,
  `Referrer-Policy: no-referrer, strict-origin-when-cross-origin`); browsers
  select the **last** recognized token so older clients can safely fall back.
- **Spelling Differences Across Surfaces**: HTML link relations use
  `rel="noreferrer"` (no hyphen), whereas the HTTP header and
  `<meta name="referrer" content="no-referrer">` use the hyphenated
  `no-referrer` token.

Primary references:

- MDN Web Docs -- `Referrer-Policy` HTTP Header: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Referrer-Policy
- W3C -- Referrer Policy Specification: https://www.w3.org/TR/referrer-policy/

## 3. Common Pitfalls & Interoperability Edge Cases (`E71`)

- **`no-referrer` and `Origin: null` on Form Submissions**: Under `no-referrer`,
  certain navigate-mode requests (such as cross-origin or same-origin HTML form
  POSTs depending on browser rules) can emit `Origin: null`, breaking
  strict `Origin`-based CSRF checks, whereas CORS `fetch()` POST requests still
  transmit the real `Origin`.
- **Same-Origin Analytics vs. External Privacy**: Choosing `no-referrer`
  globally strips intra-app `Referer` headers used by internal routing or
  server-side CSRF fallback checks; `same-origin` or
  `strict-origin-when-cross-origin` preserves internal paths while blocking
  cross-origin path and query-string leakage.
- **Sensitive Tokens in URLs Remain a Primary Anti-Pattern**: `Referrer-Policy`
  cannot prevent leakage via browser history, proxy logs, or copy-pasted URLs;
  short-lived tokens should be exchanged into HTTP-only cookies or POST bodies
  immediately on landing.

## 4. Header Hardening Guidelines for ID (`E72`)

1. **Set an Explicit `Referrer-Policy` on Every HTML Response**: Default
   authenticated web portals to `strict-origin-when-cross-origin` (or
   `same-origin` when cross-origin origin disclosure is unwanted) rather than
   relying solely on implicit browser defaults.
2. **Use `no-referrer` on Token-Bearing Landing Pages**: Apply
   `Referrer-Policy: no-referrer` on invite, verification, and account-recovery
   endpoints, and avoid embedding third-party subresources on those views.
3. **Verify CSRF Middleware Against Chosen Policy**: Confirm that server-side
   CSRF checks handle `Origin` and `Sec-Fetch-Site` cleanly under the deployed
   `Referrer-Policy` for both HTML form posts and `fetch()` calls.
   | Policy Directive | Same-Origin | Cross-Origin (HTTPS -> HTTPS) | Cross-Origin Downgrade (HTTPS -> HTTP) |
   | --- | --- | --- | --- |
   | **`no-referrer`** | Omitted | Omitted | Omitted |
   | **`same-origin`** | Full URL | Omitted | Omitted |
   | **`strict-origin`** | Origin only | Origin only | Omitted |
   | **`strict-origin-when-cross-origin`** (modern browser default) | Full URL | Origin only | Omitted |
   | **`no-referrer-when-downgrade`** | Full URL | Full URL | Omitted |
