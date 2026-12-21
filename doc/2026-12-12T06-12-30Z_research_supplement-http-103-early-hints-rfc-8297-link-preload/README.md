# Track C Supplement (C61-C63): HTTP 103 Early Hints (RFC 8297), Link Preload/Preconnect & Edge Streaming

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Web Protocols, APIs, Caching & HTTP Semantics) -- `C61`, `C62`, `C63`
- **Created**: 2026-12-12T06:12:30Z

## 1. Scope & Motivation

When an origin server spends 100-500 ms querying databases or rendering dynamic
HTML before sending `200 OK`, the browser sits idle unable to discover critical
stylesheets, fonts, or API origins. HTTP `103 Early Hints` (RFC 8297) is an
interim `1xx` informational response that ships `Link` headers during server
think-time, superseding HTTP/2 Server Push without breaking browser caches.

## 2. Wire Semantics, `Link` Relations & CORS Connection Splitting (`C61`)

A `103 Early Hints` response has **no body**, is **not cacheable as a final
response**, and carries advisory `Link` headers (URI enclosed in `<...>`):

- **`rel=preload; as=<type>`**: Initiates early fetch of render-critical assets
  (CSS, JS, fonts) while the HTML response is still being generated.
- **`rel=preconnect`**: Warms DNS + TCP + TLS to third-party or CDN origins.
  Because CORS-protected resources (such as fonts) require a separate socket from
  non-CORS resources (such as images), preconnecting to an origin serving both
  requires two `Link` directives: one without `crossorigin` and one with
  `crossorigin`.
- **Content-Security-Policy on `103`**: A `103` response may include a
  `Content-Security-Policy` header so the browser enforces origin restrictions
  during early preloads; the final `200` response remains authoritative.

Primary references:

- MDN Web Docs -- `103 Early Hints`: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/103
- MDN Web Docs -- HTTP `Link` Header: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Link
- Cloudflare Docs -- Early Hints at the Edge: https://developers.cloudflare.com/cache/advanced-configuration/early-hints/

## 3. Protocol, Browser & Intermediary Constraints (`C62`)

- **HTTP/2 & HTTP/3 Only in Practice**: Legacy HTTP/1.1 clients and buffering
  proxies can mishandle `1xx` interim responses; browsers and CDNs restrict Early
  Hints processing to HTTP/2 and HTTP/3.
- **Repeat `Link` Headers on the Final Response**: Because intermediaries may
  drop `103` and clients treat hints as speculative, the final `200` response
  must still include authoritative `<link>` elements or `Link` headers.
- **Edge Caching Behavior**: CDNs such as Cloudflare cache `Link` (`preload` /
  `preconnect`) headers from `200`/`301`/`302` HTML responses keyed by URI path
  (ignoring query strings) and emit `103` before the origin responds.

## 4. Web Performance Guidelines for ID (`C63`)

1. **Target High-Think-Time Dynamic Routes Only**: Emit `103 Early Hints` on
   server-rendered routes with meaningful TTFB (`> 100 ms`); static edge-cached
   HTML already returns in tens of milliseconds and gains little.
2. **Hint Only Stable, High-Confidence Critical Assets**: Limit hints to core
   hashed CSS/JS bundles and primary font origins; speculative misses waste
   bandwidth and contend with the document stream.
3. **Avoid Query-Sensitive Hints When Using CDN Early Hints**: Because edge Early
   Hints caches typically ignore query parameters, ensure hinted asset URLs do
   not depend on query-string variants.
