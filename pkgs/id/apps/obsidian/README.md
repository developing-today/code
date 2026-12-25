# Obsidian Vault

Multi-platform Roc Zettelkasten vault and wiki app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Verbatim YAML frontmatter preservation (leading `---\n...\n---` only; mid-doc and unclosed `---` stay ordinary markdown).
- `[[wikilinks]]` extraction, derived backlink index, and graph edge counts.
- Composable 3-pane `id-layout` (`multi_side_panel`: vault files, editor, backlinks/graph) adapting to viewport breakpoints (`XL`/`LG`/`MD`/`SM`).
- Lossless UTF-8 `snapshot`/`restore` totality and Semantic JSON v1 (`Ui.render_json`) rendering.
- Escape-free line-oriented `roc-stdio` CLI (`note`, `get`, `backlinks`, `graph [export]`, `list`, `quit`).
- Arcade challenge mode (below): deterministic vault-graph rounds with lives, streak scoring, paid hints, and a win/lose grade.

## Arcade Challenge

Type `challenge` (or `play`) to start a run of 5 deterministic, escalating rounds over a fixed puzzle vault (the run never reads or mutates your notes): link hunt → backlink count → frontmatter tag → two-hop trail → double link. Correct answers by round: **2, 4, 1, 3, 4**.

- **Commands:** `challenge`/`play` start (or restart); `answer <n>` or a bare `1`–`4` answers; `hint` shows a hint for 40 points off that round's reward (repeat hints in the same attempt are free); `next` advances to a harder round after a win or retries the same round after a loss; `quit`/`lab` exits back to the vault; `help` lists commands (plus the HUD mid-run). The same words work as raw world text and as JSON actions (`{"kind":"challenge"}`, `{"kind":"answer","value":2}`, `{"kind":"action","action":"next"}`).
- **Rules:** 3 lives — a wrong answer costs a life and the round (the correct answer is only revealed when the run ends). Scoring per cleared round is `100 × round + 25 × current streak − hint penalty`; a perfect run scores 1750. Grades: S ≥ 1600, A ≥ 1300, B ≥ 1000, C for any other win; D/F for a loss (D if at least 3 rounds were cleared).
- **HUD:** goal, round, score, lives, and streak appear in the stdio reply and in the layout view's Arcade Challenge panel, with a `DANGER: last life` warning at 1 life. The panel declares a `[Challenge] [Hint] [Next] [Help]` button row (`Ui.button` nodes plus matching `Ui.action` declarations) so host default controls, the text box, and terminal surfaces all drive the game.
- **Compatibility:** all existing commands and note behaviour are unchanged while idle (idle raw text, including a bare digit, still saves a note; idle stdio `quit` still replies `BYE`). Idle `records` and `snapshot` output are byte-identical to the pre-arcade forms; challenge state is stored only in additive `ch_*` snapshot fields (and an additive `challenge` records field) while a run is live or finished, and legacy snapshots without those fields restore as idle.

## ID Graph

- Permissions: `["notes", "graph", "graph.read", "layout.self"]` (`purity = "impure"`).
- `graph` keeps returning the summary (`GRAPH notes=<n> edges=<e>`).
- `graph export` emits newline-delimited `id.obsidian/v1` triples (`subject<TAB>predicate<TAB>json_object`) for every note (`type`, `name`, `policy`, `has_frontmatter`, `link_count`) and outgoing wikilink edge (`links_to`). Note bodies are omitted to match `records(model).notes`. Empty vaults return `GRAPH_EXPORT empty`.
- `records(model)` includes the same triple stream under the non-breaking `"graph_records"` JSON field (empty string when no notes exist).
- Subject identifiers use `id.obsidian/v1:note:<encoded_name>` with percent-encoding for bytes outside `[A-Za-z0-9._-]`.

## Manifest & Platform Summary (`app.toml`)

- **App ID / Name / Version:** `obsidian` / Vault / `0.1.0`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/obsidian"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`
- **Web WASM bundle:** `web/obsidian-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["notes", "graph", "graph.read", "layout.self"]` (note: `core/App.roc` `wants` currently subscribes only to `["notes"]` with empty `requests`)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/obsidian/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/obsidian/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/obsidian/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/obsidian/stdio/build.sh
```

`core/App.roc` includes 15 inline `expect` checks covering frontmatter, wikilinks, backlinks, graph triple export, and the arcade mode (win and lose played to completion, hint cost, `next` harder/retry, mid-run snapshot round-trip, legacy snapshot restore, idle snapshot/records identity, and world/JSON command routing).
