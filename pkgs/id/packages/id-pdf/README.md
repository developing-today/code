# id-pdf

Render structured content to a PDF 1.4 document in memory. File writing and download belong to the caller.

- `Pdf`: compose documents from blocks such as paragraphs and explicit page breaks, then render the result. The consumer checks page count and independently compares the cross-reference table with actual byte positions.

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
