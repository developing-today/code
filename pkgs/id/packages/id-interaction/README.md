# ID interaction

Use the same form and list behavior in a terminal, web view, desktop UI or headless
transcript. The host decodes native events, sets input limits and renders the resulting
state. No dependencies, effects or platform handles are required.

A sibling package can declare `interaction: "../id-interaction/package.roc"`.
Import only the modules you need.

```roc
import interaction.Form
import interaction.Validate
import interaction.Page

entries : List(Form.Entry)
entries = [{ name: "page", value: Text("02") }]

expect match Form.text(entries, "page") {
    Err(_) => Bool.False
    Ok(raw) => match Validate.natural(raw, 0, 99) {
        Err(_) => Bool.False
        Ok(number) => match Page.window(10, 4, number) {
            Ok(view) => view.start == 8 and view.end == 10
            Err(_) => Bool.False
        }
    }
}
```

## Contracts

- **Form** accepts ordered entries, including nontext values. Preserve repeated names
  in the adapter. `text` requires exactly one text value and accepts empty text,
  while `optional_text` returns `Present(Str)` or `Absent`. `failures` walks a schema
  in declaration order, scanning entries once per name. Nontext values are errors and
  duplicates take priority. Unknown fields are ignored. Also exposes `is_valid`,
  `present_count`, `has_field`, and `has_text`.
- **Validate** preserves text exactly. `required` checks a UTF-8 byte limit before
  rejecting empty or ASCII-blank input. `natural` accepts one or more ASCII digits
  within inclusive U64 bounds, including leading zeros (`natural_with_limit` adds a
  UTF-8 byte cap returning `TooLong`). It checks the bounds first, then syntax, then
  range before each arithmetic operation.
- **Focus** (`reconcile`, `move`, `focus_at`, `first_enabled`, `last_enabled`,
  `is_focused`, `is_at`, `enabled_count`, `has_enabled`) takes a list of enabled
  flags, a cursor (`None` or `At(index)`), a movement and a wrap flag. Map Tab and
  Shift+Tab to `Next` and `Previous`, or choose `First` and `Last` directly. With
  wrapping off the cursor stays at an enabled edge. No enabled target and no enabled
  current control gives `None`.
- **Selection** uses zero-based rows. Start with `Empty`. Pass `Bool.True` as
  the last argument of `pick` for a range extension. Out-of-list picks only
  reconcile the existing selection. `resize` clamps both endpoints after a
  deletion and clears the selection on an empty list; `after_remove`,
  `after_remove_range`, and `after_insert_range` adjust selections across edits.
  `bounds` returns a half-open interval, with [0, 0) for an empty selection. Also
  exposes `select_all`, `count`, `contains`, and `collapse` (`ToStart`, `ToEnd`,
  `ToAnchor`, `ToCursor`).
- **Page** returns half-open offsets and zero-based page numbers. `window` clamps
  outdated page numbers, `reveal` finds the page for a row index, and `reflow`
  preserves focus across page-size changes (plus `count`, `has_prev`, `has_next`,
  and `contains`). Zero page size produces `Err(ZeroSize)`. Empty lists have zero
  pages and offsets. Both page calculation and selection use constant space even for
  U64-sized lists.

For a virtual list, call `Selection.after_remove` with the **old** total
and deleted index. If the returned selection is nonempty, pass its cursor
and the **new** total to `Page.reveal`. This preserves a backwards range's
anchor and keeps the cursor visible when a final page disappears.

The importing test package exercises the public API with `roc test
pkgs/id/packages/id-interaction/tests/package.roc` on the repository's remote runner.
