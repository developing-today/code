# Track E Supplement (E76-E78): HTTP Cookie Prefixes (__Host-, __Secure-, __Host-Http-) & Session Hardening

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Platform Security, Browser Isolation & HTTP Headers) -- `E76`, `E77`, `E78`
- **Created**: 2026-12-12T12:00:00Z

## 1. Scope & Motivation

Standard HTTP cookies do not respect the Same-Origin Policy cleanly: an
insecure HTTP response or a compromised sibling subdomain (`blog.example.com`)
can set a `Domain=example.com` cookie that shadows or overwrites a session or
CSRF cookie on `app.example.com` ("cookie tossing"). Cookie name prefixes
(`__Secure-`, `__Host-`, and `__Host-Http-`) move structural validation into
the browser itself so servers receive strong guarantees about how a cookie was
originated.

## 2. Prefix Requirements & Core Attributes (`E76`)

| Prefix / Attribute          | Browser-Enforced Requirements                                                              | Security Guarantee                                                                                           |
| --------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------ |
| **`__Secure-`**             | Must include `Secure` attribute and be set by an HTTPS origin                              | Prevents plain HTTP network attackers from overwriting the cookie                                            |
| **`__Host-`**               | Must include `Secure`, be set over HTTPS, have **no `Domain` attribute**, and set `Path=/` | Locks the cookie strictly to the exact host; blocks subdomain cookie tossing                                 |
| **`__Host-Http-`**          | All `__Host-` rules plus mandatory `HttpOnly` attribute                                    | Proves the cookie was set via `Set-Cookie` (not `document.cookie`), closely approximating an origin boundary |
| **`HttpOnly`**              | Blocks `document.cookie` JavaScript access                                                 | Limits session-identifier theft during XSS                                                                   |
| **`Max-Age` vs. `Expires`** | Relative seconds (`Max-Age`) vs. absolute client-clock timestamp (`Expires`)               | `Max-Age` takes precedence when both are set and avoids client clock-skew bugs                               |

Primary references:

- MDN Web Docs -- `Set-Cookie` HTTP Header: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Set-Cookie
- MDN Web Docs -- Using HTTP Cookies (Cookie Prefixes `__Secure-`, `__Host-`, `__Host-Http-`): https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Cookies
- MDN Web Docs -- Secure Cookie Configuration Guide: https://developer.mozilla.org/en-US/docs/Web/Security/Practical_implementation_guides/Cookies

## 3. Common Deployment Pitfalls (`E77`)

- **Accidentally Adding `Domain=` to a `__Host-` Cookie**: Browsers silently
  reject `Set-Cookie: __Host-sid=...; Domain=app.example.com; Path=/; Secure`
  even when `Domain` matches the current host; omit `Domain` completely.
- **Scoped `Path=/api` Breaking `__Host-`**: `__Host-` requires `Path=/`
  literally; using a narrower path causes silent rejection and broken logins.
- **Localhost Dev Mismatches**: `__Host-` and `__Secure-` require a secure
  context (HTTPS or `localhost` in modern browsers); HTTP LAN dev URLs
  (`http://192.168.x.x`) will reject prefixed cookies unless TLS is enabled.

## 4. Cookie Hardening Guidelines for ID (`E78`)

1. **Prefix All Host-Scoped Session & CSRF Cookies With `__Host-`**: Emit
   `__Host-session=...; Path=/; Secure; HttpOnly; SameSite=Lax` (omitting
   `Domain`) for every single-host web application.
2. **Use `__Secure-` Only When Cross-Subdomain Sharing Is Explicitly Required**:
   Never set a broad `Domain=` attribute unless sibling subdomains genuinely
   share the same trust boundary.
3. **Prefer Short `Max-Age` Lifetimes Over `Expires`**: Bound session cookie
   validity with relative `Max-Age` so skewed client clocks never extend or
   prematurely drop sessions.
   | Prefix / Attribute | Browser-Enforced Requirements | Security Guarantee |
   | --- | --- | --- |
   | **`__Secure-`** | Must include `Secure` attribute and be set by an HTTPS origin | Prevents plain HTTP network attackers from overwriting the cookie |
   | **`__Host-`** | Must include `Secure`, be set over HTTPS, have **no `Domain` attribute**, and set `Path=/` | Locks the cookie strictly to the exact host; blocks subdomain cookie tossing |
   | **`__Host-Http-`** | All `__Host-` rules plus mandatory `HttpOnly` attribute | Proves the cookie was set via `Set-Cookie` (not `document.cookie`), closely approximating an origin boundary |
   | **`HttpOnly`** | Blocks `document.cookie` JavaScript access | Limits session-identifier theft during XSS |
   | **`Max-Age` vs. `Expires`** | Relative seconds (`Max-Age`) vs. absolute client-clock timestamp (`Expires`) | `Max-Age` takes precedence when both are set and avoids client clock-skew bugs |
