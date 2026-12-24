# notes-wall — App development tutorial app

A pure Roc app (`purity = "pure"`, `permissions = []`) written once (`core/`)
and bound to three shims (`program/` `roc-world`, `web/` `roc-web-wasm`,
`stdio/` `roc-stdio`) serving all eight platforms declared in `app.toml`
(`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`,
`roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "semantic"` via
`Ui.render_json`), with one
declared platform specialization in the sidecar `specializations.toml`
(designed Track D format, validated here, not yet read by any host — IDEA-0447).

Walk-through: `pkgs/id/book/development/app-development.md`
("App development: one app on web, terminal, HTTP and Gemini").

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
