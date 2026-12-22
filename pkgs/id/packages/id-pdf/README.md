# id-pdf

Render structured content to a PDF 1.4 document in memory. File writing and download belong to the caller.

- `Pdf`: compose documents (`doc`, `doc_with_size`, `letter`, `a4`, `default_margin`) from blocks (`heading`, `paragraph`, `bullet_list`, `numbered_list`, `table`, `rule`, `spacer`, `page_break`), then render (`render_str`, `render_bytes`, `render_with_budget`, `render_with_page_limit`) or inspect budgets (`source_usage`, `page_count_with_budget`). The consumer checks page count and independently compares the cross-reference table with actual byte positions.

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
