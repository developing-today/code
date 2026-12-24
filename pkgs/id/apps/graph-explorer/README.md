# Graph Explorer (D5 Polar Radial Layout)

Pure, deterministic Obsidian-style D5 polar radial graph explorer in Roc (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`) declaring all eight platforms in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, web route `/graph-explorer`, and `wasm_bundle = "web/graph-explorer-web.wasm"`.

## Features

- D5 polar radial layout with `0..65535` integer angles, `ring == hop`, focus at `ring: 0, angle: 0`, and mathematically guaranteed zero per-ring angle collisions.
- Deterministic canonical sorting (permutation invariant: reversed input objects/links yield byte-identical frames and coordinates).
- Read-authority filtering with no existence oracle: private unreadable objects are omitted, and focusing a private vs nonexistent object returns byte-identical `focus_unavailable`.
- Strict validation: `radius` in `1..4` (`radius_out_of_range`), `budget` in `1..2000` (`budget_out_of_range`), `supersede` verb rejected (`verb_not_drawable`).
- Tracks `cuts: { budget, radius }`, per-node `more` truncation counter, `ignored_supersedes`, `skipped_unknown_verbs`, `claims_untrusted`, and `edited` badge on valid author supersede.
- All 5 canonical intents (`identify`, `identify-link`, `open`, `inspect-link`, `focus`) where `frame_changes` is `true` only on `focus`.
- §6 plain-text List/Tree floor with `<- reply:`, `-> quote:`, and `also linked:` markers and zero `0x1B` bytes.

## Commands

- `render`
- `intent <identify|identify-link|open|inspect-link|focus> <target_id>` (or shorthand `<intent> <target_id>`)
- `back`
- `zoom <1..4>`
- `budget <1..2000>`
- `expand <id>`
- `filter <verb|all>`
- `viewer <name>`
- `since <iso|none>`
- `quit`

## Build & Test

```bash
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
