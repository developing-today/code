# Text Case & Slug Converter

Enter `convert Hello, World App!` to see the same text as a sentence, in Title Case, camelCase, PascalCase, snake_case, kebab-case and SCREAMING_SNAKE, plus its URL slug `hello-world-app` and camelCase form `helloWorldApp`. Words split on anything that is not a letter or digit, and on camel humps, so `helloWorldApp`, `hello_world_app` and "Hello, World App!" all convert identically.

Enter `save` to keep the current text in the saved-entries section of the panel; saving the same text twice keeps one entry. Text with no letters or digits is a typed error in the panel and leaves the previous conversion and saved entries untouched.

## Hosts and checks

Use `example` to try it and `reset` to start over. `app.toml` declares `route = "/case-slug-convert"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/case-slug-convert-web.wasm"`, `purity = "pure"`, and `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`). Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original input and saved entries in plain text, one per line.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
