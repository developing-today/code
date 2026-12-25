# Instagram Photo Feed

Multi-platform Roc photo & media feed (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Albums and BLAKE3 content-addressed media references.
- Strict MIME validation (`image/png`, `image/jpeg`, `image/gif`, `image/webp`) and 256 MiB max size enforcement.
- UTF-8 captions, likes, comments, Semantic JSON v1 (`Ui.render_json`), and escape-free `roc-stdio` line CLI.

## Platforms and verification

Declared in `app.toml` and `core/App.roc`:

- **Identity & genres:** `id = "instagram"`, `name = "Photo Feed"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program & web interface:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/instagram"`), `wasm_bundle = "web/instagram-web.wasm"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`)
- **Purity, permissions & wants:** `purity = "impure"`, `permissions = ["media.put"]`; `core/App.roc` currently emits `wants = |_model| "{"v":1,"subscribe":["media"],"requests":[]}"` and defines 3 inline `expect` tests

From this app's directory inside the pinned `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
