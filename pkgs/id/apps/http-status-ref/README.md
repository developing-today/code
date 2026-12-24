# HTTP Status & Header Reference

Look up HTTP status codes and common headers without a network connection. `status 404` reads "404 Not Found, client error, retrying unchanged is pointless", and `header Cache-Control: max-age=60` explains a 60-second freshness lifetime.

## Host & Manifest Contract

From `app.toml`:

- **Identity:** `id = "http-status-ref"`, `name = "HTTP Status & Header Reference"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/http-status-ref"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/http-status-ref-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (no network or filesystem access; matches `wants = |_model| "{}"` in `core/App.roc`, covered by 46 inline `expect` tests)
- **Build & test:** `roc test apps/http-status-ref/core/main.roc`, `program/build.sh` (`program/http-status-ref.wasm`), `web/build.sh` (`web/http-status-ref-web.wasm`), `stdio/build.sh` (`stdio/http-status-ref-stdio`), and `node apps/http-status-ref/test-web.mjs`

## Commands & Input Limits

Commands are single-line inputs up to **200 UTF-8 bytes** (`Commands.read(raw, 200)`). Multi-line input, oversized input, or invalid arguments set `ok = false` and preserve the previous result.

- `status <code>` — looks up a three-digit status code (`100`–`599`), returning its reason phrase, class, retry advice, meaning, default cacheability, and an example status line. Unregistered codes in range (for example, `418`) return an error with a class-list hint (such as `codes 4xx`).
- `codes <class>` — lists registered codes in one class. Accepts either `1`–`5` or `1xx`–`5xx`, case-insensitively (`codes 3` and `codes 3XX` are equivalent).
- `header <name>` or `header <name>: <value>` — explains one of the 17 built-in headers. Header names match case-insensitively and a trailing colon is optional.
- `example` — runs `status 200`.
- `reset` — resets to the initial empty state (`init(0)`).
- `help` — displays usage guidance while keeping the current result.

## Supported Headers & Value Parsing

The 17 built-in headers are:

- **Caching & validators:** `Cache-Control`, `Retry-After`, `ETag`, `Last-Modified`, `If-None-Match`, `If-Modified-Since`, `Expires`, `Age`, `Vary`
- **Redirects & representation:** `Location`, `Content-Type`, `Content-Length`, `Content-Encoding`
- **Negotiation, auth & state:** `Allow`, `WWW-Authenticate`, `Authorization`, `Set-Cookie`

Value parsing is performed for `Cache-Control` (directive breakdown), `Retry-After` (non-negative integer seconds or HTTP-date), `Age` (non-negative integer seconds), and `Content-Length` (non-negative integer byte count).

## Default Cacheability & Persistence

- Summaries follow RFC 9110 and the IANA HTTP Status Code Registry. The 12 heuristically cacheable codes (RFC 9110 section 15.1) are `200`, `203`, `204`, `206`, `300`, `301`, `308`, `404`, `405`, `410`, `414`, and `501`.
- `snapshot` emits the canonical command form: `status <code>`, `codes <digit>xx`, `header <CanonicalName>`, or `header <CanonicalName>: <value>` (or `""` before any lookup). `restore` replays only strings prefixed with `status `, `header `, or `codes `, falling back to `init(0)` on unrecognized input.
