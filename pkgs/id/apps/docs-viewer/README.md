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
- Doc Hunt arcade challenge (`challenge`): a 6-round quiz on the built-in
  guide (see below).

## Commands

- `next` / `prev` / `page <1..N>` — navigate document pages
- `toc` / `toc on` — show the Table of Contents
- `toc off` — hide the Table of Contents without changing the current page
- `search <query>` / `clear_search` — search across all document sections
- `load <markdown>` — load Markdown content (supports real newlines or `\n`)
- `export_pdf` / `pdf` — generate deterministic PDF 1.4 via `id-pdf`; use **Download PDF** in Launchpad to save it. The line-oriented terminal reports that it did not write a file.
- `parse_pdf <raw>` — validate `%PDF-1.` + `xref` + `%%EOF`
- `parse_epub <raw>` — validate `PK` zip magic + `application/epub+zip`
- `status` / `quit` — inspect state or exit session
- `help` — list commands (including Doc Hunt)

## Doc Hunt challenge

`challenge` (or `play`) starts Doc Hunt: 6 escalating rounds quizzing the
built-in guide — how many sections it has, which page a section or fact is on,
the 20-byte xref entries, the PDF 1.4 version choice, and more. Answer with
`answer <n>` or a bare number. Correct answers score escalating points plus a
streak bonus; a wrong answer costs one of 3 lives (the HUD warns `DANGER` on
the last life) and the round retries. `hint` gives a clue for 30 points off
that round's score (once per round). Paging and search keep working mid-hunt,
so hunt through the document for answers. Clearing all 6 rounds wins with a
grade (S/A/B/C; losing all lives grades F); `next` after a finished run
starts a harder level (new questions, multiplied scoring), and
`challenge off` exits. While active, the view shows a Doc Hunt HUD, goal,
question, and `[Challenge] [Hint] [Next] [Help]` buttons, and `records`
gains `challenge_*` fields; idle output is unchanged.

## Platforms and manifest

Declared in [`app.toml`](app.toml) (`id = "docs-viewer"`, `name = "Docs Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/docs-viewer`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/docs-viewer-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `core/App.roc:119`; 16 inline `expect` checks in `core/App.roc`)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in `pkgs/id/apps/docs-viewer`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
# From the repository root:
python3 -I pkgs/id/scripts/roc_app_census.py --check --app docs-viewer
```

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc))**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program` at `core/App.roc:66`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc))**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program` at `core/App.roc:66`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio ([`stdio/main.roc`](stdio/main.roc))**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:73`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & `wants` protocol ([`core/App.roc`](core/App.roc), lines `118-119`)**: defines
  `wants = |_model| "{}"` under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (no host subscriptions or capability requests), matching `purity = "pure"`
  and `permissions = []` in [`app.toml`](app.toml).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.
