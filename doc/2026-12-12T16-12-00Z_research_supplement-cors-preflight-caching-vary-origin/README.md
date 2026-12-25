# Track E Supplement (E88-E90): CORS Preflight Caching, Credentials & Origin Reflection Pitfalls

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Application & Browser Security) -- `E88`, `E89`, `E90`
- **Created**: 2026-12-12T16:12:00Z

## 1. Scope & Motivation

Cross-Origin Resource Sharing (CORS) relaxes the browser Same-Origin Policy
for APIs accessed from different origins. Misconfigured CORS headers are among
the most common causes of both broken frontend deployments (missing
`Vary: Origin` cache poisoning, wildcard rejection on credentialed requests)
and severe data-exfiltration vulnerabilities (blind `Origin` reflection or
trusting `Access-Control-Allow-Origin: null`).

## 2. Credentialed Requests & Wildcard Restrictions (`E88`)

| CORS Header                                  | Strict Browser Rule                                                                                                                                                        | Common Misconfiguration                                                                                            |
| -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| **`Access-Control-Allow-Credentials: true`** | Exact lowercase `"true"` is the only valid directive; omit header entirely if credentials are not allowed                                                                  | Emitting `false` or assuming cookies/TLS client certs work without `true`                                          |
| **`Access-Control-Allow-Origin`**            | MUST echo a **single explicit origin** (never `*`) whenever credentials are included (`fetch(..., { credentials: "include" })` or `XMLHttpRequest.withCredentials = true`) | Returning `*` with `Allow-Credentials: true` causes the browser to fail the request with a network error           |
| **Preflight (`OPTIONS`) Credentials**        | Browser **never** sends cookies or `Authorization` headers on the preflight `OPTIONS` request itself                                                                       | Requiring authentication middleware on `OPTIONS` preflight endpoints breaks all cross-origin credentialed requests |
| **`Access-Control-Allow-Origin: null`**      | Non-hierarchical schemes (`data:`, `file:`) and sandboxed iframes serialize their origin as `"null"`                                                                       | Allowing `null` lets **any** attacker origin spawn a sandboxed iframe and read credentialed responses              |

## 3. Preflight Caching (`Access-Control-Max-Age`) & `Vary: Origin` (`E89`)

- **Browser Caps on `Access-Control-Max-Age`**: The default preflight cache
  duration is **5 seconds**. Setting `Access-Control-Max-Age: 7200` eliminates
  redundant `OPTIONS` round-trips, but browsers enforce internal ceilings:
  **Chromium** (v76+) caps at **2 hours (7200s)** (10 minutes / 600s prior to
  v76), and **Firefox** caps at **24 hours (86400s)**.
- **Mandatory `Vary: Origin` for Dynamic Origin Allowlists**: Whenever a server
  dynamically selects `Access-Control-Allow-Origin` from an allowlist based on
  the incoming `Origin` header (rather than a static `*`), the response **MUST**
  include `Vary: Origin`. Without `Vary: Origin`, CDNs and browser caches serve
  a cached response stamped with Origin A's `Access-Control-Allow-Origin` to
  Origin B, causing spurious CORS errors.

## 4. Security & Deployment Checklist (`E90`)

- **Strict Exact-Match Allowlist**: Compare the incoming `Origin` header
  against an exact set of allowed `(scheme, host, port)` tuples -- never use
  unanchored substring or suffix checks (`origin.endsWith("example.com")`
  matches `https://evil-example.com`) and never reflect arbitrary `Origin`
  values alongside `Access-Control-Allow-Credentials: true`.
- **Remember CORS Is Not CSRF Protection**: Simple requests (`GET`, `POST` with
  form content types) execute on the server _without_ a preflight and only
  block response reading; pair CORS with `SameSite` cookies, Fetch Metadata, or
  anti-CSRF tokens for state-changing endpoints.

## 5. Primary References

- MDN Web Docs -- Cross-Origin Resource Sharing (CORS):
  https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS
- MDN Web Docs -- `Access-Control-Allow-Origin` (`null` hazard & `Vary: Origin`):
  https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Access-Control-Allow-Origin
- MDN Web Docs -- `Access-Control-Allow-Credentials` & `Access-Control-Max-Age`:
  https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Access-Control-Allow-Credentials
  https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Access-Control-Max-Age
  | CORS Header | Strict Browser Rule | Common Misconfiguration |
  | --- | --- | --- |
  | **`Access-Control-Allow-Credentials: true`** | Exact lowercase `"true"` is the only valid directive; omit header entirely if credentials are not allowed | Emitting `false` or assuming cookies/TLS client certs work without `true` |
  | **`Access-Control-Allow-Origin`** | MUST echo a **single explicit origin** (never `*`) whenever credentials are included (`fetch(..., { credentials: "include" })` or `XMLHttpRequest.withCredentials = true`) | Returning `*` with `Allow-Credentials: true` causes the browser to fail the request with a network error |
  | **Preflight (`OPTIONS`) Credentials** | Browser **never** sends cookies or `Authorization` headers on the preflight `OPTIONS` request itself | Requiring authentication middleware on `OPTIONS` preflight endpoints breaks all cross-origin credentialed requests |
  | **`Access-Control-Allow-Origin: null`** | Non-hierarchical schemes (`data:`, `file:`) and sandboxed iframes serialize their origin as `"null"` | Allowing `null` lets **any** attacker origin spawn a sandboxed iframe and read credentialed responses |
  form content types) execute on the server _without_ a preflight and only
