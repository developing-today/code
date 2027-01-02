# paste-vault

A content-addressed paste-vault, part of the everyday utility suite (#21554).

A paste is named by the **SHA-256 of its text**, so the same text always
has the same id on every device, and any stored paste can be checked
against its own name. Titles are labels beside the text and are not part
of the name. Pasting text that is already stored adds nothing and answers
with the existing id.

Several participants can share one board. Each has their own draft while
typing, and only the author of a paste can retitle, set a TTL on, or delete it.

The app is pure (L1, `purity = "pure"`, `permissions = []`): it asks the host for nothing (`wants = |_model| "{}"`).
One `core/App.roc` drives all eight declared platforms (`roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh`; `default_surface = "semantic"` via `Ui.render_json`, `line_mode = true`). SHA-256 is implemented in
Roc and checked against the FIPS 180-2 vectors.

## Manifest Contract (`app.toml`)

- **App ID / Name / Version**: `paste-vault` (`name = "Paste Vault"`, `0.1.0`), genres `productivity`, `dev-tool` (`primary_genre = "productivity"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"` (`core/App.roc` core logic, `program/main.roc` world entry)
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/paste-vault"`, `wasm_bundle = "web/paste-vault-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

## Build & Verification

From the repository root inside the pinned `pkgs/id` Nix development shell (`49` inline `expect` assertions in `core/App.roc`):

- Pure tests: `nix develop ./pkgs/id --command roc test pkgs/id/apps/paste-vault/core/main.roc`
- Build targets:
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/paste-vault/program/build.sh` → `program/paste-vault.wasm`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/paste-vault/web/build.sh` → `web/paste-vault-web.wasm`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/paste-vault/stdio/build.sh` → `stdio/paste-vault-stdio`
- Manifest census check: `python3 -I pkgs/id/scripts/roc_app_census.py --check --app paste-vault`

## Commands

| Line                      | Effect                                                                                                                                                                                                                   |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `paste [title]`           | Start a paste. Every following line is text until a line holding only `.`, which saves it; `.cancel` throws the draft away. A line starting with `..` loses one dot, so `..` stores a lone `.`. Leading spaces are kept. |
| `show <id>`               | The paste with its full `sha256:` name, size and author.                                                                                                                                                                 |
| `raw <id>`                | The text alone.                                                                                                                                                                                                          |
| `list`, `find <text>`     | Every paste, or those whose title or text contains the words (case-insensitive).                                                                                                                                         |
| `verify <id>`             | Hash the stored text again and compare it with its name.                                                                                                                                                                 |
| `title <id> <text>`       | Retitle your own paste; empty text removes the title.                                                                                                                                                                    |
| `delete <id>`             | Delete your own paste.                                                                                                                                                                                                   |
| `diff <id1> <id2>`        | Line-by-line diff of two pastes (up to 200 output lines, reporting same, deleted, and added line counts).                                                                                                                |
| `pin <id>` / `unpin <id>` | Pin or unpin a paste on the board.                                                                                                                                                                                       |
| `ttl <id> <seconds>`      | Author-only: set a TTL in seconds (`0` clears, max `31536000`).                                                                                                                                                          |

An id is at least 4 leading hex digits of the hash, with or without
`sha256:` in front, as long as it picks out one paste. Lists show the
first 12.

## Limits

A paste holds at most 400 lines and 32768 bytes; a board holds at most
200 pastes and 256 KiB of text. A paste over a limit is refused whole.

## State and Records

- **`records`**: emits JSON with `app_id` (`"paste-vault"`), `pastes`, `pins`, `ttls`, `workspace_schema` (`"id.workspace/v1"`), `persistence_hint`, `workspace_export` (`schema`, `app_id`, `rev`, `pinned`, `preset_count`, `history_count`, `presets`, `history`), and `graph_proposal`.
- **`snapshot` / `restore`**: `snapshot` (`core/App.roc:835-843`) writes JSON tagged `"schema": "id.workspace/v1"` containing `steps`, `selected`, `pastes`, `drafts`, `pins`, `ttls`, and an optional additive `challenge` object (`phase`, `round`, `tries`, `lives`, `score`, `streak`, `level`, `hints`, `hint_used`) when a challenge is active or finished. `restore` hashes every paste again and keeps only those whose text still matches their name, within the same limits, so an edited snapshot cannot bring in a paste under a false id (falling back to `init(0)` on invalid JSON).

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, `core/App.roc:93-103`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, `core/App.roc:93-103`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, `core/App.roc:105-114`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & Capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol))**:
  [`core/App.roc`](core/App.roc) (`core/App.roc:832-833`) implements `wants = |_model| "{}"`,
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`).

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)

## Manifest Drift Audit (`app.toml`)

- **Audited against `origin/main` (`d938d447943d`) on `2026-12-30T17:56:04Z`:**
  - [`app.toml`](app.toml) parses cleanly: `id = "paste-vault"`, `name = "Paste Vault"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/paste-vault"`, `wasm_bundle = "web/paste-vault-web.wasm"`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
  - [`core/App.roc`](core/App.roc) exports `program` (`core/App.roc:93-103`) and `stdio_program` (`core/App.roc:105-114`), implements `wants = |_model| "{}"` (`core/App.roc:832-833`), and contains `49` inline `expect` assertions (`core/App.roc:972-1192`; updated from the stale `48` count above).
