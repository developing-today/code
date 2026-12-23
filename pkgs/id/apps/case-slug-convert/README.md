# Text Case & Slug Converter

Enter `convert Hello, World App!` to see the same text in eight labeled forms: `Sentence`, `Title`, `camelCase`, `PascalCase`, `snake_case`, `kebab-case`, `SCREAMING_SNAKE`, and `Slug` (for example `hello-world-app` and `helloWorldApp`). Words split on any byte that is not an ASCII letter (`A-Z`, `a-z`) or digit (`0-9`), and on camel humps (an uppercase ASCII letter immediately preceded by a lowercase letter or digit), so `helloWorldApp`, `hello_world_app` and "Hello, World App!" all convert identically.

Enter `save` (with no arguments, after converting text) to keep the current text in the saved-entries section (`Saved: <entry>`); saving the same text twice keeps one entry. Each command must be a single line of at most 160 UTF-8 bytes. Empty text or text with no ASCII letters or digits is a typed error in the panel and leaves the previous conversion and saved entries untouched.

## Hosts and checks

Use `example` (runs `convert Hello, World App!`), `help`, or `reset` to start over. A host can save the snapshot string, which stores `saved <entry>` lines followed by `input <text>` (when non-empty), one per line.

- **Route:** `/case-slug-convert` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/case-slug-convert-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` emits `{}`)

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
