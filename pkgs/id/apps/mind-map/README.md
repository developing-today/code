# Mind Map

Pure multi-platform Roc hierarchical mind map (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Stable node IDs supporting identically named siblings (`U` and `V` both `"Archive"`).
- Cycle-rejecting reparenting (`refused-cycle` on self or descendant cycles).
- Cross-links preserved across reparent and rename operations.
- Outline + Semantic JSON v1 rendering and escape-free `roc-stdio` line CLI.
