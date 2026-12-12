# Feature: `http.request` v2 request contract (#21545)

## 2026-12-09T21:30:00Z Intent

`http.fetch` (#1062) is GET-only, sends no headers and no body, and shows no
response headers. Programs that talk to real APIs need a method, a few request
headers, a body, and response headers such as `ETag`, `Link` and `Retry-After`.
Issue #21545 asks for an `http.request` capability that adds these and runs on an
async client, while keeping `http.fetch`'s network rules: the exact
`host[:port]` operator allowlist, no credentials in the URL, every redirect hop
re-checked, and no proxy.

## 2026-12-09T21:30:00Z Plan

1. **Slice 1 (this change):** the pure request contract in
   `id-caps/src/http_request.rs`.
   - `HttpMethod` allows GET, POST, PUT, PATCH and DELETE. GET carries no body.
   - `validate_http_request` checks the program's arguments. A request header
     must be in `SAFE_REQUEST_HEADERS`. Header values may not contain CR, LF or
     other control bytes. Two spellings of one header are refused. The body is at
     most 256 KiB. The URL goes through `validate_http_fetch_url`.
   - `HostHeaderBinding` lets an operator bind a host secret, by name, to a
     header on one allowlist entry. `bindings_for` matches the bindings again for
     every hop, so a credential never follows a redirect to another host or port.
     A program can never set a credential header itself.
   - `filter_response_headers` keeps only `SAFE_RESPONSE_HEADERS`, drops
     `Set-Cookie`, joins repeated headers, and drops any value too long to show
     whole.
2. **Slice 2:** the catalog entry, ceiling class (`net.out`, outside the default
   ceiling) and arguments schema in `world_caps/catalog.rs`.
3. **Slice 3:** the async executor in `id-worlds`. It uses a shared async
   `reqwest` client with redirects off and no proxy, follows redirects by hand
   with the same per-hop checks as `http.fetch`, resolves bound secrets on the
   host, and bounds the response body. It runs on the actor's runtime and does not
   spawn a thread per request.
4. **Slice 4:** the operator config for bindings and the secret lookup, plus a
   guide section and an end-to-end test against a local server.

The stable refusal reasons are `malformed_args`, `malformed_url`,
`method_not_allowed`, `too_many_headers`, `duplicate_header`,
`header_not_allowed`, `header_value_invalid`, `body_not_allowed`,
`body_too_large`, and (for slice 4) `secret_unavailable`.

## 2026-12-09T23-40-00Z Progress: slice 2, catalog entry

`http.request` is now in the provider catalog: a `Request` provider,
`Join` scope, off by default (`DefaultCeiling::Excluded`), class
`net.out`, purity `ExternalIo`, source `External`. Its argument
schema is `url` (required string), `method` (string), `headers`
(object) and `body` (string). It is listed in the actor's
`STAGED_NO_EXECUTOR` set until slice 3 lands the async executor, so
a program that names it gets the staged refusal, not a silent drop.

The global request args cap (`MAX_ARGS_BYTES`, 8 KiB) applies before
this provider's own checks, so the 256 KiB body cap from slice 1 could
never be reached. `MAX_HTTP_REQUEST_BODY_BYTES` is now
`MAX_ARGS_BYTES / 2` (4 KiB), leaving room for the URL and headers.
A larger body needs a blob reference, a later slice. The response cap
matches `http.fetch` (32 KiB) until the executor can stream.

## 2026-12-10 Progress: slice 3, async executor

The actor now executes `http.request` on its async request path with a
shared reqwest client configured with redirects disabled and proxies off.
The executor manually follows the existing redirect limit, validates each
target against the exact operator host-and-port allowlist before connecting,
and reads the response in bounded chunks. It returns the final URL, status,
filtered response headers, and bounded body. Tests use a local HTTP server as
the wire oracle and verify request method, headers, body, response filtering,
and denial of a redirect to a non-allowlisted port.

Operator credential bindings and their secret lookup remain in slice 4.

## 2026-12-10 Progress: slice 4, operator-bound credentials

`id serve` now accepts a repeated exact host allowlist, a JSON file of
`HostHeaderBinding` records (entry, header, secret name only), and a private
secret directory. On Unix the directory must be owner-only and secret files
must not grant group/other access. The executor opens one named file only when
its exact host/port binding matches the current request, validates the
single-line header bytes, and resolves again after every redirect. Secret
values never enter the program's arguments or journal; failures use the stable
`secret_unavailable` capability reason.

The operator guide documents the flags and file format. A local two-server
test verifies the bound credential arrives at its configured host and is not
forwarded to a separately allowlisted redirect target. The test uses only a
synthetic local token.
