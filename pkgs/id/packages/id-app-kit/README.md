# ID app kit

Use a single update loop and results model with the terminal, semantic UI and
records consumers. The kit composes `id-foundation` and the pure `Line`, `Ui`
and `RocJson` modules. There are no host imports. For a complete editable core,
see [Draft Pad](https://github.com/developing-today/code/blob/main/pkgs/id/examples/roc-kit-starter/core/App.roc) in the ID source tree.

```roc
import kit.Commands
import kit.Panel

data : Panel.Data
data = { app_id: "count", title: "Count", lines: ["2"], ok: Bool.True, message: "Added" }

expect Commands.parse(" add  2 ", 160) == Submit(["add", "2"])
expect Panel.text(data) == "Count\n2\nAdded"
expect Str.contains(Panel.standard(data, "Try two"), "Try two")
```

- `Commands.parse` checks raw UTF-8 length, sanitizes terminal input, trims
  whitespace and recognizes whole-line `reset` and `example`. Other text is
  split on runs of spaces, without quoting. Empty input produces `Submit([])`.
  Check the argument count before treating `Commands.arg` as a required value.
- `Panel.render` takes a list of actions. `Panel.standard` supplies example and
  reset actions. Both emit the ID semantic UI schema. `Panel.text` returns
  formatted terminal lines. `Panel.records` retains original field values
  in JSON and uses the existing empty-object fallback on encoding failure.

Run `roc test tests/package.roc` from the package folder with the pinned compiler.
