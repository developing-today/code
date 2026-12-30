# notes-wall — App development tutorial app

A pure Roc app (`purity = "pure"`, `permissions = []`) written once (`core/`)
and bound to three shims (`program/` `roc-world`, `web/` `roc-web-wasm`,
`stdio/` `roc-stdio`) serving all eight platforms declared in `app.toml`
(`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`,
`roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "semantic"` via
`Ui.render_json`), with one
declared platform specialization in the sidecar `specializations.toml`
(designed Track D format, validated here, not yet read by any host — IDEA-0447).

Walk-through: [`pkgs/id/book/development/app-development.md`](../../../book/development/app-development.md)
("App development: start with a portable guest").

```sh
bash verify.sh   # roc test, three builds, specialization check, run on
                 # stdio, web Wasm and a live `id serve` (HTTP, Gemini, telnet)
```

Commands: `add <text>`, `clear`, `export`. Build outputs (`*.wasm`, `*-stdio`)
are gitignored. The app is kept out of `apps/` so it does not change the app
set `id serve` loads by default or the counts host tests assert.

## Manifest contract (`app.toml`)

- **Identity:** `id = "notes-wall"`, `name = "Notes wall"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "collaboration"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/notes-wall"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/notes-wall-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 11 inline `expect` tests)
- **Build outputs:** `program/notes-wall.wasm`, `web/notes-wall-web.wasm`, and `stdio/notes-wall-stdio`

## Host ABI & Platform Contracts

- **`program/main.roc`** binds
  [`../../roc-world/platform.roc`](../../roc-world/platform.roc) onto the
  8-callback `App.program` (`core/App.roc`), producing an import-free `wasm32`
  module conforming to [Plaza ABI v1](../../roc-world/ABI.md): linear `memory`
  plus all 16 `plaza_*` exports, including `plaza_abi_version() -> 1`,
  `plaza_compiler_dialect_version() -> 1` (`roc-v1`), and
  `plaza_state_codec_version() -> 1` (`utf8-text-v1`).
- **`web/main.roc`** binds
  [`../../roc-web-wasm/platform.roc`](../../roc-web-wasm/platform.roc) onto
  `App.program`, producing an import-free `wasm32` module conforming to
  [`roc-web-wasm` ABI v1](../../roc-web-wasm/ABI.md): linear `memory` plus all
  14 `web_*` exports (`web_abi_version() -> 1`).
- **`stdio/main.roc`** binds
  [`../../roc-stdio/platform.roc`](../../roc-stdio/platform.roc) onto the
  3-callback `App.stdio_program` adapter (`roc_init`, `roc_update`, `roc_view`),
  driven by
  [`../../roc-stdio/host/src/stdio_host.zig`](../../roc-stdio/host/src/stdio_host.zig)
  (see [`../../roc-stdio/README.md`](../../roc-stdio/README.md)).
- **Capability governance**: `core/App.roc` returns `wants = |_model| "{}"`
  (matching `purity = "pure"` and `permissions = []` in `app.toml`), governed
  by [`WANTS_PROTOCOL.md`](../../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../../roc-world/ABI.md#capability-protocol).

## Private export

In Launchpad, choose **Export notes**, then **Download notes.json**.
The browser saves a UTF-8 JSON array of the pinned strings, oldest first,
without session metadata or an upload. An empty wall offers no file.
Export again after edits or reload. Clear does not delete downloaded files.
The pure guest only signals the request. Native, stdio and protocol hosts
show the notes inline for copying. The sidecar's native folder is a design
example and no guest filesystem permission is required.
