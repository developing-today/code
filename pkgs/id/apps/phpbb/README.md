# phpBB Forums

Multi-platform Roc forums & bulletin board app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Nested boards/sub-boards, topics, threaded replies capped at display depth <= 32.
- Tombstone moderation hiding posts without renumbering, backed by an append-only audit log.
- Polls, data-only theme validation (rejecting executable scripts), and `app_result` stream compatibility.
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.

## Manifest metadata (`app.toml`)

- **App:** `phpbb` (`Forums`, `0.1.0`), web adapter route `/phpbb`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/phpbb-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["boards", "stream.post"]` (`core/App.roc` currently subscribes to `["boards"]` with empty `requests`; 3 `expect` tests in `core/App.roc`)

## Hosts and checks

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
