# Track E Supplement (E61-E63): Fetch Metadata Request Headers (Sec-Fetch-*) & Server-Side Resource Isolation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Security, Browser Sandboxing & Frontend Architecture) -- `E61`, `E62`, `E63`
- **Created**: 2026-12-12T06:45:30Z

## 1. Scope & Motivation

Web applications are open to cross-origin requests by default, exposing endpoints
to Cross-Site Request Forgery (CSRF), Cross-Site Script Inclusion (XSSI), and
cross-origin information leaks (XS-Leaks). Fetch Metadata request headers
(`Sec-Fetch-*`) are browser-enforced forbidden headers (cannot be forged or
modified by page JavaScript) sent to potentially trustworthy (`https://` or
`localhost`) origins so servers can enforce a stateless resource isolation policy
before executing application logic.

## 2. The Four Fetch Metadata Headers (`E61`)

| Header               | Valid Values / Semantics                                                                                                         | Primary Security Signal                                                                                                  |
| -------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| **`Sec-Fetch-Site`** | `same-origin`, `same-site`, `cross-site`, `none` (user-originated navigation/bookmark)                                           | Distinguishes first-party calls from cross-site attackers                                                                |
| **`Sec-Fetch-Mode`** | `cors`, `navigate`, `no-cors`, `same-origin`, `websocket`                                                                        | Separates top-level navigations from `no-cors` subresource loads (`<img>`, `<script>`)                                   |
| **`Sec-Fetch-Dest`** | `document`, `empty` (`fetch`/`XHR`/`EventSource`), `image`, `script`, `iframe`, `object`, `embed`, `worker`, `webidentity`, etc. | Verifies how the browser intends to consume the response                                                                 |
| **`Sec-Fetch-User`** | `?1` (present only on user-activated navigations; omitted otherwise)                                                             | Distinguishes user clicks from script-initiated navigations (note: limited browser baseline compared to the other three) |

Primary references:

- MDN Web Docs -- Fetch Metadata Guide: https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Fetch_metadata
- MDN Web Docs -- `Sec-Fetch-Site`: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Sec-Fetch-Site
- MDN Web Docs -- `Sec-Fetch-Mode`: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Sec-Fetch-Mode
- MDN Web Docs -- `Sec-Fetch-Dest`: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Sec-Fetch-Dest
- web.dev -- Protect Your Resources with Fetch Metadata: https://web.dev/articles/fetch-metadata

## 3. Canonical Resource Isolation Policy (`E62`)

A stateless server middleware can reject unexpected cross-site requests with
`403 Forbidden` using four ordered checks:

1. **Allow non-browser / older clients lacking `Sec-Fetch-Site`** (or enforce
   CSRF tokens as fallback).
2. **Allow `Sec-Fetch-Site` in `{same-origin, same-site, none}`** (tighten to
   `same-origin` + `none` if untrusted subdomains share the registrable domain).
3. **Allow simple top-level GET navigations**: `Sec-Fetch-Mode: navigate` with
   `GET` and `Sec-Fetch-Dest` not in `{object, embed}`.
4. **Allow explicitly public cross-origin endpoints** (e.g., public APIs, OAuth
   callbacks, webhooks) via an explicit route allowlist; reject everything else
   with `403`.

## 4. Web Security Guidelines for ID (`E63`)

1. **Enforce Fetch Metadata Middleware as Defense-in-Depth**: Pair `Sec-Fetch-Site`
   / `Sec-Fetch-Mode` rejection with `SameSite` cookies and CSRF tokens so API
   routes reject cross-site `no-cors` and form-post probes before touching state.
2. **Include `Vary: Sec-Fetch-Site` (or Relevant `Sec-Fetch-*`) on Shared Caches**:
   When a route returns `403` for `cross-site` and `200` for `same-origin`, add
   `Vary` so CDNs never cache a `403` for legitimate users or vice versa.
3. **Do Not Depend Solely on `Sec-Fetch-User`**: Treat `Sec-Fetch-Site`,
   `Sec-Fetch-Mode`, and `Sec-Fetch-Dest` (Baseline since March 2023) as the
   portable core, using `Sec-Fetch-User` only as an optional signal.
   | Header | Valid Values / Semantics | Primary Security Signal |
   | --- | --- | --- |
   | **`Sec-Fetch-Site`** | `same-origin`, `same-site`, `cross-site`, `none` (user-originated navigation/bookmark) | Distinguishes first-party calls from cross-site attackers |
   | **`Sec-Fetch-Mode`** | `cors`, `navigate`, `no-cors`, `same-origin`, `websocket` | Separates top-level navigations from `no-cors` subresource loads (`<img>`, `<script>`) |
   | **`Sec-Fetch-Dest`** | `document`, `empty` (`fetch`/`XHR`/`EventSource`), `image`, `script`, `iframe`, `object`, `embed`, `worker`, `webidentity`, etc. | Verifies how the browser intends to consume the response |
   | **`Sec-Fetch-User`** | `?1` (present only on user-activated navigations; omitted otherwise) | Distinguishes user clicks from script-initiated navigations (note: limited browser baseline compared to the other three) |
