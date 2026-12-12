# `roc-html` — Standalone zero-WASM semantic HTML5 + WASM-in-HTML Roc platform

Serves pure Roc apps emitting `Ui.render_json` (`WorldSurface::Semantic`) natively as HTML5 + ARIA + `<form>` POSTs via `id-platform-html` without WebAssembly or a terminal emulator. Supports `<embed-slot kind="wasm">` to embed `roc-web-wasm` modules with `<noscript>` fallbacks.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-html/demo.roc
```
