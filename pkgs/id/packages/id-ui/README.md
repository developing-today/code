# id-ui

Typed semantic UI value contracts.

[package.roc](package.roc) exports `EmbedSlot`, `FocusRing`, `Viewport`, `SplitPane` and `FocusTrap`, depending on `layout` ([../id-layout/package.roc](../id-layout/package.roc)).

## Modules

### `EmbedSlot` ([EmbedSlot.roc](EmbedSlot.roc))

Closed embed kind plus layout-aligned slot mode for semantic UI, lowering typed embed descriptions into the `Ui.EmbedSlotSpec` semantic wire shape.

- **Nominal types**:
  - `Kind := [App, Wasm].{}`
    - `Kind.to_str : Kind -> Str` — Lowers `App` to `"app"` and `Wasm` to `"wasm"`.
    - `Kind.is_eq : Kind, Kind -> Bool` — Equality check between two `Kind` values.
    - `Kind.from_str : Str -> Try(Kind, [UnknownKind])` — Parses `"app"` to `Ok(App)` and `"wasm"` to `Ok(Wasm)`, returning `Err(UnknownKind)` for any other string.
- **Type aliases**:
  - `Spec : { kind : Kind, app_id : Str, slot : Str, mode : Layout.EmbedMode, src : Str, caps : List(Str), fallback : Str }`
  - `Wire : { kind : Str, app_id : Str, slot : Str, mode : Str, src : Str, caps : List(Str), fallback : Str }`
- **Functions**:
  - `to_wire : Spec -> Wire` — Lowers `Spec` to `Wire` using `kind.to_str()` and `mode.to_str()`.
  - `is_app : Spec -> Bool` — Returns `Bool.True` when `spec.kind` is `Kind.App`.
  - `is_wasm : Spec -> Bool` — Returns `Bool.True` when `spec.kind` is `Kind.Wasm`.
  - `has_cap : Spec, Str -> Bool` — Returns `Bool.True` when `spec.caps` contains the requested capability string.
  - `has_fallback : Spec -> Bool` — Returns `Bool.True` when `spec.fallback` is non-empty.
  - `from_wire : Wire -> Try(Spec, [UnknownKind, UnknownMode])` — Parses a `Wire` record back into a typed `Spec`, validating `kind` (`"app"` / `"wasm"`) and `mode` (`"embed"` / `"integrate"`).
  - `with_fallback : Spec, Str -> Spec` — Returns a copy of `spec` with its `fallback` field updated.
  - `with_cap : Spec, Str -> Spec` — Idempotently adds a non-empty capability string to `spec.caps`.
  - `without_cap : Spec, Str -> Spec` — Removes any matching capability string from `spec.caps`.
  - `is_valid : Spec -> Bool` — Returns `Bool.True` when `spec.app_id` and `spec.slot` are non-empty, and `spec.src` is also non-empty for `Kind.Wasm`.

### `FocusRing` ([FocusRing.roc](FocusRing.roc))

Pure keyboard, gamepad, and accessibility focus-traversal ring portable across desktop, web, Android, and TUI.

- **Types**: `Item`, `State`.
- **Functions**: `init`, `len`, `enabled_count`, `current`, `clear_focus`, `is_enabled`, `focus_id`, `next`, `prev`, `set_enabled`.

### `Viewport` ([Viewport.roc](Viewport.roc))

Pure cross-platform responsive viewport breakpoints (`600`, `840`, `1200` dp/px) and saturating scroll-window geometry.

- **Types**: `ScrollWindow`, `VisibleRange`.
- **Functions**: `classify_width`, `columns_for_width`, `gutter_for_width`, `max_scroll`, `clamp_scroll`, `scroll_progress_bps`, `visible_range`, `is_item_visible`.

### `SplitPane` ([SplitPane.roc](SplitPane.roc))

Pure cross-platform adaptive split-pane and master-detail divider geometry with divider thickness accounting and single-pane collapse on narrow viewports.

- **Types**: `Config`.
- **Functions**: `layout_mode`, `clamp_primary`, `primary_size`, `secondary_size`, `resize`, `snap_ratio_bps`, `toggle_collapse`.

### `FocusTrap` ([FocusTrap.roc](FocusTrap.roc))

Pure modal and dialog focus-trap state machine with return-focus restoration across platforms.

- **Types**:
  - `TrapState : { active : Bool, slot_count : U64, current_slot : U64, return_slot : U64 }`
  - `Release : { state : TrapState, restore_slot : U64 }`
- **Functions**:
  - `create : U64 -> Try(TrapState, [ZeroSlots])` — Creates an inactive focus trap over `slot_count` modal slots, returning `Err(ZeroSlots)` when `slot_count == 0`.
  - `activate : TrapState, U64 -> TrapState` — Activates the trap, records `return_slot`, and focuses modal slot `0`.
  - `deactivate : TrapState -> Release` — Deactivates the trap, resets `current_slot` to `0`, and returns `{ state, restore_slot }` with the saved `return_slot`.
  - `step_next : TrapState -> TrapState` — Advances focus to the next modal slot, wrapping from `slot_count - 1` to `0` (no-op when inactive or `slot_count == 0`).
  - `step_prev : TrapState -> TrapState` — Moves focus to the previous modal slot, wrapping from `0` to `slot_count - 1` (no-op when inactive or `slot_count == 0`).
  - `focus_slot : TrapState, U64 -> Try(TrapState, [Inactive, OutOfBounds])` — Focuses a specific modal slot index while active, returning `Err(Inactive)` when inactive or `Err(OutOfBounds)` when `slot >= slot_count`.
  - `is_active : TrapState -> Bool` — Returns whether the focus trap is currently active.
  - `active_slot : TrapState -> Try(U64, [Inactive])` — Returns `Ok(current_slot)` when active, or `Err(Inactive)` otherwise.

## Verification

Run with the repository-pinned Roc compiler on Fleet:

```sh
roc test pkgs/id/packages/id-ui/package.roc
roc test pkgs/id/packages/id-ui/tests/package.roc
```

The [test manifest](tests/package.roc) aliases `ui: "../package.roc"` and
`layout: "../../id-layout/package.roc"` and runs [Consumer](tests/Consumer.roc)
(15 `expect` assertions exercising the exported contracts including zero-slot
refusal and focus restoration) and [FocusRing0014z](tests/FocusRing0014z.roc)
(3 `expect` assertions for public focus-ring navigation checks) — 18 consumer
assertions alongside 40 inline `expect` assertions across [EmbedSlot.roc](EmbedSlot.roc) (5),
[FocusRing.roc](FocusRing.roc) (3), [Viewport.roc](Viewport.roc) (18),
[SplitPane.roc](SplitPane.roc) (11), and [FocusTrap.roc](FocusTrap.roc) (3), for 58 total.

## Scheduled CI & Fleet Registry

Automated checks and scheduled runs covering `pkgs/id` packages are tracked in
the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
