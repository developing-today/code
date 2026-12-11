# phpBB Forums

Multi-platform Roc forums & bulletin board app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Nested boards/sub-boards, topics, threaded replies capped at display depth <= 32.
- Tombstone moderation hiding posts without renumbering, backed by an append-only audit log.
- Polls, data-only theme validation (rejecting executable scripts), and `app_result` stream compatibility.
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
