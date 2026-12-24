# Lounge

Platform-agnostic presence & capabilities lounge app extracted from `pkgs/id/examples/lounge/`.
Subscribes to `players` and `time.tick:5000`, greets arrivals via `chat.say` (preserving full UTF-8 names via `Line.sanitize`), and polls `time.now` on ticks with identical records and views across `roc-world`, `roc-web-wasm`, and `roc-stdio`.

## Manifest & Platform Summary (`app.toml`)

- **App ID / Name / Version:** `lounge` / Lounge / `0.1.0`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/lounge"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`
- **Web WASM bundle:** `web/lounge-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["players", "time.tick:5000", "chat.say", "time.now"]` (`core/App.roc` `wants` subscribes to `players` and `time.tick:5000` and emits `RocCap.requests(model.cap)` for `chat.say` / `time.now`)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lounge/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/stdio/build.sh
```

`core/App.roc` includes 17 inline `expect` checks covering presence/capability behavior.
