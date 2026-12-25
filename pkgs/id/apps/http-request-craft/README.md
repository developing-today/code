# HTTP Request Craft

Compose HTTP requests offline, validate RFC 9110 syntax and security conflicts, generate shell-safe `curl`, `httpie`, and JavaScript `fetch()` code snippets, and organize saved Postman-style request collections with zero network calls and zero permissions.

## Commands

- `method <GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS>` — set HTTP method
- `url <url>` — set target `http://` or `https://` URL
- `param <key> <val>` / `del-param <key>` — manage RFC 3986 percent-encoded query parameters
- `header <Name> <Value>` / `del-header <Name>` — manage HTTP headers (case-insensitive deletion)
- `auth bearer <token-placeholder>` / `auth basic <user>` / `auth clear` — configure authorization placeholders
- `body <raw>` — set raw request body
- `show` — inspect composed URL, headers, auth, and body
- `validate` / `lint` — RFC 9110 syntax & conflict validator (invalid method/URL, CR/LF header injection, invalid `tchar` header names, `GET`/`HEAD` with non-empty body, duplicate `Host`/`Content-Length`, insecure `Authorization` over non-loopback `http://`, missing `Content-Type` with body)
- `curl` / `httpie` / `fetch` — generate shell-escaped cURL, HTTPie, and JS `fetch()` code
- `save <name>` / `load <name>` / `presets` (`collection`) / `unsave <name>` / `history` / `pin` / `unpin` — manage saved request collections, `id.workspace/v1` snapshots, `id-graph` proposals, and `id.backup/v2` BLAKE3 manifests
- `clear` / `example` / `reset` / `help`

## Input Limits

Each command accepts up to 4,096 UTF-8 bytes. Query parameters and headers are each capped at 64, saved requests in collection at 16, and command history at 16.

## Hosts and checks

Each host uses the same pure Roc program and requests no permissions.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest metadata

`app.toml` declares `[app]` (`id = "http-request-craft"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/http-request-craft"`), and `[platforms]` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/http-request-craft-web.wasm"`). In `core/App.roc`, `wants = |_model| "{}"` and 42 inline `expect` checks verify request composition, RFC 9110 validation, code generation, and full winning/losing challenge campaigns.

## Challenge mode

Type `play` for an 8-round arcade challenge over this tool's subject
matter: guess the exact whole-number answer (`guess <n>` or a bare
number; `+`/`-`/`up`/`down` move the pick, `guess` commits it), three
tries a round (only two from round 5), three lives a campaign, one
`hint` a round shaves 15 off the award, streaks and surviving lives
raise it, `score` shows progress, `quit` leaves, and `next` restarts
after a win or loss. Invalid guesses (non-numeric, zero, oversized, or
extra words) are rejected without consuming a try, and `DANGER` marks
exactly the guess that would cost a life. Declared buttons labelled
verbatim `example`/`play`/`+`/`-`/`up`/`down`/`guess`/`hint`/`score`/
`quit`/`next`/`help` drive the same commands from the
default-controls deck, auto text box, or Quake terminal, so a
button-only win is reachable. Challenge state persists in snapshots;
legacy snapshots without a game field restore idle, and inconsistent
game fields are dropped to idle without losing the workspace.
