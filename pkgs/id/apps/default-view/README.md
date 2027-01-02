# Default View (`default-view`)

Default `id` 5-region workspace home view (`id_default_home`) with responsive `XL`/`LG`/`MD`/`SM` page switching and persistent live session tracking.

## Manifest & Platforms (`app.toml`)

- **App ID / Metadata**: `default-view` (`name = "Default View"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[app].purity = "pure"`, `default_composition_mode = "embed"`)
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/default-view"`, `wasm_bundle = "web/default-view-web.wasm"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `[platforms].purity = "pure"`, `permissions = ["layout.self"]` (zero `RocCap`, zero `plaza_wants`; `roc-web-wasm` exports `wants = |_model| "{}"` at `core/App.roc:143-144`; `"layout.self"` appears only as layout metadata `caps: ["layout.self"]` at `core/App.roc:953`)

## Workspace Regions

1. `[1:Explore+Graph]` (`explore_graph`) — Explorer + D5 polar radial graph
2. `[2:Stream]` (`stream`) — Global All-`id` interactive stream
3. `[3:Discover]` (`discover`) — Merged Recent + Recommendations + Live Activity
4. `[4:Apps/BG]` (`apps`) — Open app tabs, background sessions, contained embed pane
5. `[5:QOTD]` (`qotd`) — Daily quote banner

## Commands

| Command                                                                                        | Effect                                                                                             |
| ---------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `1`..`5` (or `explore_graph`, `explore`, `center`, `stream`, `discover`, `apps`, `bg`, `qotd`) | Switch active page directly                                                                        |
| `page <token>`                                                                                 | Switch active page by index or alias                                                               |
| `bp <xl\|lg\|md\|sm>` / `breakpoint <bp>`                                                      | Set responsive layout breakpoint                                                                   |
| `resize <width>`                                                                               | Derive breakpoint from pixel width (`>= 200`) or column width (`< 200`)                            |
| `drawer`                                                                                       | Toggle navigation drawer open/closed                                                               |
| `launch [app_id]`                                                                              | Append a background live session (defaults to `decks`)                                             |
| `tick`                                                                                         | Increment session counters across all live sessions                                                |
| `post <text...>`                                                                               | Append a sanitized `[chat] user: ...` entry to the stream                                          |
| `step`                                                                                         | Advance step counter                                                                               |
| `challenge`                                                                                    | Start (or re-show) the challenge game below                                                        |
| `answer <region-or-setting>`                                                                   | Answer the current challenge scenario                                                              |
| `hint`                                                                                         | Show a real clue for the current scenario, costing 5 points                                        |
| `next`                                                                                         | After a win/loss, bank the score and start a harder round                                          |
| `restart`                                                                                      | Replay/start the current round (setup + banked preserved; rejected mid-round)                      |
| `help` / `status`                                                                              | Show GOAL/DANGER, state-aware `Buttons:` row, and status                                           |
| `quit`                                                                                         | Mid-round: forfeit score, counts as a loss; after win/loss: bank and go back; otherwise emit `BYE` |

## Challenge Game

`challenge` starts a deterministic scenario quiz over this view's own domain (the `init` seed rotates the starting scenario): each round presents scenarios (e.g. "merged Recent + Recommendations + Live Activity — which region?", the smallest breakpoint, the command that advances session counters) and you reply `answer <region-or-setting>` (page aliases/numbers like `answer 3` work too, case-insensitively). **GOAL:** reach the round goal before the strike limit (3 strikes, 2 from round 4). **DANGER:** a wrong answer costs `3 + (round − 1)` points plus a strike and the correct answer is withheld; `hint` shows a real clue for `5 × round` points, charged once per scenario, and is rejected if your score cannot pay (no free hints). Correct answers score base points plus a streak bonus (`10 + 2 × streak` in round 1). Terminal rounds get a grade (`S` flawless/no hints, `A`/`B` win, `C`/`D` loss). `next` after a win/loss banks the score and starts a harder round (goal `30 + 20 × (round − 1)`, base `10 + 5 × (round − 1)`, scenario sequence continues); `restart` replays the same round banking once and preserving page/breakpoint/sessions/stream setup, and is rejected mid-round so strikes cannot be reset for free. `challenge` after a terminal round does not reset to round 1 or re-bank — use `next`/`restart`/`quit`. `quit` mid-round forfeits the score and counts as a loss; after a win/loss it banks and returns to the workspace; outside the challenge it still emits `BYE`. Unknown commands and bad `page`/`bp`/`resize`/`post`/`answer` input are rejected with a notice and change nothing. The semantic and stdio views always show the GOAL/DANGER line, `round`/`goal`/`score`/`banked`/`lives`/`streak`/`hints`/`grade`/`status`, the current scenario, and a state-aware verbatim `Buttons:` row (e.g. `Buttons: [Challenge] [Hint] [Quit] [Answer discover] …` while playing, `[Next] [Restart] [Quit] [Help]` after a round) — every declared button, page tab, and `+ Launch App` works typed verbatim.

## Records & Snapshots

- **Records (`records`)**: JSON object with `app_id`, `preset` (`"id_default_home"`), `purity` (`"pure"`), `breakpoint`, `active_page`, `active_page_idx`, `restarts`, `drawer_open`, `bg_count`, `sessions`, `steps`, `score` (banked + current challenge score), and `challenge_score`/`challenge_banked`/`challenge_goal`/`challenge_round`/`challenge_lives`/`challenge_streak`/`challenge_status`/`challenge_grade`/`challenge_hints_used`.
- **Snapshot / Restore**: Versioned JSON object (`"v": 1`) persisting `active_page`, `breakpoint`, `drawer_open`, `restarts`, `sessions`, `next_session_num`, `qotd`, `stream_entries`, `steps`, `last_msg`, and additive `challenge_*` keys (active/status/round/score/banked/goal/lives/strikes/streak/q_idx/hint/hints_used). Restore clamps/re-derives forged values (round ≤ 20, goal/lives/active/hint text recomputed, inconsistent won/lost downgraded). Legacy pre-challenge snapshots without `challenge_*` keys restore with an idle challenge. Malformed or non-`v: 1` payloads fall back to `init(0)`.

## Adapters & Build

All adapters wrap the shared pure package in `core/App.roc` (`core/main.roc`, 15 inline `expect` tests (challenge win/lose/grade/escalation, verbatim buttons, exploit regressions, forged/legacy restore)):

- `program/main.roc` — pure `roc-world` entrypoint (`platform-pure.roc`, `App.program_pure`)
- `web/main.roc` — `roc-web-wasm` entrypoint (`App.program`, builds `web/default-view-web.wasm`)
- `stdio/main.roc` — line-oriented `roc-stdio` entrypoint (`App.stdio_program`, zero `0x1B` ESC bytes)

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/default-view/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/default-view/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/default-view/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/default-view/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app default-view
```

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc))**: binds
  [`../../examples/roc-world/platform-pure.roc`](../../examples/roc-world/platform-pure.roc)
  (`App.program_pure`, 7-field pure record at [`core/App.roc`](core/App.roc) lines `68-77`, zero `RocCap`,
  zero `plaza_wants`) targeting the Wasm32 Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc))**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, 8-field record at [`core/App.roc`](core/App.roc) lines `80-90`, bundle
  `web/default-view-web.wasm`) targeting the Web Wasm ABI v1 (`web_*`, v1)
  specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio ([`stdio/main.roc`](stdio/main.roc))**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at [`core/App.roc`](core/App.roc) lines `93-102`) targeting the native `x64musl` and `arm64musl`
  3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: [`core/App.roc`](core/App.roc) (`core/App.roc:143-144`) returns `"{}"` (no live host
  subscriptions or requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching `purity = "pure"` in [`app.toml`](app.toml) (`permissions = ["layout.self"]`
  is declared only for layout metadata; 15 inline `expect` checks in
  [`core/App.roc`](core/App.roc)).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.

## Manifest (`app.toml`) Audit

Line-by-line parity check of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (1,507 lines, 15 inline `expect` checks at `L1241-1497`), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and [`web/build.sh`](web/build.sh) on `2027-01-01T10:03:24Z` (`origin/main` `4f5de27259fb`, producer `Gemini`):

| Manifest Key                                | Declared Value (`app.toml`)                       | Verified Source / Contract                                                                                                                                                 | Status                 |
| ------------------------------------------- | ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| `[app].id` / `name` / `version`             | `"default-view"` / `"Default View"` / `"0.1.0"`   | `app.toml:2-4`, `core/App.roc:1022` (`"app_id": "default-view"` in `records`)                                                                                              | Match                  |
| `[app].purity` / `default_composition_mode` | `"pure"` / `"embed"`                              | `app.toml:6-7`, `program/main.roc:2,13` binds `platform-pure.roc` (`App.program_pure`)                                                                                     | Match                  |
| `[app].primary_genre` / `genres`            | `"productivity"` / `["productivity", "dev-tool"]` | `app.toml:8-9`                                                                                                                                                             | Match                  |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                      | `app.toml:12-13`, `program/main.roc:2,13`, `program/build.sh:10` (`default-view.wasm`)                                                                                     | Match                  |
| `[interfaces.web].mode` / `route`           | `"adapter"` / `"/default-view"`                   | `app.toml:16-17`, `web/main.roc:2,12` (`App.program`)                                                                                                                      | Match                  |
| `[platforms].supported`                     | 8 targets (`roc-world` .. `roc-ssh`)              | `app.toml:20`, `program/main.roc`, `web/main.roc`, `stdio/main.roc:12` (`App.stdio_program`)                                                                               | Match                  |
| `[platforms].default_surface` / `line_mode` | `"semantic"` / `true`                             | `app.toml:21-22`, `stdio/build.sh:7` (`default-view-stdio`)                                                                                                                | Match                  |
| `[platforms].wasm_bundle`                   | `"web/default-view-web.wasm"`                     | `app.toml:23`, `web/build.sh:10` (`--output=default-view-web.wasm`)                                                                                                        | Match                  |
| `[platforms].purity`                        | `"pure"`                                          | `app.toml:24`, `program/main.roc:2` (`platform-pure.roc`, zero `plaza_wants`), `core/App.roc:143-144` (`wants = \|_model\| "{}"`)                                          | Discrepancy (see note) |
| `[platforms].permissions`                   | `["layout.self"]`                                 | `app.toml:25` declares non-empty `permissions` alongside `purity = "pure"` and empty `wants`; `"layout.self"` appears only as passive layout metadata (`core/App.roc:953`) | Discrepancy (see note) |

**Capability discrepancy note**: `app.toml:6,24-25` declares both `[app].purity = "pure"` and `[platforms].purity = "pure"` alongside non-empty `[platforms].permissions = ["layout.self"]`, whereas `program/main.roc:2,13` compiles against `platform-pure.roc` (zero `RocCap`, zero `plaza_wants`) and `core/App.roc:143-144` returns `wants = |_model| "{}"` unconditionally. Tracked for maintainer decision between clearing `permissions = []` (matching strict pure-app semantics) or formalizing passive layout-metadata permissions under `purity = "pure"`.
