# id-ui

Typed semantic UI value contracts.

`package.roc` exports one module: `EmbedSlot`, depending on `layout` (`../id-layout/package.roc`).

## Module

### `EmbedSlot` (`EmbedSlot.roc`)

Closed embed kind plus layout-aligned slot mode for semantic UI, lowering typed embed descriptions into the `Ui.EmbedSlotSpec` semantic wire shape.

- **Nominal types**:
  - `Kind := [App, Wasm].{}`
    - `Kind.to_str : Kind -> Str` — Lowers `App` to `"app"` and `Wasm` to `"wasm"`.
- **Type aliases**:
  - `Spec : { kind : Kind, app_id : Str, slot : Str, mode : Layout.EmbedMode, src : Str, caps : List(Str), fallback : Str }`
  - `Wire : { kind : Str, app_id : Str, slot : Str, mode : Str, src : Str, caps : List(Str), fallback : Str }`
- **Functions**:
  - `to_wire : Spec -> Wire` — Lowers `Spec` to `Wire` using `kind.to_str()` and `mode.to_str()`.

## Verification

Consumer tests live under `tests/` (`Consumer.roc`, `package.roc`).
