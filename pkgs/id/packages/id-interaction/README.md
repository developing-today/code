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
  duplicates take priority. Unknown fields are ignored. Also exposes `text_or`, `all_texts`, `field_names`, `distinct_field_names`,
  `duplicate_fields`, `non_text_fields`, `unexpected_fields`, `has_unexpected_fields`,
  `failure_count`, `is_valid`, `present_count`, `has_field`, `has_text`,
  `is_missing`, `is_duplicate`, and `is_not_text`.
- **Validate** preserves text exactly. `required` checks a UTF-8 byte limit before
  rejecting empty or ASCII-blank input. `natural` accepts one or more ASCII digits
  within inclusive U64 bounds, including leading zeros (`natural_with_limit` adds a
  UTF-8 byte cap returning `TooLong`). It checks the bounds first, then syntax, then
  range before each arithmetic operation. Also exposes `is_blank`,
  `bounded_text` (`InvalidBounds`, `TooShort`, `TooLong`, `Blank`),
  `ascii_token` (`TooLong`, `Blank`, `InvalidChar`), and `one_of`
  (`NotAllowed`).
- **Focus** (`reconcile`, `move`, `next`, `previous`, `focus_at`,
  `first_enabled`, `last_enabled`, `is_focused`, `is_at`, `is_valid_cursor`,
  `enabled_count`, `disabled_count`, `has_enabled`, `all_enabled`,
  `all_disabled`, `can_move_next`, `can_move_previous`, `enabled_indices`,
  `nth_enabled`, `position_in_enabled`, `ensure_focused`, `focus_or_first`,
  `focus_or_last`, `is_first_enabled`, `is_last_enabled`)
  takes a list of enabled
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
  exposes `select_all`, `is_empty`, `is_single`, `is_all`, `count`,
  `contains`, `is_reversed` (true when `cursor < anchor`), `cursor_row`
  and `anchor_row` (returning `Try(U64, [Empty])`), `step` and `step_by`
  (clamped `Up`/`Down` cursor stepping by 1 or `delta` rows with an
  `extend` flag), `jump` (`ToStart`/`ToEnd` edge jump with an `extend`
  flag), `toggle` (single-row toggle), `flip` (swaps normalized `anchor`
  and `cursor`), `collapse` (`ToStart`, `ToEnd`, `ToAnchor`, `ToCursor`),
  `collapse_to_cursor`, `collapse_to_anchor`, `from_bounds` (constructs a forward selection for half-open `[start, end)` clamped to `total`, or `Empty`), `first_row` and `last_row` (`Try(U64, [Empty])`), `is_multi` (two or more rows), `select_single`, `extend_to` (Shift+Click extension preserving anchor), `shift` (translates span up/down by `delta` clamped to `[0, total - 1]`), `expand_by` (expands outward by `delta` on both ends while preserving direction), `contains_range` (checks full coverage of `[start, end)`), `intersects` (half-open `[start, end)` overlap check), `intersection_bounds` (half-open intersection with `[start, end)`), and `normalize_direction` (reorients an active selection so `anchor <= cursor` while preserving the covered span).
- **Page** returns half-open offsets and zero-based page numbers. `window` clamps
  outdated page numbers, `reveal` finds the page for a row index, and `reflow`
  preserves focus across page-size changes (plus `count`, `is_empty`,
  `first`, `last`, `has_prev`, `has_next`, `prev`, `next`, `advance_by`,
  `retreat_by`, `contains`, `page_of` returning `Try(U64, [ZeroSize, OutOfRange])`,
  `local_index` / `global_index` returning `OutOfWindow`, `page_count` (`Try(U64, [ZeroSize])`), `remaining_pages` (pages strictly following this window), `rows_before`, `rows_after` (rows in `total` strictly after `end`), `is_first`, `is_last`, `is_single_page`, `is_full`, `first_row`, `last_row`, `clamp_row`, `prev_row`, `next_row` (each returning `Try(U64, [EmptyWindow])`), `contains_range`, `overlaps_range`, and `page_progress_permille` (`0..=1000`, `1000` when empty)). Zero page size produces `Err(ZeroSize)`. Empty lists have zero
  pages and offsets. Both page calculation and selection use constant space even for
  U64-sized lists.

For a virtual list, call `Selection.after_remove` with the **old** total
and deleted index. If the returned selection is nonempty, pass its cursor
and the **new** total to `Page.reveal`. This preserves a backwards range's
anchor and keeps the cursor visible when a final page disappears.

## Exported Types

- **`Form`**: `Entry`, `Failure`.
- **`Selection`**: `Range`, `Bounds`.
- **`Page`**: `Window`.
- **`Toast`**: `Severity` (`Info`, `Success`, `Warning`, `Error`), `Item`, `Queue`; bounded FIFO notification queue with `init` (`InvalidCapacity`), `push` (`EmptyMessage`, `Exhausted`), `dismiss`, `dismiss_all`, `prune_expired`, `count`, `is_empty`, `has_severity`, and `next_expiry_ms` (`NoneScheduled`).
- **`Shortcut`**: platform-neutral keyboard shortcut normalization, matching, and labels; types `Modifiers`, `Chord`, and `Platform` (`Mac`, `Other`); presets `none`, `primary_only`, `primary_shift`; helpers `normalize_key`, `chord` (`Try(Chord, [EmptyKey])`), `matches`, `conflicts`, `has_modifier`, and `format_label` (`Cmd+`/`Opt+` on `Mac`, `Ctrl+`/`Alt+` on `Other`).
- **`Filter`**: ASCII case-insensitive substring and multi-token list filtering with `query_tokens`, `starts_with_ci`, `ends_with_ci`, `contains_ci`, `matches_query`, `matching_indices`, `match_count`, `first_match` (`Try(U64, [NoMatch])`), and `filter_items`.
- **`Pagination`**: 1-indexed pager state with `new` (`InvalidPageSize`), `total_pages`, `offset`, `item_count_on_page`, `has_prev`, `has_next`, `go_to_page`, `next_page`, `prev_page`, `with_total_items`, and `page_window` (`{ start_page, end_page }`).
- **`ScrollAnchor`**: deterministic scroll viewport and item-reveal anchor calculator (`State`); `init` (`Try(State, [InvalidViewport])`), `max_offset`, `scroll_to`, `scroll_down`, `scroll_up`, `is_at_top`, `is_at_bottom`, `is_near_bottom`, `reveal_item`, and `progress_bps` (`0..10_000`; `10_000` when content fits).
- **`StepFlow`**: multi-step wizard and onboarding flow state machine (`State`); `init` (`Try(State, [EmptyFlow])`), `is_first`, `is_last`, `can_jump_to`, `next`, `prev`, `jump_to` (`Try(State, [StepLocked])`), `progress_bps` (`0..10_000`), and `format_step` (1-based `"current / total"` indicator).
- **`SplitPane`**: resizable split-pane layout state (`State`) tracked in basis points (`0..=10_000`) with `init`, `set_ratio`, `grow`, `shrink`, `toggle_collapsed`, `effective_ratio_bps`, `primary_px`, and `secondary_px`.
- **`DragThreshold`**: pointer and touch drag hysteresis recognizer (`State`) with sticky Manhattan slop latching via `init`, `manhattan_distance`, `chebyshev_distance`, `is_dragging`, `update`, and `reset`.
- **`LongPress`**: hold-duration gesture recognizer (`Status`: `Armed`, `Triggered`, `Cancelled`; `State`) with Manhattan slop cancellation via `init`, `is_triggered`, `is_cancelled`, `remaining_ms`, `move`, `tick`, and `cancel`.
- **`DoubleTap`**: double-tap recognizer (`Status`: `Idle`, `Armed`, `Triggered`; `State`) with `max_gap_ms` window and Manhattan proximity checks via `init`, `is_armed`, `is_triggered`, `reset`, and `tap`.
- **`SwipeGesture`**: directional swipe classifier (`Config`, `Direction`: `None`, `Left`, `Right`, `Up`, `Down`) with `init` (`Try(Config, [InvalidConfig])`), `classify`, `is_horizontal`, and `is_vertical`.
- **`PinchZoom`**: integer basis-point zoom helper (`Bounds`, `10000` = `1.00x`) with `init` (`Try(Bounds, [InvalidBounds])`), `clamp`, `apply_ratio`, `step_in`, `step_out`, and `is_default`.
- **`HoverDelay`**: tooltip and popover open/close debounce state machine (`Config`, `Phase`: `Hidden`, `PendingOpen`, `Visible`, `PendingClose`, `State`) with `max_delay_ms`, `init`, `idle`, `is_visible`, `is_pending_open`, `is_pending_close`, `pointer_enter`, `pointer_leave`, `tick`, and `dismiss`.
- **`KeyRepeat`**: keyboard and D-pad auto-repeat scheduler (`Config`, `State`, `TickResult`) with `init` (`Try(Config, [InvalidConfig])`), `idle`, `is_held`, `press`, `release`, and `tick`.
- **`CaretClamp`**: underflow-free text caret and directional selection range math (`Caret`) with `collapsed`, `range`, `clamp_to_length`, `selection_start`, `selection_end`, `selection_len`, `is_collapsed`, `collapse_to_start`, `collapse_to_end`, `move_left`, `move_right`, and `extend_right`.
- **`KineticScroll`**: integer-math momentum scroll integrator (`Direction`: `Forward`, `Backward`; `State`) with `init` (`Try(State, [InvalidScroll])`), `is_resting`, `fling`, `stop`, and `step`.
- **`SnapGrid`**: 1D/2D magnetic snap-to-grid calculator (`Config`, `AxisSnap`, `PointSnap`) with `init` (`Try(Config, [InvalidGrid])`), `cell_origin`, `nearest_line`, `distance_to_line`, `snap_axis`, and `snap_point`.
- **`ViewportScroll`**: 1D viewport scroll-offset and minimal reveal arithmetic (`State`) with `max_offset`, `clamp_offset`, `init`, `offset`, `is_at_start`, `is_at_end`, `scroll_by`, `reveal_range`, and `resize`.

The importing test package exercises the public API with `roc test
pkgs/id/packages/id-interaction/tests/package.roc` on the repository's remote runner.
