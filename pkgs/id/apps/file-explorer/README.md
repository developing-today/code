# File Explorer

Multi-platform two-pane File Explorer composed with `id-layout` (`Layout.preset_side_panel` + `Layout.collect_slots`, checked against `Layout.solve`). Declared in `app.toml` (`id = "file-explorer"`, `name = "File Explorer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"` / `source = "program/"`, `[interfaces.web] mode = "adapter"` / `route = "/file-explorer"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/file-explorer-web.wasm"`, `purity = "impure"`, `permissions = ["client.file.read"]`), it supports all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`); `core/App.roc` returns `wants = |_model| "{}"` and includes inline `expect` tests.

Choose a file with Enter, Space, or a tap to preview its sample data as plain text. Filtering hides an excluded preview but preserves the selection across reloads. Show all files restores the preview. Names, sizes, digests and content are fixtures. No real file or blob is available for Open with, and no code runs.

## Features

- Composable two-pane layout (tree sidebar + preview pane) via `packages/id-layout`.
- ID Store fixtures with 64-hex BLAKE3 digests, tags, MIME types, sizes, and `open_with` suggestions (`.md`->`docs-viewer`, `.deck.md`->`decks`, `.png`->`image-viewer`, `.vtt`->`media-viewer`, `.sheet`->`sheets`, `.ipynb`->`notebook`, `.html`->`html-viewer`).
- Simulated local files strictly gated behind explicit `client.file.read` grant (zero local files exposed by default; ungranted reads fail with `missing_file_read_grant`).
- Strict path traversal refusal rejecting `../`, `..`, `%2e%2e`, `%2E%2E`, leading `/`, `\`, and `escape-link` symlink escapes with `path_traversal_refused` and zero leaked bytes.
- Deterministic 6-round arcade challenge over the seeded store metadata (names/tags, MIME, sizes, `open_with`, combined metadata, traversal refusal), with the `[Play] [Hint] [Next] [Quit] [Help]` button row declared in the semantic view.

## Commands

- `list`
- `select <name>`
- `read <path>`
- `grant client.file.read`
- `revoke`
- `tag <name> <tag>`
- `open <name>` (legacy preview command, no viewer launch)
- `filter <tag>`
- `reset` / `clear`
- `help` / `usage`
- `quit` (`BYE` when no challenge is running; leaves the challenge otherwise)

## Challenge mode

Type `play` (or `challenge`) for six escalating multiple-choice rounds
drawn from the seeded store: (1) file names/tags, (2) MIME type,
(3) file sizes, (4) `open_with` suggestions (the `.deck.md` trap),
(5) combined tags/MIME/size, and (6) which read must still be refused
with `path_traversal_refused` after a grant. Answer with `answer <n>`
or a bare `1`-`4`. A correct answer banks `75 + 25*round`, plus 10 per
current streak, minus 20 per hint used that round (three staged hints
per round; `hint` repeats the last one for free). A wrong answer costs
10 points (floor 0), resets the streak, and costs one of 3 lives; the
round is retried, with a `DANGER: last life` warning at one life.
Clearing round 6 wins (perfect score 1125); running out of lives loses.
Both endings show a grade (S ≥ 1000, A ≥ 850, B ≥ 650, C ≥ 400, else D).
`next` restarts after a win/loss (and starts from idle), `restart`
starts over at any time, `play` during a round re-shows the prompt,
and `quit` leaves the challenge. The HUD (round/score/lives/streak/
hints) appears in the view and terminal only during or after a
challenge; the button row and its `play`/`hint`/`next`/`quit`/`help`
actions are always declared. Explorer commands keep working during
play, and the challenge itself never reads files, changes the grant,
selection, filter, store, or last read — traversal and grant
protections are untouched.

Snapshots stay backward compatible: while no challenge is running, the
snapshot and records are byte-identical to the legacy format (no
`challenge` key), and legacy `FE1` snapshots restore challenge-off and
re-snapshot to the same bytes. A running or finished challenge appends
one `challenge` object (`status`/`round`/`score`/`lives`/`streak`/
`hints`) to the snapshot and records; invalid challenge objects restore
as challenge-off.

## Build & Test

```bash
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contracts

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), and the living host specifications:

- **Host ABI & platform bindings:** Implements the 8-field `App.program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) at [`core/App.roc`](core/App.roc) line 82 (`layout` lines 953–954, `records` lines 1076–1077, `snapshot` lines 1127–1128, `restore` lines 1158–1159) for [`roc-world`](../../examples/roc-world/ABI.md) ([`program/main.roc`](program/main.roc), [`platform.roc`](../../examples/roc-world/platform.roc)) and [`roc-web-wasm`](../../examples/roc-web-wasm/ABI.md) ([`web/main.roc`](web/main.roc), [`platform.roc`](../../examples/roc-web-wasm/platform.roc), bundle `web/file-explorer-web.wasm`), plus the `App.stdio_program` adapter at line 89 for [`roc-stdio`](../../examples/roc-stdio/README.md) ([`stdio/main.roc`](stdio/main.roc), [`platform.roc`](../../examples/roc-stdio/platform.roc), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Wants & capabilities:** [`core/App.roc`](core/App.roc) lines 195–196 return `wants = |_model| "{}"` (empty [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) object — no live host subscriptions emitted at runtime), while [`app.toml`](app.toml) declares `purity = "impure"` and `permissions = ["client.file.read"]` to describe the simulated grant model.
- **Text-protocol adapters & tests:** The remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the `semantic` surface (`line_mode = true`), backed by 18 inline `expect` tests in [`core/App.roc`](core/App.roc).
