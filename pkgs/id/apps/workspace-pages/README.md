# Workspace Pages

Multi-platform Roc workspace & structured database pages app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Workspace pages with typed blocks (`heading`, `todo`, `bullet`, `text`).
- Structured database rows with status filters and numeric point rollups.
- Idempotent markdown / external-ID import.
- Composable `id-layout` sidebar + workspace view rendered as Semantic JSON v1.
- Escape-free `roc-stdio` line protocol (`page`, `open <page_id>`, `block`, `row`, `filter`, `import`, `list`, `challenge`, `quit`).
- Challenge mode: a 6-round escalating quiz about this workspace's own behaviour (see below).

Use a page ID from the workspace sidebar (for example `p1`) to select that page with `open p1` or `{"kind":"OpenPage","page_id":"p1"}`. Block commands without an explicit JSON page ID write to the selected page.

## Challenge mode

Type `challenge` (or press `[Challenge]` in the idle view; JSON: `{"kind":"challenge"}`) to start a 6-round multiple-choice quiz about this app's own commands and behaviour — block kinds, page-title fallbacks, database rollups, idempotent import, the active page, and markdown block parsing. Rounds are worth 100/150/200/250/300/400 points, plus 25 per current streak on a correct answer. Answer with `answer <n>` or a bare `1`-`4` (JSON: `{"kind":"answer","n":2}`); the HUD shows level, round, score, banked score, lives, streak and correct count, with the button row `[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]`. A wrong answer costs 1 of 3 lives and advances (`DANGER: last life!` warns at 1 life; running out loses at once). `hint` costs 25 points, once per round. Finishing round 6 with at least 4/6 correct wins, graded S (6/6), A (5/6), B (4/6 with score >= 600) or C. After game over, `next` banks the score into a harder run (level +1: +50 points per question, answer positions rotated, lives restored to 3); mid-game `next` just prompts you to answer first. `challenge off` or `quit` while playing exits back to the workspace. When no challenge is active, records and snapshots are byte-identical to the pre-challenge format and legacy `NOT1` snapshots restore exactly; challenge state is only serialized (as `ch_*` fields) while a run is active.

## Platforms and build

[`app.toml`](app.toml) (`id = "workspace-pages"`, `name = "Workspace Pages"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "collaboration"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/workspace-pages`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["notes", "layout.self"]`, and `wasm_bundle = "web/workspace-pages-web.wasm"`. In [`core/App.roc`](core/App.roc) (`core/App.roc:808-814`), `wants` subscribes to `["notes"]` (`{"v":1,"subscribe":["notes"],"requests":[]}` in live mode or `{"v":1,"subscribe":[],"requests":[]}` in offline preview mode per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), without emitting runtime `layout.self` requests) and defines 12 `expect` checks.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
# From the repository root:
python3 -I pkgs/id/scripts/roc_app_census.py --check --app workspace-pages
```

Even-numbered challenge levels open with questions on first-page IDs and unknown block kinds.

## Offline preview

Launch with seed `18446744073709551615` (U64 max) to use seed-zero rules without live subscriptions or requests. Try `page Spec` as participant 1. Offline snapshots carry `"local_only":true` alongside the usual saved data. Ordinary launches and older saves keep their live subscriptions.

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc))**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program` at `core/App.roc:90`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc))**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program` at `core/App.roc:90`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio ([`stdio/main.roc`](stdio/main.roc))**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program` at `core/App.roc:97`) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capabilities ([`core/App.roc`](core/App.roc), lines `808-814`)**: emits `{"v":1,"subscribe":["notes"],"requests":[]}` in live mode (and `{"v":1,"subscribe":[],"requests":[]}` in offline preview mode) per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); [`app.toml`](app.toml) (`app.toml:22-23`) declares `purity = "impure"` and `permissions = ["notes", "layout.self"]` (note: `wants` does not currently emit runtime `layout.self` requests).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T19:17:45Z` (`origin/main` `ad39976d0a28`, producer `Gemini`, 1 capability over-declaration discrepancy noted):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                        | Verified source / contract alignment                                                                                                                                                                                                                                                                     |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "notion"`, `name = "Notion Workspace"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "collaboration"]`                                                                  | Matches `records` `"app_id":"notion"` (`core/App.roc:823`) and directory `pkgs/id/apps/notion/`.                                                                                                                                                                                                         |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                        | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:90`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) builds `program/notion.wasm`.                                                                                     |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/notion"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) builds `web/notion-web.wasm` and runs `wasm_size_budget`.                                                                                       |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/notion-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `App.stdio_program` (`core/App.roc:97`); [`stdio/build.sh`](stdio/build.sh) builds `stdio/notion-stdio`. `core/App.roc` has 12 inline `expect` checks (`L915-1074`).                                                                                    |
| `[platforms]` (capabilities) | `purity = "impure"`, `permissions = ["notes", "layout.self"]`                                                                                                                                                      | **Discrepancy flagged:** `wants` (`core/App.roc:808-814`, tested at `L1082-1088`) emits `{"v":1,"subscribe":["notes"],"requests":[]}` in live mode (and `[]` in offline preview) and never requests `layout.self`; layout composition is pure in-process via `layout.Layout` (`core/App.roc:4,713-728`). |
