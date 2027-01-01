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

| Command                                        | What it does                                                                                                                                         |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `row <cells>`                                  | Add a row. A line with a tab is TSV, one starting with `\|` is a Markdown row, anything else is CSV with `"` quoting. The first row is the header.   |
| `transpose`                                    | Swap rows and columns, header included.                                                                                                              |
| `pivot <group> <value> [sum\|count\|min\|max]` | One row per distinct group value, in first-seen order. Columns go by header name (any case) or by number from 1.                                     |
| `sort <column> [asc\|desc]`                    | Sort the data rows. A column of numbers sorts as numbers, anything else as text ignoring case. Empty cells go last and ties keep their order.        |
| `as markdown\|csv\|tsv`                        | Choose how the table is shown.                                                                                                                       |
| `undo`, `clear`                                | Undo the last change (again to redo it), or empty the table.                                                                                         |
| `example`, `help`, `reset`                     | The worked example, the help line, and clearing the table (challenge score is kept; both pause mid-round; `undo` afterwards brings your table back). |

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
line. Idle snapshots at the default variant/tier keep that exact legacy
form; a non-idle game line carries an extra checksum word, and a
non-default variant/tier adds two words before that checksum (omitted
at defaults, so legacy bytes are unchanged). `restore` also checks
that the game fields describe a state real play can reach (score
bounded by rounds cleared and the tier maximum, lives/tries/streak/
hints agreeing with the status) and that both tables are rectangular
with at most 30 cells a row, so a typed or tampered segment is
rejected. Legacy snapshots with no game line restore idle. Otherwise
`restore` checks that re-encoding matches the input byte for byte and
falls back to `init(0)`.

## Manifest and capabilities

In `app.toml`, `markdown-table-pivot` declares `primary_genre = "productivity"`,
`genres = ["productivity", "dev-tool"]`, `route = "/markdown-table-pivot"`
(`mode = "adapter"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio",
"roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "semantic"`, `line_mode = true`,
`wasm_bundle = "web/markdown-table-pivot-web.wasm"`, `purity = "pure"`, and
`permissions = []`. `core/App.roc:65` returns `wants = |_model| "{}"` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Build and test

From the repository root (remote CI is the supported verification path;
`core/App.roc` contains 68 `expect` checks):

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
number; `+`/`-`/`up`/`down` moves the pick, `guess` commits it, so a
button-only win and loss are both reachable), three tries a round (two
in rounds 7-8), three lives a campaign, streaks raise the award, and
one `hint` per round shaves `10 + 5 * round` points off the award
(repeats are free but add nothing; hints name the method only, never
the round's arithmetic; the award never drops below 10, so a hint is
never free even at score 0). The seed picks one of five number
variants (variant 0 is the original set, whose round 2 matches the
worked example above); losing a life, restarting after a win, loss or
retirement, and quitting a finished campaign all rotate to fresh
numbers, so memorised or revealed answers cannot farm the next
attempt. Grades are a percentage of the tier's perfect-play maximum:
S needs a win at 90% or better (hinting every round already forfeits
it), and a loss or retirement caps at A however much was banked.
Commands are case-insensitive and take no extra words (`reset now`,
`reset<TAB>junk`, `hint please` and `guess 4 5` change nothing); a
non-numeric or oversized guess is refused without using a try. The
tool pauses while a round is live - including `reset` and `example`,
which would otherwise wipe the campaign or hand over an answer - and
after a win, loss or retirement they clear/load the table without
wiping the banked score (`undo` then brings your table back). `score`
shows progress, `quit` mid-round retires the campaign with its score
and grade kept (it never resumes, so the tool cannot be used as an
oracle between quit and play), and `next` after a win starts a harder
tier (one fewer life, from the third tier one fewer try a round, +25
points a round a tier) with fresh numbers, while `next` after a loss
or retirement retries at full lives with fresh numbers; neither banks
score into the new set. The seed also sets the starting pick. Each
state shows a verbatim `Buttons: [cmd] ...` row of the exact commands
live in that state (the hint button disappears once used), and the
declared panel actions match it, so the default-controls deck, auto
text box, or Quake terminal all drive the same parser. Challenge
state persists in snapshots; legacy snapshots restore idle.

## Related CI Schedules & Registry

Nightly validation for `pkgs/id` (including the authored ID app transcript oracles
in `guard` and the full `pkgs/id` flake check) runs via
[`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
(`41 8 * * *` daily 08:41 UTC + `workflow_dispatch`, 10–360 min per-job timeout).
The canonical inventory of repository and fleet schedules is maintained in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
(`#17379`).

## Host ABI & Platform Contracts

This app targets the three canonical Roc platform bindings documented in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md):

- **World platform (`program/main.roc`)**: exports `App.program` for the `roc-world` host contract (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `default_surface = "semantic"`, `line_mode = true`).
- **Web WASM adapter (`web/main.roc`)**: exports `App.program` for `roc-web-wasm` (`route = "/markdown-table-pivot"`, `mode = "adapter"`, `wasm_bundle = "web/markdown-table-pivot-web.wasm"`).
- **Stdio host (`stdio/main.roc`)**: exports `App.stdio_program` for `roc-stdio` line-mode terminals (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` share the same semantic surface).
- **Capabilities & purity**: `app.toml` declares `purity = "pure"` and `permissions = []`, matching `core/App.roc:65` (`wants = |_model| "{}"` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); no host capability requests).

## Manifest Drift Audit

Audited at base `58b2d057cf64432fa8e895a26e384307ca784051` (run `20270101-230000z`, model `Gemini`, `2027-01-01T23:00:00Z` / `2027-01-01T17:00:00-06:00`, seed `Gemini|2027-01-01T23:00:00Z|2027-01-01T17:00:00-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "markdown-table-pivot"`, `name = "Markdown Table & CSV Pivot"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/markdown-table-pivot"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/markdown-table-pivot-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 65-65); **68** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
