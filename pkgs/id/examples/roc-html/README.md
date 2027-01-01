# `roc-html` — Standalone zero-WASM semantic HTML5 + WASM-in-HTML Roc platform

Serves pure Roc apps emitting `Ui.render_json` (`WorldSurface::Semantic`) natively as HTML5 + ARIA + `<form>` POSTs via [`id-platform-html`](../../crates/id-platform-html/src/lib.rs) without WebAssembly or a terminal emulator. Supports `<embed-slot kind="wasm">` to embed `roc-web-wasm` modules with `<noscript>` fallbacks.

## Platform contract (`platform.roc`)

[`platform.roc`](platform.roc) shares the pure libraries from [`../roc-world/package.roc`](../roc-world/package.roc) (`exposes []`, `packages {}`) and requires an 8-callback `program` record (`[Model : model]`):

| Callback   | Signature                  | C-ABI export (`provides`) |
| ---------- | -------------------------- | ------------------------- |
| `init`     | `U64 -> model`             | `roc_init`                |
| `update`   | `model, U64, Str -> model` | `roc_update`              |
| `view`     | `model -> Str`             | `roc_view`                |
| `layout`   | `model, U64, U64 -> Str`   | `roc_layout`              |
| `records`  | `model -> Str`             | `roc_records`             |
| `wants`    | `model -> Str`             | `roc_wants`               |
| `snapshot` | `model -> Str`             | `roc_snapshot`            |
| `restore`  | `Str -> model`             | `roc_restore`             |

Each build reads its link inputs from this platform’s `targets/` directory.

- **`x64musl`**: `["crt1.o", "libhost.a", app, "libc.a", "libzigc.a", "libcompiler_rt.a"]`
- **`wasm32`** (`output: Shared`): `["host.wasm", app]` with all 16 `plaza_*` exports: `plaza_abi_version`, `plaza_compiler_dialect_version`, `plaza_state_codec_version`, `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`, `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, `plaza_error_len`

## Demo app (`demo.roc`)

[`demo.roc`](demo.roc) imports `lib.Ui` from `../roc-world/package.roc` and implements `Model : { count : U64 }`:

- `init` seeds `{ count: seed }`; `update` increments `count` when `ev == "inc"`.
- `view` emits `Ui.render_json(Ui.doc("roc-html Demo", Ui.page("roc-html", [heading, text, link("/next", "Next")]), [Ui.action("inc", "inc", "Increment")]))`; `layout` delegates directly to `view`.
- `records` emits `{"platform":"roc-html","count":<N>}`, `wants` returns `"{}"`, `snapshot` returns `m.count.to_str()`, and `restore` currently returns `{ count: 0 }`.

## Host crate and HTTP routes (`id-platform-html`)

[`pkgs/id/crates/id-platform-html/src/lib.rs`](../../crates/id-platform-html/src/lib.rs) exposes `to_render_doc`, `render_view_to_html`, `HtmlAppDriver` (`view`, `handle_input`), `HtmlPlatformState` (`new`, `register`), `html_platform_router`, `serve_html`, and `site_equivalents` (`MetadataError`, `SiteMetadata`, `GuestAction`, `AnonymousError`, `AnonymousAccess`).

`html_platform_router` serves four endpoints:

- **`GET /`**: index page listing registered apps with the standalone non-world surface notice (`"Standalone app surface - not a world session: apps here run outside any world, with no world authority, history, or journal."`).
- **`GET /native/{app}`**: renders the app via `render_view_to_html` (`WorldSurface::Semantic` with `wasm_embed_script: Some("/static/roc-web-wasm/embed.mjs")`; non-semantic surfaces and plain text fall back to a `<pre>` block plus a `<form>` with field `name="input"` and a `Send` button). Returns `404 Not Found` (`"unknown app: {app_id}"`) for unregistered apps.
- **`POST /native/{app}`**: extracts the input string with precedence `action` > `input` > `move` > `command` > JSON-serialized `fields` map fallback, passes it to `HtmlAppDriver::handle_input`, and renders the updated view.
- **`GET /static/roc-web-wasm/{file}`**: serves an embedded compile-time allowlist of four assets — `embed.mjs`, `runtime.mjs`, `renderer.mjs` (`text/javascript; charset=utf-8`), and `styles.css` (`text/css; charset=utf-8`) — with `X-Content-Type-Options: nosniff` and `Cache-Control: no-cache`; all other paths return `404 Not Found` with `X-Content-Type-Options: nosniff`.

## Test the demo app

```bash
nix develop ./pkgs/id --command roc test pkgs/id/examples/roc-html/demo.roc
```

## ABI contract

[`platform.roc`](platform.roc) sets `inputs_dir: "targets/"`. From the
repository root, run the build for the target you need. The Roc world
build scripts copy their outputs into each sibling platform’s local
`targets/` directory.

```bash
# WebAssembly host in targets/wasm32/host.wasm
nix develop ./pkgs/id --command bash pkgs/id/examples/roc-world/build-host.sh

# Native x86_64 Linux host and musl archives in targets/x64musl/
nix develop ./pkgs/id --command bash pkgs/id/examples/roc-world/build-native.sh
```

The Plaza guest ABI v1 host calls eight guest functions (`roc_init`,
`roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`,
`roc_snapshot`, `roc_restore`). Apps import shared Roc modules such as
`Ui`, `Screen` and `Line` from [`../roc-world/package.roc`](../roc-world/package.roc).

`targets.wasm32.exports` in [`platform.roc`](platform.roc) exports all 16 Plaza ABI v1 functions defined in [`../roc-world/ABI.md`](../roc-world/ABI.md): `plaza_abi_version`, the paired guest-profile getters (`plaza_compiler_dialect_version` -> `1` for `roc-v1`, `plaza_state_codec_version` -> `1` for `utf8-text-v1`), `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`, `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, and `plaza_error_len`. Wasm32 builds from this platform are therefore admitted as profiled `roc-v1` / `utf8-text-v1` guests in `id-worlds::sandbox`.
