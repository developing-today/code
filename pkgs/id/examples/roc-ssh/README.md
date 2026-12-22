# `roc-ssh` — Standalone multi-app SSH Roc platform

Serves pure Roc apps over SSH (`id-worlds::world_ssh`) with per-app user routing (`<app>@host`, or `line:<app>@host` for a zero-ESC line-oriented session that ignores `ID_DISPLAY`), `ID_DISPLAY=auto|alternate|primary|text` (defaults to `auto` when unset; unknown values are rejected), and `WorldSurface::Semantic` terminal lowering.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-ssh/demo.roc
```
