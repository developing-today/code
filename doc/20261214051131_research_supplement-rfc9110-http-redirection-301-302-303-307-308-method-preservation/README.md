# Research Supplement: RFC 9110 Section 15.4 -- HTTP Redirection (`301`/`302` vs. `307`/`308` & `303`)

- **Batch**: `21513-b143` (`code-producer-seat`)
- **Track / Cells**: Track E (`E187`-`E189`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes HTTP `3xx` redirection semantics -- specifically permanent vs. temporary status codes, legacy `POST`-to-`GET` rewriting on `301`/`302` vs. strict method preservation on `307`/`308`, `303 See Other`, and unsafe-method redirection cautions -- from [RFC 9110: HTTP Semantics (Section 15.4)](https://datatracker.ietf.org/doc/html/rfc9110).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Method Preservation & Cacheability Matrix

RFC 9110 Section 15.4 documents that although HTTP/1.0 originally defined `301` and `302` as method-preserving, early user agents converged on rewriting `POST` to `GET` on redirect. RFC 9110 codifies that legacy allowance for `301`/`302` while standardizing `307` and `308` for unambiguous method preservation:

- **`301 Moved Permanently`**: Permanent move, heuristically cacheable by default; clients **may** rewrite `POST` to `GET` (dropping the request body).
- **`308 Permanent Redirect`**: Permanent move, heuristically cacheable by default; clients **must preserve** the original request method and body.
- **`302 Found`**: Temporary redirect, not cacheable by default; clients **may** rewrite `POST` to `GET`.
- **`307 Temporary Redirect`**: Temporary redirect, not cacheable by default; clients **must preserve** the original request method and body.
- **`303 See Other`**: Indirect response pointing via `Location` to a different resource (e.g., Post/Redirect/Get confirmation page) retrieved via `GET` (while `HEAD` stays `HEAD`).

### 2.2 Automatic Redirection & Unsafe Methods

- **Relative `Location` Resolution**: When automatically following a redirect, a user agent resolves the `Location` header value relative to the original target URI.
- **Unsafe-Method Caution**: RFC 9110 warns that automatic redirection must be handled carefully for methods not known to be safe (Section 9.2.1, e.g., `POST`/`PUT`/`DELETE`), because silently replaying an unsafe request (or a non-replayable streaming body) to a new target URI can cause unintended side effects or fail with a transport error.

## 3. Architecture & Operational Guardrails

| Hazard                                                             | Root Cause                                                                                       | Guardrail                                                                                                    |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------ |
| API `POST`/`PUT` webhook payload silently dropped on endpoint move | Returning `301` or `302` on mutating API routes (causing HTTP clients to switch `POST` to `GET`) | Return `308` (permanent) or `307` (temporary) whenever non-`GET` API endpoints must preserve method and body |
| Duplicate form submission on browser refresh                       | Returning `200 OK` or `307` directly after a browser form `POST`                                 | Respond with `303 See Other` pointing to a `GET`-able result URI (Post/Redirect/Get pattern)                 |
| Permanent redirect stuck in client/CDN caches during rollback      | Using `301` or `308` for temporary maintenance or A/B routing without explicit `Cache-Control`   | Use `302` or `307` (and explicit `Cache-Control: no-store` if needed) for any reversible redirect            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9110: HTTP Semantics -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc9110)
