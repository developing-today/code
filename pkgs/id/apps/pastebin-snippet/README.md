# Pastebin & Snippet Share

Keep text and code snippets under their SHA-256 hash, offline. The same text always gets the same address, a snippet never changes once stored, and an optional lease makes it disappear after a set number of minutes.

Try `example`: it stores a three-line Rust snippet with a 60-minute lease under `7144754e4118...`. `raw 7144754e` then returns the text byte for byte, and after `wait 60` the same request reports that the snippet is gone.

Commands work the same on every host:

- `line <text>` adds a line to the draft exactly as typed after `line` and one space, keeping spaces, tabs and empty lines. `draft` shows it and `clear` empties it.
- `paste` stores the draft, optionally with `lang rust` and `ttl 60` (minutes, up to a week). Up to 20 snippets can be live at once.
- `get <hash>` shows a snippet with line numbers, size and lease; `raw <hash>` shows only its text. Four or more hex digits of the hash are enough when they match one snippet.
- `diff <hash> <hash>` compares two snippets line by line: `-` lines are only in the first, `+` lines only in the second.
- `list` shows the live snippets and `wait <minutes>` moves the clock forward.
- `example`, `reset` and `help`.

The snapshot is the list of accepted commands, so a restored session replays to the same snippets, clock and view. The app makes no network requests.
## Input & Capacity Limits

`core/App.roc` enforces these bounds:

- Single-line commands up to `200` UTF-8 bytes (`Commands.read(raw, 200)`)
- Up to `50` lines per draft (`draft_max = 50`) and `20` live snippets at once (`live_max = 20`)
- Optional `lang <name>` defaults to `text` and accepts 1–16 characters from letters, digits, `+`, `#`, `.`, or `-`
- Optional `ttl <minutes>` accepts `1–10080` minutes (`ttl_max = 10080`, 1 week); `wait <minutes>` accepts up to `1000000` minutes (`wait_max = 1000000`)

## Manifest & Adapters

`app.toml` declares app ID `pastebin-snippet` (`version = "0.1.0"`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/pastebin-snippet` (`mode = "adapter"`, `wasm_bundle = "web/pastebin-snippet-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and supported platforms `roc-world`, `roc-web-wasm`, and `roc-stdio`.

Source layout: `core/` (`App.roc`, `main.roc`), `program/` (`main.roc`, `build.sh`), `stdio/` (`main.roc`, `build.sh`), `web/` (`main.roc`, `build.sh`), and `test-web.mjs`.
