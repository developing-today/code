# Research Supplement: RFC 8164 -- Opportunistic Security for HTTP/2

- **Batch**: `21513-b358` (`code-producer-seat`)
- **Track / Cells**: Track C (`C475`-`C477`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Nottingham and M. Thomson, _Opportunistic Security for HTTP/2_, RFC 8164 -- https://www.rfc-editor.org/rfc/rfc8164

## 1. Mechanism: `http://` URIs Over TLS via `Alt-Svc` (C475)

RFC 8164 defines how an HTTP/2 client can transparently encrypt **`http://`** (plaintext scheme) requests over TLS using HTTP Alternative Services (RFC 7838, `Alt-Svc`) to defend against passive pervasive monitoring without changing the resource's URI scheme or security origin:

- **Discovery**: An origin serving `http://example.com` advertises a TLS-capable HTTP/2 alternative service via `Alt-Svc: h2=":443"` (or another host/port).
- **Request Semantics**: When using the TLS alternative service for an `http://` resource, the client sends `:scheme: http` (NOT `https`) in HTTP/2 headers and sets `Alt-Used` per RFC 7838, preserving the `http://` origin for cookies, CORS, and DOM security boundaries.
- **Opt-In Verification (`/.well-known/http-opportunistic`)**:
  - To prevent an unauthenticated or misconfigured TLS server from silently capturing `http://` traffic (or serving mixed/wrong-origin content), RFC 8164 Section 2.3 requires **either** valid PKIX certificate authentication for the origin **or** fetching the JSON document `https://<origin>/.well-known/http-opportunistic` (listing authorized origins as a JSON array of `"http://host[:port]"` strings) over the alternative service connection.

## 2. Security Boundaries and Downgrade / UI Rules (C476)

- **No Upgraded Security Indicators**: Because opportunistic security for `http://` is bootstrapped from an unauthenticated `Alt-Svc` header and does not guarantee active-attacker resistance, user agents MUST NOT display `https://` lock icons or grant Secure Context (`isSecureContext`) privileges to opportunistically encrypted `http://` pages.
- **No Unauthenticated Certificate Bypass on `https://`**: Opportunistic TLS relaxation (accepting unauthenticated TLS when backed by `/.well-known/http-opportunistic` or bypassing strict PKIX where allowed) applies strictly to `http://` origins and MUST NEVER weaken certificate validation for `https://` requests.
- **Mixed-Scheme Isolation**: Clients MUST NOT coalesce `http://` requests onto an existing `https://` TLS connection unless the server explicitly opted in via `Alt-Svc` and valid origin verification, preventing cross-scheme request misrouting.

## 3. Spec-Gen Invariants and Test Targets (C477)

- **`.well-known/http-opportunistic` Format**: Must be served with `Content-Type: application/json`, HTTP `200 OK`, and contain a JSON array of origin strings (`["http://example.com"]`); invalid JSON or missing origin MUST disable opportunistic use for that origin.
- **HTTP/2 & TLS Client Test Targets**:
  1. Verify an `http://` request sent over an `Alt-Svc: h2=":443"` connection transmits `:scheme: http` (never `:scheme: https`).
  2. Verify opportunistic security is rejected if the `/.well-known/http-opportunistic` JSON array does not contain the exact target `http://` origin (scheme + host + port).
  3. Verify `https://` requests never bypass full PKIX hostname/chain validation even when the same host advertises opportunistic HTTP/2.
  4. Verify browser/client security context treats opportunistically encrypted `http://` responses as non-secure (`isSecureContext == false`).
- **Primary Source**: M. Nottingham and M. Thomson, *Opportunistic Security for HTTP/2*, RFC 8164 -- https://www.rfc-editor.org/rfc/rfc8164
