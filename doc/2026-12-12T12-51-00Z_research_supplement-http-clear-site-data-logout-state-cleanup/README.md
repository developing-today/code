# Track E Supplement (E79-E81): HTTP Clear-Site-Data Header -- Logout State Cleanup & Subdomain Scope

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Platform Security, Browser Isolation & HTTP Headers) -- `E79`, `E80`, `E81`
- **Created**: 2026-12-12T12:51:00Z

## 1. Scope & Motivation

Server-side session revocation alone leaves sensitive client-side artifacts
behind in the browser: cached authenticated pages, `localStorage` tokens,
`IndexedDB` offline records, Service Worker caches, and speculation-rule
prefetches. The HTTP `Clear-Site-Data` response header gives servers a
standardized instruction to purge specific classes of browser-stored state on
logout, account switch, or security incident recovery.

## 2. Directives, Quoted Syntax & Scope (`E79`)

| Directive (Must Be Quoted)                 | Browser Action                                                                                                            | Scope & Caveat                                                                                                               |
| ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| **`"cache"`**                              | Removes locally cached HTTP responses for the response origin                                                             | Affects the browser's private HTTP cache only; does **not** purge shared/CDN caches                                          |
| **`"cookies"`**                            | Removes all cookies and HTTP auth credentials                                                                             | Affects the **entire registrable domain**, including sibling subdomains (e.g., `app.example.com` clears `stage.example.com`) |
| **`"storage"`**                            | Clears `localStorage`, `sessionStorage`, `IndexedDB`, FileSystem API data, and unregisters Service Workers for the origin | Origin-scoped; stops background Service Workers from serving stale cached views                                              |
| **`"executionContexts"`**                  | Reloads all open browsing contexts (tabs/iframes) for the origin                                                          | Prevents stale in-memory SPA state from persisting in background tabs after sign-out                                         |
| **`"prefetchCache"` / `"prerenderCache"`** | Clears Speculation Rules prefetches / prerenders scoped to the referrer origin                                            | Must send both directives when clearing both prefetch and prerender speculations                                             |
| **`"*"`**                                  | Clears all supported data types (including future additions)                                                              | Broadest wipe; includes `"cookies"` registrable-domain side effect                                                           |

Syntax rule:

- Every directive **must** conform to HTTP quoted-string syntax
  (`Clear-Site-Data: "cache", "cookies", "storage"`). Unquoted directives such
  as `Clear-Site-Data: cache` are invalid and ignored by browsers.

Primary references:

- MDN Web Docs -- `Clear-Site-Data` HTTP Header: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Clear-Site-Data
- MDN Web Docs -- Using HTTP Cookies (`Clear-Site-Data: "cookies"` registrable-domain scope): https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Cookies
- MDN Web Docs -- `Cache-Control` Header (note on `Clear-Site-Data` vs shared caches): https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Cache-Control

## 3. Common Deployment Pitfalls (`E80`)

- **Unquoted Directives Silently Ignored**: Emitting `Clear-Site-Data: cookies`
  instead of `Clear-Site-Data: "cookies"` fails header parsing and leaves
  session cookies intact.
- **Unexpected Cross-Subdomain Logout via `"cookies"`**: Because `"cookies"`
  wipes the entire registrable domain (eTLD+1), emitting `"cookies"` or `"*"`
  from `staging.example.com/logout` also signs the user out of
  `prod.example.com` and every other subdomain.
- **Relying on `Clear-Site-Data` Instead of Server-Side Revocation**: A
  compromised client or interrupted network response can skip the header;
  server-side session/token invalidation remains mandatory.

## 4. Logout & Client Cleanup Guidelines for ID (`E81`)

1. **Emit Quoted `Clear-Site-Data` on Logout Confirmation Responses**: Send
   `Clear-Site-Data: "cache", "cookies", "storage"` (adding `"executionContexts"`
   for multi-tab SPAs) on HTTPS `POST /logout` responses after server-side
   session revocation.
2. **Isolate Multi-App Subdomains Before Using `"cookies"` or `"*"`**: If
   independent applications share an eTLD+1, omit `"cookies"` and expire only
   that host's `__Host-` cookies via explicit `Set-Cookie: ...; Max-Age=0`.
3. **Pair With `Cache-Control: no-store` on Authenticated Endpoints**: Treat
   `Clear-Site-Data` as defense-in-depth cleanup, not a substitute for
   preventing sensitive responses from entering caches in the first place.
   | Directive (Must Be Quoted) | Browser Action | Scope & Caveat |
   | --- | --- | --- |
   | **`"cache"`** | Removes locally cached HTTP responses for the response origin | Affects the browser's private HTTP cache only; does **not** purge shared/CDN caches |
   | **`"cookies"`** | Removes all cookies and HTTP auth credentials | Affects the **entire registrable domain**, including sibling subdomains (e.g., `app.example.com` clears `stage.example.com`) |
   | **`"storage"`** | Clears `localStorage`, `sessionStorage`, `IndexedDB`, FileSystem API data, and unregisters Service Workers for the origin | Origin-scoped; stops background Service Workers from serving stale cached views |
   | **`"executionContexts"`** | Reloads all open browsing contexts (tabs/iframes) for the origin | Prevents stale in-memory SPA state from persisting in background tabs after sign-out |
   | **`"prefetchCache"` / `"prerenderCache"`** | Clears Speculation Rules prefetches / prerenders scoped to the referrer origin | Must send both directives when clearing both prefetch and prerender speculations |
   | **`"*"`** | Clears all supported data types (including future additions) | Broadest wipe; includes `"cookies"` registrable-domain side effect |
