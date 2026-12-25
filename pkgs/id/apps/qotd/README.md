# Quote of the Day (QOTD)

Multi-platform Roc deterministic daily quote app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Curated built-in corpus of 10 classic programming and systems engineering quotes (`{ author, text }`).
- Deterministic daily quote selection by `YYYY-MM-DD` date string or numeric day seed (identical date always selects the identical quote).
- Empty-corpus fallback: clearing the corpus cleanly falls back to a curated quote with `fallback: true` and non-empty text.
- Banner formatting and Unicode-aware truncation: `banner` is guaranteed `<= 120` characters; quotes exceeding 120 characters truncate to 119 chars + trailing ellipsis `…` (`U+2026`).
- Pure app (`purity = "pure"`, `permissions = []`), Semantic JSON v1 views (`Ui.render_json`), structured JSON records (`RocJson.encode`), total `snapshot`/`restore`, and escape-free `roc-stdio` interface.

## Commands

- `date <YYYY-MM-DD>`
- `submit <author> | <text>`
- `add <text>`
- `next`
- `prev`
- `quiz` / `play`, `hint`, `help`, `reset` (alias of `reset_corpus`) — the declared button row shown in the view/layout and stdio output is `[quiz] [hint] [next] [prev] [help] [reset]`, and every bracketed word is an accepted command
- `clear_corpus`
- `reset_corpus`
- `oversize`
- `quit`
- **ID / Version**: `qotd` (`0.1.0`) — *Quote of the Day*
## Manifest metadata
`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/qotd` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/qotd-web.wasm"`.
nix develop ./pkgs/id --command roc test pkgs/id/apps/qotd/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/qotd/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/qotd/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/qotd/stdio/build.sh

## Manifest contract (`app.toml`)

- **ID / Version**: `qotd` (`0.1.0`) — _Quote of the Day_
- **Program entrypoint**: `kind = "roc-world"`, `source = "program/"`
- **Web interface**: `mode = "adapter"`, `route = "/qotd"`, `wasm_bundle = "web/qotd-web.wasm"`
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & mode**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & permissions**: `purity = "pure"`, `permissions = []` (`core/App.roc` `wants` returns `"{}"`)

## Build and test

From `pkgs/id/apps/qotd` inside `nix develop ./pkgs/id`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Who-said-it quiz (game)

`play` starts a 10-round quiz: a quote is shown without its author and
four author choices are offered as `[1]`-`[4]` buttons (guess by number
or by author name); `quiz` is an alias for `play`. Correct pays 100 +
streak bonus (a `STREAK xN on fire!` callout appears at streak 3+),
`hint` (-25) reveals the author's initials, `skip` passes, and a
`DANGER` line warns near the end when the score is below winning pace.
Score 600+ wins (`QUIZ WON`/`QUIZ LOST`, S/A/B/C/D grade);
`play` again rematches. Authors are masked in the corpus list and banner
while a quiz is live so the answer cannot leak. Quiz state is in
records/snapshot (legacy snapshots restore with the quiz off).
