# `roc-gopher` — Standalone RFC 1436 Gopher Roc platform

Serves pure Roc apps emitting `Ui.render_json` or plain text natively over RFC 1436 TCP (`id-platform-gopher`) with canonical `i`/`0`/`1`/`7`/`h` menus terminated by `.\r\n`, plus `/compat/gopher/*` semantic HTML gateway.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-gopher/demo.roc
```
