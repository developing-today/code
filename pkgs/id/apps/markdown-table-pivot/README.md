# Markdown Table & CSV Pivot

Reshape a small table without a spreadsheet. Enter the rows one at a time
as CSV, TSV or Markdown table rows, then transpose, pivot or sort them and
copy the result back out as Markdown, CSV or TSV. There are no formulas or
saved cells: it only rearranges the text you give it.

```text
row region,sales
row North,100
row South,250
row North,50
pivot region sales
```

gives one row per region with its sales summed:

```text
| region | sales (sum) |
| ------ | ----------: |
| North  |         150 |
| South  |         250 |
```

## Commands

| Command                                        | What it does                                                                                                                                       |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `row <cells>`                                  | Add a row. A line with a tab is TSV, one starting with `\|` is a Markdown row, anything else is CSV with `"` quoting. The first row is the header. |
| `transpose`                                    | Swap rows and columns, header included.                                                                                                            |
| `pivot <group> <value> [sum\|count\|min\|max]` | One row per distinct group value, in first-seen order. Columns go by header name (any case) or by number from 1.                                   |
| `sort <column> [asc\|desc]`                    | Sort the data rows. A column of numbers sorts as numbers, anything else as text ignoring case. Empty cells go last and ties keep their order.      |
| `as markdown\|csv\|tsv`                        | Choose how the table is shown.                                                                                                                     |
| `undo`, `clear`                                | Undo the last change (again to redo it), or empty the table.                                                                                       |
| `example`, `help`, `reset`                     | The worked example, the help line, and a fresh start.                                                                                              |

Numbers are exact decimals such as `12`, `-3.5` or `0.25`, with up to 10
digits before the point and 6 after; sums keep the most decimal places any
value used. A table holds up to 200 rows of 30 cells, and each input line is
limited to 2048 UTF-8 bytes (multiline inputs are refused).

## Snapshots

`snapshot` emits a newline-delimited record starting with
`markdown-table-pivot 1`, followed by `shape <markdown|csv|tsv>`, `ok <1|0>`,
`message <text>`, `rows <N>`, `N` CSV-encoded table rows, `before <M>`, and
`M` CSV-encoded undo rows (each capped at 200 rows). `restore` parses the
header and CSV rows and checks that re-encoding matches the input byte for
byte; otherwise it falls back to `init(0)`.

## Manifest and capabilities

In `app.toml`, `markdown-table-pivot` declares `primary_genre = "productivity"`,
`genres = ["productivity", "dev-tool"]`, `route = "/markdown-table-pivot"`
(`mode = "adapter"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio",
"roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "semantic"`, `line_mode = true`,
`wasm_bundle = "web/markdown-table-pivot-web.wasm"`, `purity = "pure"`, and
`permissions = []`. `wants` returns `"{}"`.

## Build and test

From the repository root (remote CI is the supported verification path;
`core/App.roc` contains 38 `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/markdown-table-pivot/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/markdown-table-pivot/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/markdown-table-pivot/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/markdown-table-pivot/stdio/build.sh
node pkgs/id/apps/markdown-table-pivot/test-web.mjs
```

The build scripts emit `program/markdown-table-pivot.wasm`,
`web/markdown-table-pivot-web.wasm`, and `stdio/markdown-table-pivot-stdio`.

## Challenge mode

Type `play` for an 8-round arcade challenge over this tool's subject
matter: guess the exact whole-number answer (`guess <n>` or a bare
number; `+`/`-` moves the pick, `guess` commits it), three tries a
round, three lives a campaign, `hint` shaves the award, streaks raise
it, `score` shows progress, `quit` leaves, and `next` restarts after a
win or loss. Declared Play/Guess/Hint/Next buttons drive the same
commands from the default-controls deck, auto text box, or Quake
terminal. Challenge state persists in snapshots; legacy snapshots
restore idle.
