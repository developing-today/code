# Research Supplement: RFC 9205 (BCP 56) -- Building Protocols with HTTP

- **Batch**: `21513-b233` | **Track**: `E` (`E307`-`E309`)
- **Primary Sources**:
  - [RFC 9205: Building Protocols with HTTP](https://www.rfc-editor.org/info/rfc9205/)
  - [BCP 56 Subseries Index](https://www.rfc-editor.org/info/bcp56/)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. E307 -- Designing Application Protocols over HTTP

RFC 9205 (BCP 56, obsoleting RFC 3205) codifies IETF best practices for building application protocols and HTTP APIs on top of HTTP without breaking Web coexistence, intermediaries, or standard client libraries.

- **Core Protocol Building Blocks**: Specifications should define server-side behavior primarily through:
  1. **Media types** (RFC 6838, often structured-syntax suffixes such as `application/things+json`).
  2. **HTTP header fields** (preferring Structured Fields for new headers).
  3. **Resource behaviors and link relations** (Web Linking / `Link` headers and RFC 6570 URI Templates) rather than hardcoding fixed URL path hierarchies owned by the origin server.
- **Standard Methods First**: Reuse standard HTTP methods (`GET` for safe retrieval, `POST`/`PUT` for creation or update, `POST` for data processing, `DELETE` for deletion) and standard status codes instead of minting custom methods or tunneling all errors inside `200 OK`.
- **Avoiding Protocol Dead Ends**: Defining new URI schemes, dedicated ports, or non-standard HTTP methods prevents unmodified Web browsers, HTTP client libraries, caches, and proxies from working out of the box and risks forking HTTP stacks away from upstream security patches.

## 2. E308 -- Statelessness, Redirects, and Intermediary Compatibility

- **Connection Independence**: Applications **MUST NOT** assume any semantic relationship between separate requests arriving on the same underlying TCP/QUIC transport connection. HTTP is stateless across connections, and intermediaries (reverse proxies, CDNs, connection coalescing in HTTP/2 and HTTP/3) freely multiplex or split client requests across connections.
- **Redirect Header Handling**: Specifications that introduce custom request headers should explicitly state whether those headers need modification or removal across HTTP redirects -- while recognizing that generic clients (such as browsers) will not enforce application-specific redirect rules.
- **Specification Examples**: Protocol documents should show complete request and response messages including full header sections (typically in HTTP/1.1 wire notation) so media types, `Host`, `Accept`, and status lines are unambiguous.

## 3. E309 -- URI Ownership and Spec-Gen API Invariants

- **Server URI Space Ownership**: Protocol specifications should avoid mandating fixed paths (outside `/.well-known/` where discovery is strictly required), instead letting servers advertise entrypoints via link relations or URI Templates so multiple applications can coexist on one origin.
- **Caching and Content Negotiation**: Reusing HTTP's native caching headers (`Cache-Control`, `ETag`, `Vary`) and content negotiation (`Accept` / `Content-Type`) enables transparent scalability across shared caches without custom caching layers.
- **Spec-Gen Invariants**: Any HTTP API specification linter or code generator aligned with BCP 56 MUST verify: (1) standard `http`/`https` URI schemes and standard HTTP methods unless explicitly justified, (2) zero connection-bound session state assumptions, (3) registered or structured media types on request/response payloads, and (4) explicit redirect and cacheability semantics for custom headers.
