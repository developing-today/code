# Sticky Did-It

Multi-platform Roc sticky notes + Did-It habit/expectation tracker (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Sticky note revision DAG preserving concurrent heads (no silent LWW overwrite).
- Recurring expectations with completion records, streaks, and viewer-scoped WriterSet trust oracle.
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
