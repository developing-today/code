# Gopher Viewer App (`gopher-viewer`)

Multi-platform RFC 1436 Gopher client state machine.

## Capabilities & Invariants

- **RFC 1436 Gophermap Parser**: Parses tab-separated `(type, display, selector, host, port)` entries up to the `.` terminator across types `i`, `0`, `1`, `7`, `h`, `9`, `g`, `I`.
- **Search Selector (`7`)**: Generates RFC 1436 search result menus echoing the user query.
- **RFC 1436 Dot-Unstuffing**: Unstuffs leading `..` to `.` on Type-0 text documents and `unstuff` commands.
- **Malformed-Line Degradation**: Lines missing tabs or containing ANSI ESC sequences safely degrade to informational type `i` with `degraded: true` and zero `0x1B` bytes.

- **Live fetches**: the program asks the host for `net.connect` (plain TCP) and `net.send` (the selector and CRLF), then collects the `{"cap":"net"}` data events until the server hangs up, keeping at most 256 KiB. The world needs both grants and an operator allowlist entry that names the server's `host:port`.

## Commands

- `open <selector>` — Open Gophermap menu (`/`, `/dir/guides`) or Type-0 text doc (`/doc/1`).
- `follow <index>` — Follow 1-based item index from the active menu.
- `search <query>` — Query Type-7 search selector and render results menu.
- `parse <raw>` — Parse raw Gophermap text with safe malformed-line degradation.
- `unstuff <raw>` — Apply RFC 1436 dot-unstuffing to raw document lines.
- `dial <host> <port> [selector]` — Fetch a menu from a live Gopher server over `net.connect` (#21547). Following a type `0` or `1` item on another host fetches it the same way; the built-in sample host `gopher.local` stays offline.
- `back` — Return to previous selector in history.
- `quit` — End session.

## Build & Test

`core/App.roc` defines 14 inline `expect` tests.

```bash
roc test pkgs/id/apps/gopher-viewer/core/main.roc
bash pkgs/id/apps/gopher-viewer/program/build.sh
bash pkgs/id/apps/gopher-viewer/web/build.sh
bash pkgs/id/apps/gopher-viewer/stdio/build.sh
```

## Platforms and manifest

Declared in `app.toml` (`id = "gopher-viewer"`, `name = "Gopher Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/gopher-viewer"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/gopher-viewer-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["net.connect", "net.send"]` (`core/App.roc` `wants` returns `"{}"` while idle and emits `net.connect` / `net.send` capability requests during live `dial` fetches)
