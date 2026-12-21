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
value used. A table holds up to 200 rows of 30 cells.
