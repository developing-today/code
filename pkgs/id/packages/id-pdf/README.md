# id-pdf

Render structured content to a PDF 1.4 document in memory. File writing and download belong to the caller.

- [Pdf](Pdf.roc): compose documents (`doc`, `doc_with_size`, `letter`, `a4`, `default_margin`) from blocks (`heading`, `paragraph`, `bullet_list`, `numbered_list`, `table`, `rule`, `spacer`, `page_break`), then render (`render_str`, `render_bytes`, `render_with_budget`, `render_with_page_limit`) or inspect budgets (`source_usage`, `page_count_with_budget`). The consumer checks page count and independently compares the cross-reference table with actual byte positions.

The [manifest](package.roc) declares no package dependencies; this code performs no host effects.

## Consumer example

Use `pdf` as the alias in your package manifest (see [test manifest](tests/package.roc)). These excerpts are from the compiled [external consumer](tests/Consumer.roc).

```roc
import pdf.Pdf
```

```roc
document = Pdf.doc("", [
    Pdf.paragraph("First sheet"),
    Pdf.page_break,
    Pdf.paragraph("Second sheet"),
    Pdf.page_break,
    Pdf.paragraph("Third sheet"),
])
```

`Pdf.source_usage(document, limit)` reports charged source nodes and UTF-8
text bytes without laying out or rendering pages. It uses the same limits
and rejection reasons as `Pdf.render_with_budget`. The counts do not
estimate the output byte length, page count, or memory used by rendering.

Each block costs one node, including rules, spacers and page breaks.
Each list item and table row, header cell and body cell costs one more
node, including empty items and rows. Text costs its UTF-8 byte length,
including the title; the title itself costs no structural node.

Text preserves printable ASCII and the U+00C0–U+00FF subset of WinAnsi
(for example, the accented letters in café and mañana). Extended
characters in this subset are encoded as ASCII PDF octal escapes.
Unsupported Unicode, such as emoji, still renders as `?`; this is not
general Unicode font support.

Common smart single and double quotes, en and em dashes, ellipsis and
bullet also use the existing WinAnsi fonts. The byte assignments follow
[Adobe's PDF Reference 1.7, Appendix D](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/pdfreference1.7old.pdf#page=998).

`Pdf.page_count_with_budget(document, limit)` reports the exact number of
pages the same document would render, including one page for an empty
document. It first applies the same source limits as bounded rendering,
then lays out pages without assembling PDF objects or cross references.
The result is not an output byte or memory limit.

`Pdf.render_with_page_limit(document, source_limit, maximum_pages)` applies
the source budget first, then refuses oversized page counts before
assembling PDF objects or streams. It reports the actual rejected count.
Accepted output is the same as ordinary rendering. This bounds the
page count of returned files, not the layout effort or PDF bytes.

`Pdf.render_page_window(document, source_limit, start, stop)` serializes
only the laid-out pages in the nonempty zero-based interval
`[start, stop)`. It lays out the entire admitted document so page
breaks match the full PDF. Output gets its own page tree and cross
references. Requesting pages beyond the end returns the actual page count.

### Export selected pages

For the three-sheet example above, a user selecting sheets 2 and 3
should pass `start = 1` and `stop = 3`. Convert a one-based,
inclusive selection `first..last` to `[first - 1, last)` after checking
that `1 <= first <= last`. An empty range is not a blank-PDF request.

Use `page_count_with_budget` to populate a picker when you need to know
the page count before rendering. If the document can change between
preview and export, handle the range error using the new actual count.
A small selected range does not bypass the source budget: source
outside the selection still contributes to validation and can affect
where the selected pages break. File naming, saving, and downloading
the resulting bytes remain the caller's responsibility.

`Pdf.page_geometry(document)` reports the effective width, height, and
margin in points without laying out content. Each page dimension is at
least 72 points, and the margin is limited to one third of the shorter
effective dimension, rounding down. Use this to make a paper preview
match the renderer before requesting the page count or PDF.

`Pdf.render_pages(document, source_limit, indices)` exports 1–64
distinct zero-based page indices in strictly increasing order. For
example, `[0, 2]` exports the first and third pages. It uses the same
full-document admission and pagination as `render_page_window`.
Empty lists, duplicates, and reordering are refused. An index beyond
the source returns its actual page count, and the output gets its own
page tree and cross references.

### Export from a page picker

Use a contiguous window for a choice such as pages 2 through 4:
pass `[1, 4)` to `render_page_window`. For a choice such as pages
1, 3, and 5, pass `[0, 2, 4]` to `render_pages`.

If the picker is a set of checkboxes, build the index list in document
order, not click order. Do not subtract one from a user-entered page
number until you have checked that it is at least 1. On a stale
selection, use the returned actual page count to refresh the picker
rather than silently exporting a different set of pages. If a user
must export more than 64 individually selected pages, explain the
limit rather than truncating the selection.

`Pdf.indices_from_ranges(page_count, ranges)` translates ordered
one-based inclusive ranges to `render_pages` indices. With five pages,
ranges `2–3` and `5–5` produce `[1, 2, 4]`. It rejects overlaps,
reversed or zero-based ranges, and selections over 64 pages. Ranges
outside the source report the source page count.

## Exported document, budget, page-selection, and limit types

- `PageSize : { width : U32, height : U32 }` — page dimensions in PDF points (`Pdf.letter` = `612 x 792`, `Pdf.a4` = `595 x 842`).
- `Block := [Heading(U8, Str), Paragraph(Str), BulletList(List(Str)), NumberedList(List(Str)), Table({ headers : List(Str), rows : List(List(Str)) }), Rule, Spacer(U32), PageBreak]` — structured content blocks constructed via `Pdf.heading`, `Pdf.paragraph`, `Pdf.bullet_list`, `Pdf.numbered_list`, `Pdf.table`, `Pdf.rule`, `Pdf.spacer`, and `Pdf.page_break`.
- `Document : { title : Str, page_size : PageSize, margin : U32, blocks : List(Block) }` — document value constructed via `Pdf.doc` or `Pdf.doc_with_size`.
- `Budget : { nodes : U64, source_bytes : U64 }` and `BudgetError : [NodeBudgetExceeded, TextBudgetExceeded]` — source-admission limit and error types used by `Pdf.source_usage`, `Pdf.page_count_with_budget`, `Pdf.render_with_budget`, and bounded page-selection renderers.

- `Pdf.PageRange := { first : U64, last : U64 }` — one-based inclusive page range passed to `Pdf.indices_from_ranges`.
- `Pdf.RenderLimitFailure := [SourceBudgetExceeded(BudgetError), PageLimitExceeded(U64)]` — error type returned by `Pdf.render_with_page_limit`.
- `Pdf.PageWindowFailure := [SourceBudgetExceeded(BudgetError), InvalidWindow, Outside(U64)]` — error type returned by `Pdf.render_page_window`.
- `Pdf.PageRangesFailure := [InvalidRange, TooManyPages, Outside(U64)]` — error type returned by `Pdf.indices_from_ranges`.
- `Pdf.PageSelectionFailure := [SourceBudgetExceeded(BudgetError), InvalidSelection, Outside(U64)]` — error type returned by `Pdf.render_pages`.

## Low-level encoding and cross-reference helpers

- `Pdf.pad_10_digits : U64 -> Str` — zero-pads a non-negative integer to 10 ASCII digits for PDF cross-reference (`xref`) table entries.
- `Pdf.pdf_escape : Str -> Str` — escapes a string for PDF literal text `(...)`, keeping printable ASCII (`0x20..0x7E`) verbatim, escaping `\`, `(`, and `)`, normalizing tabs to spaces, stripping control bytes, emitting supported WinAnsi glyphs as three-digit octal escapes, and mapping unsupported non-ASCII UTF-8 to `?`.
- `Pdf.normalized_glyph_count : List(U8) -> U64` — counts glyphs after normalization to ASCII and recognized two- or three-byte WinAnsi sequences.
- `Pdf.extended_winansi : List(U8), U64 -> Try({ code : U8, width : U64 }, [Unsupported])` — looks up a supported multi-byte UTF-8 sequence starting at the given byte index against PDF Reference 1.7 Appendix D WinAnsi (Windows code page 1252).

## Testing

Run the package inline tests and consumer test suite from the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-pdf/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-pdf/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-pdf/tests/package.roc
```

- [tests/package.roc](tests/package.roc) imports this package via the `pdf` alias (`package [Consumer] { pdf: "../package.roc" }`).
- [tests/Consumer.roc](tests/Consumer.roc) exercises the `Pdf` API with 31 `expect` assertions, alongside 11 inline `expect` assertions in [Pdf.roc](Pdf.roc) (42 total).

## Host ABI & Platform Contract

`id-pdf` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[Pdf]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` UTC.
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` UTC.
