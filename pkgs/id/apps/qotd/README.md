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
- `clear_corpus`
- `reset_corpus`
- `oversize`
- `quit`
