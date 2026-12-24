# Instagram Photo Feed

Multi-platform Roc photo & media feed (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Albums and BLAKE3 content-addressed media references.
- Strict MIME validation (`image/png`, `image/jpeg`, `image/gif`, `image/webp`) and 256 MiB max size enforcement.
- UTF-8 captions, likes, comments, Semantic JSON v1 (`Ui.render_json`), and escape-free `roc-stdio` line CLI.

## Platforms and verification

`app.toml` declares `route = "/instagram"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/instagram-web.wasm"`, `purity = "impure"`, and `permissions = ["media.put"]`.

From this app's directory inside the pinned `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
