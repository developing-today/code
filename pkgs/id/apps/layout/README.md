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

`app.toml` declares:

- **Identity & genres**: `id = "layout"`, `name = "Layout"`, `version = "0.1.0"`,
  `primary_genre = "productivity"`, `genres = ["productivity", "utility"]`
- **Program & web interface**: `[program]` (`kind = "roc-world"`, `source = "program/"`),
  `[interfaces.web]` (`mode = "adapter"`, `route = "/layout"`),
  `wasm_bundle = "web/layout-web.wasm"`
- **Platforms (8)**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`,
  `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`,
  `line_mode = true`)
- **Purity & permissions**: `purity = "pure"` (in both `[app]` and `[platforms]`),
  `default_composition_mode = "embed"`, `permissions = ["layout.self"]`

> **Spec-vs-manifest note:** `core/App.roc` (`wants = |_model| "{}"` at lines 122–123)
> and `program/main.roc` (`App.program_pure` against
> `../../examples/roc-world/platform-pure.roc`) emit zero capability requests at runtime,
> whereas `app.toml` declares `permissions = ["layout.self"]` alongside `purity = "pure"`.
> In [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), `layout.self` is a
> `Request` capability while pure layout helpers live under the `LayoutPure` platform
> module. See [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and
> [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) for the host ABI contracts.

## Commands (WASM & `roc-stdio`)

- `preset <name>` / `preset:<name>` — switch to any of the 12 presets
  (`single`, `split_v`, `split_h`, `quarters`, `thirds_v`, `thirds_h`, `1m3`,
  `2m3`, `side_panel`, `multi_side_panel`, `tabbed`, `id_default_home`)
- `assign <slot_id> <app_id>` / `assign:<slot_id>:<app_id>` / `launch <slot_id> <app_id>` — assign an app into an opaque `Embed` slot
- `nest <slot_id> <preset>` / `nest:<slot_id>:<preset>` — recursively nest a preset inside `slot_id`
- `breakpoint <xl|lg|md|sm>` / `bp <xl|lg|md|sm>` / `resize <w> <h>` — apply responsive page splitting
- `page <idx>` / `next_page` / `prev_page` — switch workspace page
- `focus <slot_id>` — focus a slot
- `sessions` / `presets` / `status` / `step` — inspect live & background sessions
- `challenge` / `answer <n>` (or a bare number) / `hint` / `next` / `help` — arcade challenge (below)

## Arcade Challenge

`challenge` starts 5 escalating rounds of deterministic questions about the
built-in layout described in each prompt (preset slot counts, the 12-preset
list, `sm` page splitting, nesting); answers are computed in code from the
`Layout` presets. Set 1 answers are 4, 5, 12, 9, 17; set 2 answers are
7, 8, 9, 17, 20; set 3+ answers are 12, 14, 7, 8, 43. Each round allows
3 tries and scores 100/60/30 by try plus a streak bonus of 10 per
consecutive correct round already in the streak; `hint` costs 25 points
(once per round) and gives a range plus a first step. Reaching the
300-point goal by the end of round 5 shows the WIN banner (otherwise LOSE)
with `Grade: X` in the stdio reply; the last try and a short final round
raise DANGER. `next` banks a finished set's score and starts a harder set.
The view and stdio both carry the `[Challenge] [Hint] [Next] [Help]` button
row and a goal/score/banked/round/tries/streak HUD. Challenge state is
presenter state only — it changes no preset, tree, breakpoint, page, or
session — and snapshots taken before a challenge starts keep the legacy
form with no challenge keys, restoring with the challenge inactive.

## Host ABI & Build Targets

- **Entrypoints:**
  - `program/main.roc` binds `App.program_pure` against `../../examples/roc-world/platform-pure.roc` ([`roc-world/ABI.md`](../../examples/roc-world/ABI.md)); `program/build.sh` builds `layout.wasm` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
  - `web/main.roc` binds `App.program` against `../../examples/roc-web-wasm/platform.roc` ([`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)); `web/build.sh` builds `layout-web.wasm` with the same WASM pipeline plus `wasm_size_budget layout layout-web.wasm`.
  - `stdio/main.roc` binds `App.stdio_program` against `../../examples/roc-stdio/platform.roc`; `stdio/build.sh` builds `layout-stdio` (`--target=x64musl`).

## Build & Test

`core/App.roc` defines 10 inline `expect` tests. From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/layout/core/main.roc
bash apps/layout/program/build.sh
bash apps/layout/web/build.sh
bash apps/layout/stdio/build.sh
```

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)

### Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/layout/app.toml`, `core/App.roc` (1,510 lines, 10 inline `expect` checks at `L1349-1493`), and platform build scripts (`base_sha` `64b3b218a72b36d1a400b927aca289359f1d7169`, 0 new code-level drift; existing `layout.self` spec-vs-manifest note preserved above):

| Manifest field (`app.toml`)                 | Declared value                                                                                            | Verified source / artifact                                                                                                       |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `[app] id` / `name` / `version`             | `"layout"` / `"Layout"` / `"0.1.0"`                                                                       | `README.md` & manifest metadata                                                                                                  |
| `[app] purity` / `default_composition_mode` | `"pure"` / `"embed"`                                                                                      | `core/App.roc:14` (pure embed-only workspace compositor)                                                                         |
| `[app] primary_genre` / `genres`            | `"productivity"` / `["productivity", "utility"]`                                                          | Recursive embed-only workspace layout meta-app                                                                                   |
| `[program] kind` / `source`                 | `"roc-world"` / `"program/"`                                                                              | `program/main.roc:13` (`App.program_pure`, `core/App.roc:62`) & `program/build.sh` (`layout.wasm`)                               |
| `[interfaces.web] mode` / `route`           | `"adapter"` / `"/layout"`                                                                                 | `web/main.roc:12` (`App.program`, `core/App.roc:75`) & `web/build.sh`                                                            |
| `[platforms] supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `program/main.roc`, `web/main.roc`, `stdio/main.roc:12` (`App.stdio_program`, `core/App.roc:83`)                                 |
| `[platforms] default_surface` / `line_mode` | `"semantic"` / `true`                                                                                     | `core/App.roc:869-870` (`layout`) & `stdio/build.sh` (`layout-stdio`)                                                            |
| `[platforms] wasm_bundle`                   | `"web/layout-web.wasm"`                                                                                   | `web/build.sh` emits `layout-web.wasm`                                                                                           |
| `[platforms] purity` / `permissions`        | `"pure"` / `["layout.self"]`                                                                              | `core/App.roc:122-123` (`wants = \|_model\| "{}"`) & `program/main.roc:9` (`platform-pure.roc`; see spec-vs-manifest note above) |
