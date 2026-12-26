# Track E Supplement (E91-E93): Clickjacking Defense, CSP frame-ancestors & X-Frame-Options

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Application & Browser Security) -- `E91`, `E92`, `E93`
- **Created**: 2026-12-12T17:04:00Z

## 1. Scope & Motivation

Clickjacking (UI redressing, CWE-1021) embeds a target application inside an
invisible or disguised `<iframe>`, `<frame>`, `<object>`, or `<embed>` so a
user's clicks execute unintended state-changing actions. Legacy JavaScript
"framekiller" scripts can be bypassed via sandboxed iframes, making HTTP
framing headers -- specifically CSP `frame-ancestors` and `X-Frame-Options` --
the authoritative defense.

## 2. CSP `frame-ancestors` vs `X-Frame-Options` (RFC 7034) (`E91`)

| Mechanism                                      | Supported Policies                                                                           | Precedence & Limitations                                                                                                                                              |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`Content-Security-Policy: frame-ancestors`** | `'none'`, `'self'`, or multiple `<host-source>` / `<scheme-source>` allowlist entries        | **Obsoletes `X-Frame-Options`**: modern browsers ignore `X-Frame-Options` whenever `frame-ancestors` is present; validates **every** ancestor in a nested frame chain |
| **`X-Frame-Options` (RFC 7034)**               | `DENY`, `SAMEORIGIN` (legacy `ALLOW-FROM` is obsolete and non-interoperable across browsers) | Informational RFC; cannot express multi-origin allowlists; useful only as a legacy fallback (e.g., Internet Explorer) alongside `frame-ancestors`                     |

- **Inbound vs Outbound Confusion**: `frame-ancestors` controls _who may embed
  this document_, whereas `frame-src` controls _which URLs this document may
  embed in its own iframes_.

## 3. Critical `frame-ancestors` Enforcement Pitfalls (`E92`)

- **No Fallback to `default-src`**: Setting
  `Content-Security-Policy: default-src 'none'` does **not** block framing!
  `frame-ancestors` is a navigation directive and does not inherit from
  `default-src`; it must be declared explicitly.
- **Ignored in `<meta>` Tags**: Unlike fetch directives, `frame-ancestors` is
  strictly ignored when delivered via `<meta http-equiv="Content-Security-Policy">`
  and **must** be sent as an HTTP response header.
- **Full Ancestor-Chain Check**: For nested iframes (`A -> B -> C`), every
  ancestor (`A` and `B`) must match `C`'s `frame-ancestors` allowlist; if any
  intermediate or top-level ancestor fails to match, the browser cancels the
  load.

## 4. Deployment Recommendations (`E93`)

- **Default Non-Embeddable Pages**: Emit both
  `Content-Security-Policy: frame-ancestors 'none'` and
  `X-Frame-Options: DENY` on all authenticated application routes, login pages,
  and OAuth consent screens.
- **Controlled Partner Embedding**: If specific partner origins must embed a
  widget, list the minimal exact origins in `frame-ancestors 'self' https://partner.example`
  and omit `X-Frame-Options: ALLOW-FROM` (or omit `X-Frame-Options` on that
  route if legacy IE support is not required).

## 5. Primary References

- MDN Web Docs -- `Content-Security-Policy: frame-ancestors`:
  https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy/frame-ancestors
- OWASP Cheat Sheet Series -- Content Security Policy (Preventing Framing Attacks):
  https://cheatsheetseries.owasp.org/cheatsheets/Content_Security_Policy_Cheat_Sheet.html
- W3C Secure Web Application Guidelines (SWAG) -- Section 1.8 Framing Restrictions:
  https://www.w3.org/community/reports/swag/CG-FINAL-secure-webapp-guidelines-20261005/
  | Mechanism | Supported Policies | Precedence & Limitations |
  | --- | --- | --- |
  | **`Content-Security-Policy: frame-ancestors`** | `'none'`, `'self'`, or multiple `<host-source>` / `<scheme-source>` allowlist entries | **Obsoletes `X-Frame-Options`**: modern browsers ignore `X-Frame-Options` whenever `frame-ancestors` is present; validates **every** ancestor in a nested frame chain |
  | **`X-Frame-Options` (RFC 7034)** | `DENY`, `SAMEORIGIN` (legacy `ALLOW-FROM` is obsolete and non-interoperable across browsers) | Informational RFC; cannot express multi-origin allowlists; useful only as a legacy fallback (e.g., Internet Explorer) alongside `frame-ancestors` |
- **Inbound vs Outbound Confusion**: `frame-ancestors` controls _who may embed
  this document_, whereas `frame-src` controls _which URLs this document may
  embed in its own iframes_.
