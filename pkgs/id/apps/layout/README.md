# Layout (Pure Embed-Only Recursive Meta-App)

`layout` is the strictly **Pure** workspace compositor for `id`. It uses
`pkgs/id/packages/id-layout` (`Layout`) to manage recursive `Split`, `Grid`,
`SidePanel`, and `Tabs` trees across all 12 built-in presets, responsive
`XL`/`LG`/`MD`/`SM` multi-page breakpoint splitting, and opaque `Embed` slots
that keep background child sessions alive across preset and viewport switches.

## Purity Guarantee

- `program/main.roc` compiles against `pkgs/id/examples/roc-world/platform-pure.roc`
  so `RocCap` and `plaza_wants` are omitted at compile time.
- `web/main.roc` compiles against `roc-web-wasm` with pure empty `wants` (`"{}"`).
- Embedded child apps occupy opaque `Embed` slots (`mode = "embed"`), keeping
  the Layout host strictly Pure even when hosting impure child apps.

## Declared Platforms & Permissions

`app.toml` declares all eight supported platforms (`roc-world`, `roc-web-wasm`,
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`),
`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/layout-web.wasm"`,
`purity = "pure"`, `default_composition_mode = "embed"`, and
`permissions = ["layout.self"]`.

## Commands (WASM & `roc-stdio`)

- `preset <name>` / `preset:<name>` — switch to any of the 12 presets
  (`single`, `split_v`, `split_h`, `quarters`, `thirds_v`, `thirds_h`, `1m3`,
  `2m3`, `side_panel`, `multi_side_panel`, `tabbed`, `id_default_home`)
- `assign <slot_id> <app_id>` — assign an app into an opaque `Embed` slot
- `nest <slot_id> <preset>` — recursively nest a preset inside `slot_id`
- `breakpoint <xl|lg|md|sm>` / `resize <w> <h>` — apply responsive page splitting
- `page <idx>` / `next_page` / `prev_page` — switch workspace page
- `focus <slot_id>` — focus a slot
- `sessions` / `presets` / `status` / `step` — inspect live & background sessions
