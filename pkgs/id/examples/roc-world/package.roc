## Pure, platform-agnostic package exposing all 14 shared world/game modules:
## `Screen`, `Key`, `RocJson`, `RocGrid`, `RocCap`, `RocText`, `RocList`,
## `RocNum`, `RocApart`, `Term`, `Ui`, `Line`, `Viewer`, and `Pointer`.
##
## Apps and game packages can depend on this package without coupling to
## `platform.roc` (the Plaza / `id` server platform, which exposes every module
## here except `RocApart`, `RocList`, `RocNum`, `Viewer` and `Pointer`), allowing the exact same Roc
## game logic to compile against multiple platforms (for example, `roc-world`
## for `id` CLI/server and `roc-web-wasm` for standalone browser WebAssembly).
##
## `Viewer` exposes the pre-v2 projection identity vocabulary (`Seat`, `Role`,
## `Spectator`, `PublicArchive`) specified in `ABI.md`; defining it here does
## not enable ABI v2 entrypoints or change `plaza_abi_version() -> 1`.
package [Screen, Key, RocJson, RocGrid, RocCap, RocText, RocList, RocNum, RocApart, Term, Ui, Line, Viewer, Pointer] {}
