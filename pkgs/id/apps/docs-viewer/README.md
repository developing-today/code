# Docs Viewer (Markdown, PDF 1.4 & EPUB)

Pure multi-platform document viewer built on `pkgs/id/packages/id-pdf` (`Pdf`),
`Ui`, `Line`, and `RocJson`. Compiles to `roc-world` (`program/docs-viewer.wasm`),
`roc-web-wasm` (`web/docs-viewer-web.wasm`), and `roc-stdio`
(`stdio/docs-viewer-stdio`) and declares all eight platforms in `app.toml`
(`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, `roc-ssh`; `default_surface = "semantic"` via `Ui.render_json`),
with zero WASM host imports and zero `0x1B` escape bytes on stdio.

## Features

- Multi-section Markdown document parsing (headings `#`/`##`/`###`, paragraphs,
  bullet lists, numbered lists) and automatic Table of Contents extraction.
- Section-based pagination (`page <n>`, `next`, `prev`) with safe clamping.
- Case-insensitive full-document search (`search <query>`).
- Dynamic Markdown loading (`load <markdown>`).
- Byte-for-byte deterministic PDF 1.4 export (`export_pdf` / `pdf`) powered by
  `id-pdf` (`%PDF-1.4\n` header, standard Type 1 fonts `/F1`..`/F3`, exact
  20-byte `xref` table, exact `startxref` offset, `%%EOF\n`).
- Container validation for PDF (`parse_pdf <raw>` -> `corrupt_pdf` on
  truncated/invalid input) and EPUB (`parse_epub <raw>` -> `corrupt_epub` on
  invalid zip/mimetype input).
- Arcade challenge mode (`challenge`): 5 escalating rounds quizzing the
  built-in document — which section contains a phrase, heading order, and
  search-result picks — with a declared `[Challenge] [Hint] [Next] [Help]
  [Reset]` button row in the semantic and stdio views.

## Commands

- `next` / `prev` / `page <1..N>` — navigate document pages
- `toc` / `toc on` — show the Table of Contents
- `toc off` — hide the Table of Contents without changing the current page
- `search <query>` / `clear_search` — search across all document sections
- `load <markdown>` — load Markdown content (supports real newlines or `\n`)
- `export_pdf` / `pdf` — generate deterministic PDF 1.4 via `id-pdf`
- `parse_pdf <raw>` — validate `%PDF-1.` + `xref` + `%%EOF`
- `parse_epub <raw>` — validate `PK` zip magic + `application/epub+zip`
- `status` / `quit` — inspect state or exit session
- `help` — list commands, including the challenge rules
- `challenge` — start (or restart at level 1) the 5-round arcade challenge
- `answer <1-4|a-d|choice text>` — answer the current round; a bare choice
  (`2`, `b`, or the exact choice text) also counts while playing
- `hint` — one hint per round, costs 25 points (score floors at 0)
- `next` — after a finished set, bank the set score and start the harder
  set; while idle or playing it keeps navigating to the next page
- `reset` — clear challenge state and score

## Arcade challenge

`challenge` starts 5 escalating rounds drawn deterministically from the
built-in document. Goal: at least 3 of 5 correct to win, with a grade
(S/A/B/C by score). Each round allows 3 tries; a correct answer pays
100/60/30 by try plus a streak bonus of 10 per prior consecutive correct
round, and running out of tries reveals the answer. The view warns
`DANGER last try!` on the final try of a round and `DANGER final round!`
on round 5. Level 2 (reached with `next` after a win or a loss, which
banks the finished set's score) asks finer questions: step order, NOT
questions, full heading order, and multi-section search picks. Challenge
state is in `records` (`challenge_*` keys) and in snapshots as additive
`ch_*` keys, so legacy snapshots without them restore as idle.

## Platforms and manifest

Declared in `app.toml` (`id = "docs-viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, web adapter route `/docs-viewer`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/docs-viewer-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`, verified in `core/App.roc`)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in `pkgs/id/apps/docs-viewer`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
