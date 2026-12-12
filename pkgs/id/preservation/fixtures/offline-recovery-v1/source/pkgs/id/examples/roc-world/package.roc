## Pure, platform-agnostic package exposing the shared world/game modules.
##
## Apps and game packages can depend on this package without coupling to
## `platform.roc` (the Plaza / `id` server platform), allowing the exact same
## Roc game logic to compile against multiple platforms (for example,
## `roc-world` for `id` CLI/server and `roc-web-wasm` for standalone browser
## WebAssembly).
package [Screen, Key, RocJson, RocGrid, RocCap, RocText, Term, Ui, Line, Viewer] {}
