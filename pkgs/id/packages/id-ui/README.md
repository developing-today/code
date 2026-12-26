# id-ui

Typed semantic UI value contracts.

`package.roc` exports one module: `EmbedSlot`, depending on `layout` (`../id-layout/package.roc`).

## Module

### `EmbedSlot` (`EmbedSlot.roc`)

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

## Verification

Consumer tests live under `tests/` (`Consumer.roc`, `package.roc`).
