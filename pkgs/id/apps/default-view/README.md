# Default View (`default-view`)

Default `id` 5-region workspace home view (`id_default_home`) with responsive `XL`/`LG`/`MD`/`SM` page switching and persistent live session tracking.

## Manifest & Platforms (`app.toml`)

- **App ID / Metadata**: `default-view` (`name = "Default View"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[app].purity = "pure"`, `default_composition_mode = "embed"`)
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/default-view"`, `wasm_bundle = "web/default-view-web.wasm"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `[platforms].purity = "pure"`, `permissions = ["layout.self"]` (zero `RocCap`, zero `plaza_wants`; `roc-web-wasm` exports empty `wants = "{}"`; `"layout.self"` appears only as layout metadata `caps: ["layout.self"]` in `core/App.roc`)

## Workspace Regions

1. `[1:Explore+Graph]` (`explore_graph`) — Explorer + D5 polar radial graph
2. `[2:Stream]` (`stream`) — Global All-`id` interactive stream
3. `[3:Discover]` (`discover`) — Merged Recent + Recommendations + Live Activity
4. `[4:Apps/BG]` (`apps`) — Open app tabs, background sessions, contained embed pane
5. `[5:QOTD]` (`qotd`) — Daily quote banner

## Commands

| Command                                                                                        | Effect                                                                  |
| ---------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `1`..`5` (or `explore_graph`, `explore`, `center`, `stream`, `discover`, `apps`, `bg`, `qotd`) | Switch active page directly                                             |
| `page <token>`                                                                                 | Switch active page by index or alias                                    |
| `bp <xl\|lg\|md\|sm>` / `breakpoint <bp>`                                                      | Set responsive layout breakpoint                                        |
| `resize <width>`                                                                               | Derive breakpoint from pixel width (`>= 200`) or column width (`< 200`) |
| `drawer`                                                                                       | Toggle navigation drawer open/closed                                    |
| `launch [app_id]`                                                                              | Append a background live session (defaults to `decks`)                  |
| `tick`                                                                                         | Increment session counters across all live sessions                     |
| `post <text>`                                                                                  | Append a sanitized `[chat] user: ...` entry to the stream               |
| `step`                                                                                         | Advance step counter                                                    |
| `quit`                                                                                         | Emit `BYE` status message                                               |

## Records & Snapshots

- **Records (`records`)**: JSON object with `app_id`, `preset` (`"id_default_home"`), `purity` (`"pure"`), `breakpoint`, `active_page`, `active_page_idx`, `restarts`, `drawer_open`, `bg_count`, `sessions`, and `steps`.
- **Snapshot / Restore**: Versioned JSON object (`"v": 1`) persisting `active_page`, `breakpoint`, `drawer_open`, `restarts`, `sessions`, `next_session_num`, `qotd`, `stream_entries`, `steps`, and `last_msg`. Malformed or non-`v: 1` payloads fall back to `init(0)`.

## Adapters & Build

All adapters wrap the shared pure package in `core/App.roc` (`core/main.roc`, 3 inline `expect` tests):

- `program/main.roc` — pure `roc-world` entrypoint (`platform-pure.roc`, `App.program_pure`)
- `web/main.roc` — `roc-web-wasm` entrypoint (`App.program`, builds `web/default-view-web.wasm`)
- `stdio/main.roc` — line-oriented `roc-stdio` entrypoint (`App.stdio_program`, zero `0x1B` ESC bytes)

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/default-view/core/main.roc
bash apps/default-view/program/build.sh
bash apps/default-view/web/build.sh
bash apps/default-view/stdio/build.sh
```
