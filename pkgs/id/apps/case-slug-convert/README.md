# Text Case & Slug Converter

Converts text into Sentence, Title, camelCase, PascalCase, snake_case, kebab-case, SCREAMING_SNAKE, and URL slug forms using `id-text-tools` (`AsciiWords`). Built on `id-utility-kit` for presets, undo/redo, bounded history, pinned A/B comparison, exports (`csv`, `md`, `json`, `graph`), and escape-free ASCII views (`<= 78` columns, no `0x1B` bytes).

## Commands

- `convert <text>` — convert text into all case styles and URL slug.
- `save` — keep the current text in the saved-entries list (deduplicated).
- `preview <max-bytes> <text>` — whole-word hyphenated slug preview via `AsciiWords.slug_preview`.
- `check <text>` — check whether text is a valid ASCII identifier and count words.
- `join <sep> <text>` — join tokenized ASCII words with a custom separator.
- `dot <text>` — render `dot.case` form.
- `preset <1-4|name>` — load built-in domain preset (`greeting`, `http`, `snake`, `api`) or a saved preset.
- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage saved presets.
- `history [clear]` — inspect or clear the bounded conversion history ring.
- `pin [a|b|clear]` / `compare` — pin two conversions and compare slugs side by side.
- `undo` / `redo` — step backward or forward across active snapshots.
- `export csv|md|json|graph` — export workspace state.
- `example`, `reset`, `help` — standard actions.
