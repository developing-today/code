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
| `example`, `help`, `reset`                     | The worked example, the help line, and clearing the table (challenge score is kept; both pause mid-round).                                          |

Numbers are exact decimals such as `12`, `-3.5` or `0.25`, with up to 10
digits before the point and 6 after; sums keep the most decimal places any
value used. A table holds up to 200 rows of 30 cells, and each input line is
limited to 2048 UTF-8 bytes (multiline inputs are refused).

## Snapshots

`snapshot` emits a newline-delimited record starting with
`markdown-table-pivot 1`, followed by `shape <markdown|csv|tsv>`, `ok <1|0>`,
`message <text>`, `rows <N>`, `N` CSV-encoded table rows, `before <M>`,
`M` CSV-encoded undo rows (each capped at 200 rows), and a final
`game <level> <score> <lives> <tries> <status> <hints> <streak> <pick>`
line. Idle snapshots keep that exact legacy form; a non-idle game line
carries an extra checksum word, and `restore` also checks that the game
fields describe a state real play can reach (score bounded by rounds
cleared, lives/tries/streak agreeing with the status), so a typed or
tampered game segment is rejected. Legacy snapshots with no game line
restore idle. Otherwise `restore` checks that re-encoding matches the
input byte for byte and falls back to `init(0)`.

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
`core/App.roc` contains 57 `expect` checks):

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
round (two in rounds 7-8), three lives a campaign, streaks raise the
award, and one `hint` per round shaves `10 + 5 * round` points off the
award (repeats are free but add nothing; the award never drops below
10, so a hint is never free even at score 0). Commands are
case-insensitive and take no extra words (`reset now`, `hint please`
and `guess 4 5` change nothing); a non-numeric or oversized guess is
refused without using a try. The tool pauses while a round is live -
including `reset` and `example`, which would otherwise wipe the
campaign or hand over an answer - and after a win, loss or retirement
they clear/load the table without wiping the banked score. `score`
shows progress, `quit` mid-round retires the campaign with its score
and grade kept (it never resumes, so the tool cannot be used as an
oracle between quit and play), and `next` after a win starts a harder
set with one fewer life, while `next` after a loss or retirement
retries at full lives; neither banks score into the new set. The seed
sets the starting pick. Declared Play/Guess/Hint/+ pick/- pick/Next/
Quit buttons drive the same commands from the default-controls deck,
auto text box, or Quake terminal. Challenge state persists in
snapshots; legacy snapshots restore idle.
