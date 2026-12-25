# Gopher Viewer App (`gopher-viewer`)

Multi-platform RFC 1436 Gopher client state machine.

## Capabilities & Invariants

- **RFC 1436 Gophermap Parser**: Parses tab-separated `(type, display, selector, host, port)` entries up to the `.` terminator across types `i`, `0`, `1`, `7`, `h`, `9`, `g`, `I`.
- **Search Selector (`7`)**: Generates RFC 1436 search result menus echoing the user query.
- **RFC 1436 Dot-Unstuffing**: Unstuffs leading `..` to `.` on Type-0 text documents and `unstuff` commands.
- **Malformed-Line Degradation**: Lines missing tabs or containing ANSI ESC sequences safely degrade to informational type `i` with `degraded: true` and zero `0x1B` bytes.

- **Arcade CHALLENGE mode**: `challenge` starts a 6-round multiple-choice quiz about Gopher as implemented here (item types `0`/`1`/`7`/`9`/`g`/`I`/`h`, error type `3`, default port 70, selector/host/port menu lines, the search item, the `gopher://` URL scheme). Additive only: idle records and snapshots are byte-identical to the plain viewer, and legacy snapshots restore exactly.

- **Live fetches**: the program asks the host for `net.connect` (plain TCP) and `net.send` (the selector and CRLF), then collects the `{"cap":"net"}` data events until the server hangs up, keeping at most 256 KiB. The world needs both grants and an operator allowlist entry that names the server's `host:port`.

## Commands

- `open <selector>` — Open Gophermap menu (`/`, `/dir/guides`) or Type-0 text doc (`/doc/1`).
- `follow <index>` — Follow 1-based item index from the active menu.
- `search <query>` — Query Type-7 search selector and render results menu.
- `parse <raw>` — Parse raw Gophermap text with safe malformed-line degradation.
- `unstuff <raw>` — Apply RFC 1436 dot-unstuffing to raw document lines.
- `dial <host> <port> [selector]` — Fetch a menu from a live Gopher server over `net.connect` (#21547). Following a type `0` or `1` item on another host fetches it the same way; the built-in sample host `gopher.local` stays offline.
- `back` — Return to previous selector in history.
- `help` — List commands.
- `quit` — End session (exits challenge mode first when one is active).

## Challenge mode

`challenge` starts a run; the view shows a HUD line (`goal=4/6 correct score=… banked=… round=…/6 lives=… streak=… level=…`), the current question, and a declared button row `[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]` (the idle view advertises `[Challenge]`). The same commands work from the text box / terminal:

- `answer <n>` or a bare `1`–`4` — Answer the current round. A wrong answer costs 1 of 3 lives and advances to the next round; losing the last life ends the run immediately (`DANGER` warning on the last life).
- Scoring — Correct answers earn escalating base points (100/125/150/175/200/250) plus a 25-pt bonus per streak step beyond the first, multiplied by the level.
- `hint` — Show the round's hint for −25 pts (score floors at 0), once per round.
- Win/lose — Answer at least 4/6 correct to win: grade **S** = 6/6, **A** = 5/6, **B** = 4/6 with score ≥ 600 × level, otherwise **C**. Fewer correct, or running out of lives, shows the `GAME OVER` banner.
- `next` — Refused mid-game. After game over it banks the run's score and starts a harder level: points multiply by the level and the choices rotate, so memorised answer numbers fail.
- `challenge off` or `quit` — Exit to the viewer. While no challenge is active, `answer`/`1`–`4`/`hint`/`next` keep their old viewer behaviour.

Challenge state rides in records/snapshots under a `challenge` key only while a run is active, so idle output is unchanged and pre-challenge snapshots restore exactly.

## Build & Test

`core/App.roc` defines 22 inline `expect` tests (including full challenge win/lose paths, hint cost, `next`-after-game-over, mid-challenge snapshot round-trip and legacy snapshot restore).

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
