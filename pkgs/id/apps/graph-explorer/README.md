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
- Arcade challenge mode: five escalating rounds derived only from the visible (read-authority-filtered) frame — node/ring/edge counts, `more` + non-tree edges, then polar angles (combined counts and the angle sum at level 2+) — with a HUD (goal/score/banked/level/round/lives/tries/streak), declared button row in the view, and `DANGER` warnings on the last try/life. Private or unreadable objects never enter a question, hint, HUD, or record.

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
- `challenge` — start a 5-round run (goal 600 at level 1, +100/level; 3 lives, 3 tries per round). Frame-changing commands lock while playing; read-only commands still work.
- `answer <n>` (or a bare number) — round base 100/150/200/250/300 (+50/level above 1) plus a 25-per-streak bonus; exhausting a round's tries costs a life. Win by finishing round 5 alive at or above the goal; grades S/A/B/C/D/F.
- `hint` — graph-specific hint plus answer parity, costing 30 points (deducted from score, remainder carried as a penalty on the next correct award).
- `next` — after a win, bank the score and start the next, harder level.
- `off` / `challenge off` / `quit` — leave the challenge (banked score and level are kept; unbanked score is forfeited). Idle `quit` still replies `BYE`.

Challenge state round-trips through snapshots (still `GE1`; legacy snapshots without challenge fields restore with the challenge off), and idle records/snapshots are byte-identical to the pre-challenge app.

## Build & Test

```bash
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
