# notes-wall — App development tutorial app

A pure Roc app (`purity = "pure"`, `permissions = []`) written once (`core/`)
and bound to three shims (`program/` `roc-world`, `web/` `roc-web-wasm`,
`stdio/` `roc-stdio`) serving all eight platforms declared in [`app.toml`](app.toml)
(`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`,
`roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "semantic"` via
`Ui.render_json`), with one
declared platform specialization in the sidecar `specializations.toml`
(Track D section 2.3 format, validated by `verify_specializations.py` and parsed/evaluated in Rust by [`pkgs/id/crates/id-caps/src/specialization.rs`](../../../crates/id-caps/src/specialization.rs); runtime host enforcement and `app.toml` promotion remain follow-up work — IDEA-0447 / IDEA-0533).

Walk-through: [`pkgs/id/book/development/app-development.md`](../../../book/development/app-development.md)
("App development: start with a portable guest").

```sh
bash verify.sh   # roc test, three builds, specialization check, run on
                 # stdio, web Wasm and a live `id serve` (HTTP, Gemini, telnet)
```

Commands: `add <text>`, `clear`, `export`. Build outputs (`*.wasm`, `*-stdio`)
are gitignored. The app is kept out of `apps/` so it does not change the app
set `id serve` loads by default or the counts host tests assert.

## Manifest contract ([`app.toml`](app.toml))

- **Identity:** `id = "notes-wall"`, `name = "Notes wall"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "collaboration"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/notes-wall"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/notes-wall-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`; matches `wants = |_model| "{}"` in [`core/App.roc`](core/App.roc) lines 166–167, covered by 11 inline `expect` tests)
- **Build outputs:** `program/notes-wall.wasm`, `web/notes-wall-web.wasm`, and `stdio/notes-wall-stdio`

## Host ABI & Platform Contracts

- **`program/main.roc`** binds
  [`../../roc-world/platform.roc`](../../roc-world/platform.roc) onto the
  8-callback `App.program` (`core/App.roc:35-45`), producing an import-free `wasm32`
  module conforming to [Plaza ABI v1](../../roc-world/ABI.md): linear `memory`
  plus all 16 `plaza_*` exports, including `plaza_abi_version() -> 1`,
  `plaza_compiler_dialect_version() -> 1` (`roc-v1`), and
  `plaza_state_codec_version() -> 1` (`utf8-text-v1`).
- **`web/main.roc`** binds
  [`../../roc-web-wasm/platform.roc`](../../roc-web-wasm/platform.roc) onto
  `App.program` (`core/App.roc:35-45`), producing an import-free `wasm32` module conforming to
  [`roc-web-wasm` ABI v1](../../roc-web-wasm/ABI.md): linear `memory` plus all
  14 `web_*` exports (`web_abi_version() -> 1`).
- **`stdio/main.roc`** binds
  [`../../roc-stdio/platform.roc`](../../roc-stdio/platform.roc) onto the
  3-callback `App.stdio_program` adapter (`core/App.roc:47-56`; `roc_init`, `roc_update`, `roc_view`),
  driven by
  [`../../roc-stdio/host/src/stdio_host.zig`](../../roc-stdio/host/src/stdio_host.zig)
  (see [`../../roc-stdio/README.md`](../../roc-stdio/README.md)).
- **Capability governance**: [`core/App.roc`](core/App.roc) (lines 166–167) returns `wants = |_model| "{}"`
  (matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml), `app.toml:22-23`), governed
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

## Sidecar specialization & verification pipeline

- **Sidecar contract (`specializations.toml`)**: Lives beside `app.toml` because the shipped `AppManifest` parser uses `deny_unknown_fields` and would reject an inline `[specializations]` table. Declares `schema_version = 1`, `portable_core = "semantic/1"`, `default_equivalence = "identical-rules"`, and one entry (`id = "local-export-folder"`, `platform = "roc-world"`, `kind = "local-fs-access"`, `divergence = "feature-extended"`, `affects_other_platforms = false`, `requires_capabilities = ["fs.sandbox.write"]`). Validated in Python by `verify_specializations.py` and in Rust by [`pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs`](../../../crates/id-caps/tests/platform_conformance_kit.rs).
- **Four-stage `verify.sh` harness**:
  1. `"$ROC" test core/main.roc` (`ROC` defaults to `roc`, pinned via [`../../roc-toolchain.sh`](../../roc-toolchain.sh)).
  2. Builds all three platform shims (`program/build.sh`, `web/build.sh`, `stdio/build.sh`).
  3. Validates `specializations.toml` via `python3 -B verify_specializations.py`.
  4. Runs `node verify.mjs` across stdio, web Wasm, and a live `id serve` instance (`ID_BIN` defaults to `pkgs/id/target/debug/id`) serving HTTP, Gemini, and telnet line mode on loopback ephemeral ports.
- **Scheduled CI coverage**: Tracked in [`doc/fleet-schedule-registry.md`](../../../../../doc/fleet-schedule-registry.md); covered by the daily `id` check workflow ([`.github/workflows/id-check.yml`](../../../../../.github/workflows/id-check.yml), `08:41 UTC` / `41 8 * * *` + `workflow_dispatch`, per-job timeouts `5`–`60` min), the daily `id roc game` workflow ([`.github/workflows/id-roc-game.yml`](../../../../../.github/workflows/id-roc-game.yml), `07:17 UTC` / `17 7 * * *` + `workflow_dispatch`, per-job timeouts `5`–`180` min), and the [Patch-Series Exchange Contract](../../../../../doc/living/patch-series-exchange.md) for flat `r3` manifest-drift handoff.
