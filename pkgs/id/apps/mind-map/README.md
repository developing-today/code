# Mind Map

Pure multi-platform Roc hierarchical mind map with stable node IDs, cycle-rejecting reparenting, directed cross-links, and outline/semantic rendering (`core/App.roc`).

## Host & Manifest Contract

From `app.toml`:

- **App ID / Version / Genres:** `id = "mind-map"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program / Web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/mind-map"`
- **Supported hosts:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default surface / Line mode:** `default_surface = "semantic"`, `line_mode = true`
- **WASM bundle:** `wasm_bundle = "web/mind-map-web.wasm"`
- **Purity / Permissions / Tests:** `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, and 6 inline `expect` checks in `core/App.roc`

## Initial Tree & Invariants

- `init(_seed)` starts with `root = "R"` and four nodes: `Q` (`"Projects"`, parent `"R"`, position `[0, 1]`), `R` (`"Root"`, root parent `null`, position `[1, 0]`), `U` (`"Archive"`, parent `"R"`, position `[2, 1]`), and `V` (`"Archive"`, parent `"R"`, position `[3, 1]`).
- Stable node IDs support identically named siblings (`U` and `V` both `"Archive"`).
- Reparenting walks up the parent chain from `new_parent` and returns `outcome = "refused-cycle"` on self or descendant cycles without mutating the tree; missing nodes or reparenting `root` return `outcome = "refused"`.
- Cross-links are untyped directed pairs (`{ from, to }`) that reject self-links, missing endpoints, or duplicate `(from, to)` pairs (`outcome = "refused"`), and remain intact across reparent and rename operations.
- Outline rendering clips traversal depth to `fuel = 8` in `roc-stdio` `outline` and `fuel = 12` in semantic `view`, while `snapshot`/`restore` preserve arbitrarily deep valid trees regardless of node order.

## Commands

### World / Web JSON (`program.update`)

Events with `pid == 0` are no-ops. For `pid != 0`, `update` decodes JSON objects keyed by `"kind"` (invalid JSON or unknown kinds set `outcome = "refused"`):

- `{"kind":"AddNode","id":"<id>","name":"<name>","parent":"<parent>","x":<u64>,"y":<u64>}` (`outcome = "added"`; defaults empty `name` to `id`)
- `{"kind":"Rename","id":"<id>","name":"<name>"}` (`outcome = "renamed"`; requires non-empty `name`)
- `{"kind":"Reparent","id":"<id>","new_parent":"<parent>"}` (`outcome = "moved"`, `"refused-cycle"`, or `"refused"`)
- `{"kind":"AddCrossLink","source":"<id>","target":"<id>"}` (`outcome = "linked"` or `"refused"`)

### Escape-Free `roc-stdio` Line CLI (`stdio_program`)

Initial reply is `READY mind-map root=R nodes=4`:

- `rename <id> <name>` — Rename a node (`RENAME <id> outcome=<outcome>`).
- `reparent <id> <parent>` — Reparent a node (`REPARENT <id> -> <parent> outcome=<outcome>`).
- `link <src> <dst>` — Add a directed cross-link (`LINK <src>-><dst> outcome=<outcome>`).
- `add <id> <parent> <name>` — Add a child node at `x = len(nodes)`, `y = 2` (`ADD <id> outcome=<outcome>`).
- `outline` — Emit indented outline joined by `;` (`OUTLINE ...`).
- `help` — Print command summary.
- `quit` — Emit `BYE`.
- Unknown commands emit `ERR: unknown_command`.

## Records, Snapshot & Restore

- `records` and `snapshot` both emit `{"root":<str>,"nodes":[{"id":<str>,"name":<str>,"parent":<str|null>,"position":[<x>,<y>]}],"cross_links":[{"from":<str>,"to":<str>}],"outcome":<str>}`.
- `restore` validates that `root` exists with `parent = null`, all node IDs are unique and non-empty, and every node reaches `root` without cycles or orphans (`valid_parent_tree`); malformed JSON or invalid trees fail closed to `initial`. Reordered JSON object keys are supported.

## Build & Test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mind-map/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mind-map/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mind-map/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mind-map/stdio/build.sh
```
