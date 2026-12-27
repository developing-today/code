# Sketch

Pure multi-platform Roc vector canvas (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Vector shapes (`rect`, `line`, `circle`, `text`) and freehand strokes.
- Preview-only transient drafts excluded from committed strokes and snapshots.
- Owner-scoped undo tombstones and redo-as-new-stroke (`copy_of` provenance).
- Pressure honesty (only stylus strokes with declared pressure emit pressure samples).
- SVG, Screen JSON v1, Semantic JSON v1, and escape-free `roc-stdio` rendering.
