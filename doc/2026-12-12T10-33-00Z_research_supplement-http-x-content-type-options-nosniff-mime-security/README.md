# Track E Supplement (E73-E75): HTTP X-Content-Type-Options: nosniff -- MIME-Sniffing Defense & Deployment Pitfalls

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Platform Security, Browser Isolation & HTTP Headers) -- `E73`, `E74`, `E75`
- **Created**: 2026-12-12T10:33:00Z

## 1. Scope & Motivation

When a server omits `Content-Type` or serves user-uploaded files with a generic
media type such as `text/plain` or `application/octet-stream`, browsers may
perform MIME sniffing to guess the payload format. Attackers exploit this via
MIME confusion (polyglot files that look like HTML, JavaScript, or CSS) to
trigger cross-site scripting (XSS) or unauthorized asset execution. Sending
`X-Content-Type-Options: nosniff` forces browsers to trust the declared
`Content-Type` strictly.

## 2. Specification & Enforcement Scope (`E73`)

| Aspect                    | Behavior Under `X-Content-Type-Options: nosniff`                                    | Operational Impact                                                        |
| ------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| **Valid Directive**       | Only `nosniff` is valid under WHATWG Fetch                                          | Any typo or alternate token silently disables enforcement                 |
| **`script` Destinations** | Blocks loading if `Content-Type` is not a valid JavaScript MIME type                | Prevents `<script src="...">` from executing `text/plain` or JSON uploads |
| **`style` Destinations**  | Blocks loading if `Content-Type` is not `text/css`                                  | Prevents `<link rel="stylesheet">` from parsing non-CSS endpoints         |
| **Browsing Contexts**     | Prevents browsers from sniffing a missing or non-HTML `Content-Type` as `text/html` | Mitigates stored XSS on user-uploaded text/attachment endpoints           |
| **Image Destinations**    | Intentionally excluded from strict `nosniff` blocking for legacy web compatibility  | Do not rely on `nosniff` alone to validate untrusted image uploads        |

Primary references:

- MDN Web Docs -- `X-Content-Type-Options` HTTP Header: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/X-Content-Type-Options
- MDN Web Docs -- MIME Type Verification Security Guide: https://developer.mozilla.org/en-US/docs/Web/Security/Practical_implementation_guides/MIME_types

## 3. Common Deployment Pitfalls (`E74`)

- **Reverse-Proxy Header Inheritance Drops**: In Nginx, defining any
  `add_header` inside a nested `location` block (such as `Cache-Control` for
  static assets) silently drops parent `server`-level `add_header
X-Content-Type-Options nosniff;` directives unless repeated via a shared
  include.
- **Misconfigured Static Asset MIME Mappings**: Enabling `nosniff` breaks
  legitimate `.js` or `.css` bundles if the origin or object store serves them
  as `application/octet-stream` or `text/plain`; verify MIME mappings before
  rollout.
- **Missing `Content-Type` on API Error Responses**: JSON APIs and raw file
  downloads must always emit an explicit `Content-Type` (e.g.,
  `application/json` or `application/octet-stream` with
  `Content-Disposition: attachment`) alongside `nosniff`.

## 4. MIME Hardening Guidelines for ID (`E75`)

1. **Emit `X-Content-Type-Options: nosniff` Globally on Every HTTP Response**:
   Apply it to HTML, JSON APIs, static assets, and error pages alike, and verify
   with automated response-header integration tests across nested routes.
2. **Always Pair `nosniff` with Explicit `Content-Type` Headers**: Never return
   body-bearing responses without a valid `Content-Type`.
3. **Serve Untrusted User Uploads From an Isolated Origin with
   `Content-Disposition: attachment`**: Combine origin isolation, explicit
   `Content-Type`, and `nosniff` for defense in depth.
   | Aspect | Behavior Under `X-Content-Type-Options: nosniff` | Operational Impact |
   | --- | --- | --- |
   | **Valid Directive** | Only `nosniff` is valid under WHATWG Fetch | Any typo or alternate token silently disables enforcement |
   | **`script` Destinations** | Blocks loading if `Content-Type` is not a valid JavaScript MIME type | Prevents `<script src="...">` from executing `text/plain` or JSON uploads |
   | **`style` Destinations** | Blocks loading if `Content-Type` is not `text/css` | Prevents `<link rel="stylesheet">` from parsing non-CSS endpoints |
   | **Browsing Contexts** | Prevents browsers from sniffing a missing or non-HTML `Content-Type` as `text/html` | Mitigates stored XSS on user-uploaded text/attachment endpoints |
   | **Image Destinations** | Intentionally excluded from strict `nosniff` blocking for legacy web compatibility | Do not rely on `nosniff` alone to validate untrusted image uploads |
   X-Content-Type-Options nosniff;` directives unless repeated via a shared
