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

expect Commands.read(" add  2 ", 160) == Submit(["add", "2"])
expect Commands.read("?", 160) == Help
expect Commands.read("re\nset", 160) == Multiline
expect Panel.text(data) == "Count\n2\nAdded"
expect Str.contains(Panel.with_help(data, "Try two"), "How to use")
```

## Commands

Use `Commands.read(raw, 160)` for an input field or a terminal line. It checks
the raw UTF-8 byte budget first, counting a final LF or CRLF. Embedded line
breaks and a bare CR produce `Multiline`. Show `Commands.multiline_message`
and preserve the current state for this case. Handle `TooLong` separately.

After terminal sanitization and trimming, the whole line `help` or `?` gives
`Help`. Return usage instructions without changing the user's inputs.
`example` and `reset` produce `Example` and `Reset`. Other text is split on
runs of spaces without quoting. Empty input produces `Submit([])`. Check
the argument count before treating `Commands.arg` as a required value.

The original `Commands.parse` remains available for hosts that already enforce
a single line. It delivers help as ordinary words and removes line breaks
during sanitization, so use `read` for pasted input.

## Results

`Panel.render` accepts a custom action list. `Panel.standard` supplies example
and reset. `Panel.with_help` starts with those two actions and adds **How to
use** when there are results or an error. Handle its `help` action via
`Commands.read`.

On failure, set `ok` to false, put the correction in `message` and retain
the previous result in `lines`. The semantic panel and `Panel.text` show the
error first and label any previous result. `Panel.records` keeps the original
field values in JSON and returns an empty object if encoding fails.

Use `Panel.editable_records(data, entry)` to add a single input field.
For example, pass `{ label: "Draft", verb: "set", submit: "Save", limit: 120,
value: draft }` as the entry. A host can display the label, current value
and submit button from the `input` object and send `set` followed by a
space and the new text. The numeric limit counts UTF-8 bytes of the value.
Still validate the command and the value in the update loop.

Run `roc test tests/package.roc` from the package folder with the pinned compiler.

## Settings and RunEnvelope

- `Commands.parse_host_control` decodes unified `pause`, `resume`, `next_tick`, `restart [seed]`, `tick [dt]`, `frame ...`, and `settings ...` commands from plain lines or JSON control objects.
- `Settings` validates declarative schemas (`BoolField`, `IntRangeField`, `EnumField`, `TextField`), applies JSON or `key=value` patches, and computes normalized `compute_cohort` keys excluding cosmetic fields.
- `RunEnvelope` encodes `id.run/v1` metadata, `app_result` (gating `next_tick_assisted`, `adjusted`, `offline`, and excluding `pool` / `super-backroom-pool` without touching `pool-chemistry`), `wants` subscriptions, and total `id.snapshot/v1` envelopes.
