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

## Arcade challenge: Lease Runner

`challenge` starts a five-round arcade run over the pastebin's own rules — lease arithmetic, stored byte counts, diffs, expiry order, and finally the 20-snippet cap under a `DANGER` banner. The goal is to recover all five snippets before your 3 integrity runs out. Each round shows numbered options and a verbatim `Buttons: guess 1 | guess 2 | … | hint | restart | quit` row; typing `guess <number>` takes the same path as the buttons. A run starts with 50 score, a correct guess pays 100–400 by round, a wrong guess costs 25 score and 1 integrity (losing all 3 ends the run), and one `hint` per round costs score (30 at level 1, more at higher levels) and is refused when the score cannot pay it. Invalid guesses and unknown commands give feedback and cost nothing. Winning all five rounds offers `next` — a harder level with shifted numbers, score carried over — while `restart` replays the level from 50 and `quit` returns to the tool.

While a run is live the pastebin itself is locked: `line`, `paste`, `get`, `raw`, `diff`, `list`, `wait`, `clear`, `draft` and `example` are refused, so the tool cannot be used as an oracle to check an answer, and neither the view nor a hint ever names the correct option. Snippets and the draft are kept untouched underneath and are usable again after `quit`.

The snapshot is the list of accepted commands, so a restored session replays to the same snippets, clock, view and challenge state. Score exists only as the result of replaying accepted moves, so a forged snapshot cannot inject score, and any refused or unknown command in a snapshot restores the empty pastebin. The app makes no network requests.

## Platforms and manifest

Declared in `app.toml` (`id = "pastebin-snippet"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, route `/pastebin-snippet`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/pastebin-snippet-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`
- **Surface & execution:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`; 40 inline `expect` checks)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/pastebin-snippet/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pastebin-snippet/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pastebin-snippet/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pastebin-snippet/stdio/build.sh
node pkgs/id/apps/pastebin-snippet/test-web.mjs
```
