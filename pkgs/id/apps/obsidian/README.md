# Obsidian Vault

Multi-platform Roc Zettelkasten vault and wiki app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Verbatim YAML frontmatter preservation (leading `---\n...\n---` only; mid-doc and unclosed `---` stay ordinary markdown).
- `[[wikilinks]]` extraction, derived backlink index, and graph edge counts.
- Composable 3-pane `id-layout` (`multi_side_panel`: vault files, editor, backlinks/graph) adapting to viewport breakpoints (`XL`/`LG`/`MD`/`SM`).
- Lossless UTF-8 `snapshot`/`restore` totality and Semantic JSON v1 (`Ui.render_json`) rendering.
- Escape-free line-oriented `roc-stdio` CLI (`note`, `get`, `backlinks`, `graph [export]`, `list`, `quit`).
- Arcade challenge mode (below): seed-rotated vault-graph rounds with lives, streak scoring, paid hints, and a win/lose grade.

## Arcade Challenge

Type `challenge` (or `play`) to start a run of 5 escalating rounds over a fixed puzzle vault (the run never reads or mutates your notes): link hunt → backlink count → frontmatter tag → two-hop trail → double link. The init seed rotates each round's choice order, and every restart advances the rotation, so correct answer positions vary by seed and by run instead of being memorisable.

- **Commands (case-insensitive on every surface):** `challenge`/`play` start, or restart after a finished run (mid-run it is rejected with an explanation rather than wiping the run — `quit`/`lab` first); `answer <n>` or a bare `1`–`4` answers; `hint` shows a hint for 40 points off that round's reward (repeat hints in the same round are free, and the penalty carries into a retry after a lost attempt, so failing never refunds a hint); `next` advances to a harder, higher-base round after a win or retries the same round after a loss; `quit`/`lab` exits back to the vault; `help` lists commands (plus the HUD mid-run). Extra arguments and unknown commands/actions are rejected with explanatory `ERR:` feedback, never silence. The same words work as raw world text (while a run is live or finished, all raw text routes to the game, so a typo cannot silently overwrite the active note) and as JSON actions (`{"kind":"challenge"}`, `{"kind":"answer","value":2}`, `{"kind":"answer 2"}`, `{"kind":"action","action":"next"}`).
- **Rules:** 3 lives — a wrong answer costs a life and the round (the correct answer is only revealed when the run ends). Scoring per cleared round is `100 × round + 25 × current streak − hint penalty`; a perfect run scores 1750 and the worst possible win 1450. Grades: S ≥ 1700, A ≥ 1600, B ≥ 1500, C for any other win; D/F for a loss (D if at least 3 rounds were cleared) — every band is reachable.
- **HUD/buttons:** goal, round (with title and base points), score, lives, and streak appear in the stdio reply and in the layout view's Arcade Challenge panel, with a `DANGER: last life` warning at 1 life. The HUD declares a state-aware `Buttons:` row listing the exact command strings valid in the current phase (e.g. `Buttons: answer 1 | answer 2 | answer 3 | answer 4 | hint | quit` while playing; `Buttons: next | quit` between rounds; `Buttons: challenge | help` while idle), and the panel declares matching `Ui.button`/`Ui.action` entries including Answer 1–4 and Quit, so a run is completable button-only and host default controls, the text box, and terminal surfaces all drive the game.
- **Compatibility:** existing commands and note behaviour are unchanged while idle (idle raw text, including a bare digit, still saves a note; idle stdio `quit` still replies `BYE`). Idle `records` and `snapshot` output are byte-identical to the pre-arcade forms; challenge state is stored only in additive `ch_*` snapshot fields (including `ch_variant`/`ch_seed`) and an additive `challenge` records field while a run is live or finished. Legacy snapshots without those fields restore as idle, and legacy mid-run snapshots restore under the original choice order. Restore validates that a stored challenge state is actually reachable (phase/round/cleared/lives/streak relations, hint flag paired with its exact penalty, score within reachable bounds) — forged wins, resurrected lives, or free hints restore as idle with notes preserved, and the transient HUD message is never restored.

## ID Graph

- Permissions: `["notes", "graph", "graph.read", "layout.self"]` (`purity = "impure"`).
- `graph` keeps returning the summary (`GRAPH notes=<n> edges=<e>`).
- `graph export` emits newline-delimited `id.obsidian/v1` triples (`subject<TAB>predicate<TAB>json_object`) for every note (`type`, `name`, `policy`, `has_frontmatter`, `link_count`) and outgoing wikilink edge (`links_to`). Note bodies are omitted to match `records(model).notes`. Empty vaults return `GRAPH_EXPORT empty`.
- `records(model)` includes the same triple stream under the non-breaking `"graph_records"` JSON field (empty string when no notes exist).
- Subject identifiers use `id.obsidian/v1:note:<encoded_name>` with percent-encoding for bytes outside `[A-Za-z0-9._-]`.

## Manifest & Platform Summary (`app.toml`)

- **App ID / Name / Version:** `id = "obsidian"`, `name = "Vault"`, `version = "0.1.0"`
- **Genres:** `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/obsidian"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`
- **Web WASM bundle:** `web/obsidian-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["notes", "graph", "graph.read", "layout.self"]` (note: `core/App.roc` `wants` subscribes to `[]` when `model.local_only` is true and `["notes"]` otherwise, with empty `requests`)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/obsidian/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/obsidian/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/obsidian/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/obsidian/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app obsidian
```

`core/App.roc` includes 28 inline `expect` checks covering frontmatter, wikilinks, backlinks, graph triple export, and the arcade mode (win and lose played to completion, a button-only JSON win, seed-rotated answer positions across restarts, hint cost including carry-over into a retry, `next` harder/retry, grade-band reachability, mid-run snapshot round-trip, forged-snapshot rejection, legacy snapshot restore, idle snapshot/records identity, case-insensitive commands, explanatory rejection of invalid input, and world/JSON command routing).

## Host ABI & Platform Contracts

- **Canonical ABI specs:** [`roc-world` ABI](../../examples/roc-world/ABI.md) and [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md)
- **Manifest ([`app.toml`](app.toml)):** `id = "obsidian"`, `name = "Vault"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/obsidian"`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/obsidian-web.wasm"`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Target bindings:** [`program/main.roc`](program/main.roc) (`App.program` on `roc-world`), [`web/main.roc`](web/main.roc) (`App.program` on `roc-web-wasm`), and [`stdio/main.roc`](stdio/main.roc) (`App.stdio_program` on `roc-stdio`)
- **Purity & host wants:** `purity = "impure"`, `permissions = ["notes", "graph", "graph.read", "layout.self"]` (`app.toml:22-23`); [`core/App.roc`](core/App.roc) (`core/App.roc:1046-1052`) defines `wants = |model|` returning `{"v":1,"subscribe":[],"requests":[]}` when `model.local_only` is true and `{"v":1,"subscribe":["notes"],"requests":[]}` otherwise under the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) (subscribing to `notes` in live mode with empty `requests`, emitting `graph_records` passively in `records()`, and emitting no runtime `layout.self` requests)

## Offline preview

Launch with seed `18446744073709551615` (U64 max) to use seed-zero rules without live subscriptions or requests. Try `hello vault` as participant 1. Offline snapshots carry `"local_only":true` alongside the usual saved data. Ordinary launches and older saves keep their live subscriptions.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.

## Manifest (`app.toml`) Audit

Line-by-line parity check of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (1,856 lines, 28 inline `expect` checks at `L1304-1838`), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and [`web/build.sh`](web/build.sh) on `2027-01-01T10:57:01Z` (`origin/main` `e65301cee09d`, producer `Gemini`):

| Manifest Key                                | Declared Value (`app.toml`)                       | Verified Source / Contract                                                                                                                               | Status                      |
| ------------------------------------------- | ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------- |
| `[app].id` / `name` / `version`             | `"obsidian"` / `"Vault"` / `"0.1.0"`              | `app.toml:2-4`, `README.md` title                                                                                                                        | Match                       |
| `[app].primary_genre` / `genres`            | `"productivity"` / `["productivity", "dev-tool"]` | `app.toml:6-7`                                                                                                                                           | Match                       |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                      | `app.toml:10-11`, `program/main.roc:2,10` binds `App.program` (`core/App.roc:101`), `program/build.sh:9` (`obsidian.wasm`)                               | Match                       |
| `[interfaces.web].mode` / `route`           | `"adapter"` / `"/obsidian"`                       | `app.toml:14-15`, `web/main.roc:2,10` (`App.program`)                                                                                                    | Match                       |
| `[platforms].supported`                     | 8 targets (`roc-world` .. `roc-ssh`)              | `app.toml:18`, `program/main.roc`, `web/main.roc`, `stdio/main.roc:10` (`App.stdio_program` at `core/App.roc:108`)                                       | Match                       |
| `[platforms].default_surface` / `line_mode` | `"semantic"` / `true`                             | `app.toml:19-20`, `stdio/build.sh:9` (`obsidian-stdio`)                                                                                                  | Match                       |
| `[platforms].wasm_bundle`                   | `"web/obsidian-web.wasm"`                         | `app.toml:21`, `web/build.sh:9` (`--output=obsidian-web.wasm`)                                                                                           | Match                       |
| `[platforms].purity`                        | `"impure"`                                        | `app.toml:22`, `wants` (`core/App.roc:1046-1052`) subscribes to `["notes"]` when not `local_only`                                                        | Match                       |
| `[platforms].permissions`                   | `["notes", "graph", "graph.read", "layout.self"]` | `app.toml:23`; `wants` subscribes to `"notes"` at runtime (`core/App.roc:1051`), emits `graph_records` passively, and issues zero `layout.self` requests | Note (see Host ABI section) |
