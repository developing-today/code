# Gopher Viewer App (`gopher-viewer`)

Multi-platform RFC 1436 Gopher client state machine.

## Capabilities & Invariants

- **RFC 1436 Gophermap Parser**: Parses tab-separated `(type, display, selector, host, port)` entries up to the `.` terminator across types `i`, `0`, `1`, `7`, `h`, `9`, `g`, `I`.
- **Search Selector (`7`)**: Generates RFC 1436 search result menus echoing the user query.
- **RFC 1436 Dot-Unstuffing**: Unstuffs leading `..` to `.` on Type-0 text documents and `unstuff` commands.
- **Malformed-Line Degradation**: Lines missing tabs or containing ANSI ESC sequences safely degrade to informational type `i` with `degraded: true` and zero `0x1B` bytes.

- **Arcade CHALLENGE mode**: `challenge` starts a 6-round multiple-choice quiz about Gopher as implemented here (item types `0`/`1`/`7`/`9`/`g`/`I`/`h`, error type `3`, default port 70, selector/host/port menu lines, the search item, the `gopher://` URL scheme). Additive only: a default idle viewer's records and snapshots are byte-identical to the plain viewer, and legacy snapshots restore exactly. The init seed and attempt count rotate question order and choice positions, so runs do not replay from memorised answer numbers.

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
- Unknown commands and malformed arguments are explicit `ERR …` feedback, never silently accepted.

## Challenge mode

`challenge` starts a run; the view shows a HUD line (`goal=4/6 correct score=… banked=… round=…/6 lives=… streak=… level=… correct=…/6 debt=…`), the current question, and a declared, state-aware button row — `Buttons: [Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Restart] [Help] [Challenge Off]` mid-run (no dead `Next`), `Buttons: [Next] [Restart] [Help] [Challenge Off]` after game over (no dead `Answer`/`Hint`), and `Buttons: [Challenge] [Help]` while idle. Every label is a verbatim valid command, and the same commands work from the text box / terminal, in any case (tab-separated and `/`-prefixed forms included):

- `answer <n>`, a bare `1`–`4`, or the words `one`–`four` — Answer the current round. A wrong answer costs 1 of 3 lives and advances to the next round; losing the last life ends the run immediately (`DANGER` warning on the last life).
- Scoring — Correct answers earn escalating base points (100/125/150/175/200/250) plus a 25-pt bonus per streak step beyond the first, multiplied by the level. A hinted correct answer does not grow the streak.
- `hint` — Show the round's hint for 25 × level pts, once per round. Paid from score first; any remainder is **debt** repaid from the next correct answer (and deducted before a win banks), so a hint at score 0 is never free.
- Win/lose — Answer at least 4/6 correct to win: grade **S** = 6/6, **A** = 5/6, **B** = 4/6 with score ≥ 600 × level, otherwise **C**. Fewer correct, or running out of lives, shows the `GAME OVER grade=F` banner.
- `next` — Refused mid-game. After a **win** it banks the run's score (minus hint debt) and starts a harder level: points multiply by the level and the choices rotate. After a **loss** it retries the same level with the run score forfeited and questions/choices rotated — losing on purpose cannot farm banked points or level multipliers.
- `restart` — Forfeit the current run (banked/level kept) and start again with rotated questions/choices.
- `challenge off` or `quit` — Exit to the viewer, keeping banked/level/seed/attempt as a profile (a finished win is banked on exit); `challenge` resumes that profile instead of wiping progression. While no challenge is active, valid `answer`/`1`–`4`/`hint`/`next` keep their old viewer behaviour; empty input, an out-of-range idle `answer`, and stray arguments to `back`/`follow` (a query is only for type-7 items) are explicit `ERR …` feedback, never silent.

Challenge state rides in records/snapshots under a `challenge` key while a run is active or a non-default profile exists, so default idle output is unchanged and pre-challenge snapshots restore exactly. Restored states are normalised for consistency: correct is capped at the rounds actually answered, lives are derived from wrong answers, score/streak/debt are capped at what those answers can have earned, banked is capped at what perfect wins at earlier levels can have banked (so a level-1 profile banks 0), and phase/win/grade are recomputed — a crafted snapshot cannot claim unearned correct answers, score, or banked points.

## Build & Test

`core/App.roc` defines 28 inline `expect` tests (including full challenge win/lose paths, button-only win/lose-to-completion with state-aware `Buttons:` rows, hint cost/debt, win-`next` level-up and loss-`next` retry, seeded/word/uppercase/tab/slash commands, silent-invalid-input rejection, exit/restart profile preservation, crafted-snapshot normalisation, mid-challenge snapshot round-trip and legacy snapshot restore).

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
- **Purity & permissions:** `purity = "impure"`, `permissions = ["net.connect", "net.send"]` ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md): `core/App.roc:201-202` `wants` returns `"{}"` while idle and emits `v: 1` `net.connect` / `net.send` capability requests during live `dial` fetches)

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))**: `core/App.roc:201-202` defines `wants : Model -> Str`, returning `"{}"` while idle and emitting `{"v":1,"requests":[...]}` entries for `net.connect` (TCP `host`/`port`) and `net.send` (`socket`/`data`) during live `dial` fetches, matching `app.toml` `purity = "impure"` and `permissions = ["net.connect", "net.send"]`.
