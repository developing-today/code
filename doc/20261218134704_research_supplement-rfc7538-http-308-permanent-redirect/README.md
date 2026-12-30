# Research Supplement: RFC 7538 HTTP Status Code 308 (Permanent Redirect)

- **Batch**: `21513-b349` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C463`-`C465`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: J. Reschke, _The Hypertext Transfer Protocol Status Code 308 (Permanent Redirect)_, RFC 7538, April 2015 -- https://www.rfc-editor.org/rfc/rfc7538

## 1. Semantics and the Redirect Symmetry Matrix (C463)

Historical HTTP clients routinely rewrote `POST` requests into `GET` when following `301 Moved Permanently` and `302 Found`. RFC 2616 introduced `307 Temporary Redirect` to preserve the HTTP request method and body for temporary redirects, leaving a gap for **permanent** redirects that must not rewrite the method.

RFC 7538 (subsequently incorporated into RFC 9110 Section 15.4.9) closes that gap with **`308 Permanent Redirect`**:

- **`301` vs. `308` (Permanent)**: Both indicate the target resource has been assigned a new permanent URI (`Location` header), and future references should use the new URI. Unlike `301` (where clients historically rewrite `POST` -> `GET`), **`308` strictly forbids changing the request method** (e.g., `POST` stays `POST`, `PUT` stays `PUT`, `DELETE` stays `DELETE`) and preserves the request body.
- **`307` vs. `308` (Method-Preserving)**: Both forbid changing the request method. `307` is temporary (not cacheable by default); `308` is permanent and **heuristically cacheable by default** (unless explicit `Cache-Control` / `Expires` headers forbid caching).
- **`303 See Other`**: Explicitly instructs the client to switch to `GET` (for Post/Redirect/Get workflows), orthogonal to `307`/`308`.

## 2. `Location` Header, Unsafe Methods, and Client Behavior (C464)

- **`Location` Header Field**: A `308` response SHOULD contain a `Location` header giving the preferred new permanent URI. If the client does not follow the redirect automatically, the response payload SHOULD contain a short hypertext note with a link to the new URI (except for `HEAD` responses, which carry no body).
- **Unsafe Method Confirmation**: Because `308` replays the original method and payload, RFC 7538 Section 3 notes that a user agent MUST NOT automatically redirect an unsafe request (`POST`, `PUT`, `DELETE`) without user confirmation or explicit client policy when redirecting across trust boundaries, since conditions under which the request was issued may have changed.
- **Request Body Buffering / `100-continue`**: Clients sending streaming bodies that expect potential `308` responses must either buffer the body for replay or use `Expect: 100-continue` so the server can emit `308` before the client transmits a large non-rewindable payload.
- **Link-Editing Clients**: Automated clients with link-editing capabilities (bookmarks, crawlers, feed readers) SHOULD automatically update stored references from the effective request URI to the `Location` URI upon receiving `308`.

## 3. Caching, Legacy Interoperability, and Spec-Gen Invariants (C465)

- **Default Cacheability**: Like `301`, `308` is defined as **cacheable by default** (i.e., heuristic freshness applies when no `Cache-Control` or `Expires` directives are present).
- **Unknown-Status-Code Fallback**: Per HTTP semantics, a legacy client that does not recognize `308` treats it as the class baseline `300 Multiple Choices` (not automatically rewriting `POST` to `GET`), avoiding silent method-downgrade corruption.
- **HTTP Client & Cache Test Targets**:
  1. Verify an HTTP client following `308` for `POST` / `PUT` / `PATCH` / `DELETE` preserves both the exact method and the exact request payload bytes.
  2. Verify `308` without `Cache-Control` is eligible for heuristic caching, whereas `307` without `Cache-Control` is not.
  3. Verify `308` without a `Location` header does not loop or crash the redirect handler (returns the `308` response directly to caller).
  4. Verify `HEAD` requests receiving `308` preserve `HEAD` and expect zero response body bytes.
- **Primary Source**: J. Reschke, _The Hypertext Transfer Protocol Status Code 308 (Permanent Redirect)_, RFC 7538, April 2015 -- https://www.rfc-editor.org/rfc/rfc7538
