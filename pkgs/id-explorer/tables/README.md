# Table Workshop

Open `/try/tables/` to try a sample pantry list. Find “Pantry” and select
**Remove duplicate rows** to turn three matching entries into two. Clear
the search to see every item. Choose columns to hide fields you do not
want to include in a download.

## Local data

Open a UTF-8 file or paste a spreadsheet range. The first logical row
determines the default delimiter. Comma, tab and semicolon are supported.
Change the separator in **Read options** for ambiguous text. Quoted
commas, doubled quotes, embedded line breaks, empty fields, leading
zeroes and Unicode are retained. Empty physical lines are ignored.
Choose the generated names option by clearing **First row has column
names** to keep an unnamed first row. An invalid import allows another
attempt or a return to the previous selection.

Selections are evaluated in file order. A case-insensitive search matches
any included column. Optional duplicate removal compares the exact text
of all included fields and keeps the first matching row. Downloads contain
every matching row, even when previewing a single page.

CSV uses UTF-8 with a byte order mark, CRLF records and quoted cells.
Potential formulas and signed numbers get an apostrophe prefix to mark
them as text. JSON preserves original values as strings under their
selected column names. Use JSON for lossless transfer of these values. If the CSV text prefix
would create duplicate headers or exceed the name or field limit, CSV is
disabled and JSON remains available.

Source data stays in memory. No network requests are required after the
page assets load. **Clear** removes the open table from the page. Downloaded
files are unencrypted and remain on the device.

## Limits and checks

Imports are limited to 2 MiB of UTF-8, 64 columns, 20,000 data rows,
100,000 data cells, unique nonblank headers of up to 80 UTF-16 code
units and fields up to 32,768 code units. The preview renders 25 rows at
a time and abbreviates long values.

Stage only `index.html`, `app.mjs`, `table.mjs` and `workshop.css`. Run
the following in the Explorer Fleet browser environment from
`pkgs/id-explorer` with the existing Playwright setup.

```sh
node --test tables/test/table.test.mjs
CHROME_BIN=$(command -v chromium) node --experimental-transform-types tables/test/browser.mjs
```

## Module API (`table.mjs`)

- `maxBytes`: `2 * 1024 * 1024` (2 MiB UTF-8 import ceiling).
- `parse(text, { separator = "auto", headings = true } = {})`: strips a leading UTF-8 BOM and leading blank lines, rejects control bytes `[\x00-\x08\x0B\x0C\x0E-\x1F]`, auto-detects `,`, `\t`, or `;` from the first unquoted line, and returns `{ headers, rows, separator }` (generating `Column 1..N` when `headings` is `false`).
- `select(table, columns, query, unique)`: projects selected column indices, applies case-insensitive substring matching across included columns, optionally deduplicates exact rows, and returns `{ headers, rows, duplicates }`.
- `json({ headers, rows })`: serializes an array of string-valued row objects keyed by header name.
- `csvIssue({ headers, rows })` and `csv({ headers, rows })`: guard against spreadsheet formula injection by prefixing values matching `/^[\s\p{Cf}]*[=+\-@＝＋－＠\t\r\n]/u` with `'`; `csvIssue` returns an error string (or `""`) if prefixing causes duplicate headers, headers `> 80` code units, or cells `> 32,768` code units, and `csv` throws on any issue or emits UTF-8 BOM + CRLF quoted CSV.

## Fleet Schedule & CI References

Automated verification and fleet delivery schedules for `pkgs/id-explorer` are tracked in the central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [fleet-delivery.yml](../../../.github/workflows/fleet-delivery.yml) — scheduled twice hourly at `7,37 * * * *` (UTC).
