# Bill Split

Enter `split 42.50 3 18` to share a $42.50 bill among three people with an 18% tip. Two people pay $16.72 each and one pays $16.71. Together they pay exactly $50.15.

Use a dollar amount from `0` to `999999.99` (up to two decimal places), `1` to `100` people, and a whole tip percentage from `0` to `100`. Use a period for cents and omit currency and percent signs. The tip rounds once to the nearest cent, with half a cent rounded up. The largest and smallest shares differ by at most one cent. Inputs are single-line and limited to 160 UTF-8 bytes (multiline input is rejected). Invalid entries leave the previous split intact.

## Challenge rounds

`challenge` starts a graded arcade mode on top of the splitter: each round states a bill, a headcount, and an exact target total — find the whole tip percent that hits it, e.g. `Goal R1/8 Lv1: split $40.00 among 4 to hit $48.00 total.` Answer with the normal `split <bill> <people> <tip_pct>` command. The view always shows the goal line, a live `Score / Solved / Streak / Attempts / Hints` line, and a danger/warning line (`Danger: OVER target by $2.00`, under-target, wrong bill/people, or exact-but-uneven shares), plus the declared button row `[Challenge] [Hint] [Next] [Reset]`.

- Eight escalating rounds rotate: $40/4 → $48.00, $60/3 → $69.00, $75/5 → $90.00, $50/4 → $59.00, $42.50/3 → $50.15 (uneven shares), $120/6 → $146.40, $99.99/4 → $114.99 (half-cent tip rounding), $200/8 → $250.00. After round 8 the table rotates at level 2, worth more points.
- Scoring: 100 points per clear at level 1 (+25 per extra level), −15 per hint, −10 per extra attempt, floor 10. Grades: S ≥ 100, A ≥ 85, B ≥ 70, otherwise C. Re-entering the winning split after a clear awards nothing twice.
- `hint` first narrows the tip to a ±5% range, then reveals the exact tip and the full command (max two charged hints per round). `next` advances after a clear, or skips the round and resets the streak. `challenge` mid-round resumes without resetting attempts. `reset` clears the calculation, workspace, and all challenge progress.
- Illegal input is rejected with feedback and no state change: `hint`/`next` before starting, extra words after `challenge`/`hint`/`next`, unknown commands, and invalid splits (which do not consume an attempt).

Word and button aliases are canonicalised before the command is dispatched, logged, or snapshotted, so tapes and snapshots only ever contain canonical commands: `play`/`start`/`game`/`[Challenge]` → `challenge`, `h`/`clue`/`[Hint]` → `hint`, `skip`/`n`/`[Next]` → `next`, `restart`/`[Reset]` → `reset`, `demo`/`[Example]` → `example`, `divide`/`share` → `split`, `[Help]` → `help`. Only the first word is rewritten, so a preset named `play` keeps its name.

## Commands and snapshots

- `split <amount> <people> <tip_pct>` — compute total, tip, and per-person shares (also the challenge answer).
- `challenge` / `hint` / `next` — start or resume a round, get a hint, advance/skip a round.
- `example` — load `split 42.50 3 18`.
- `reset` — clear the calculation, workspace, and challenge state back to the initial prompt.
- `help` — display usage and workspace command help.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Preset loads and undo/redo replay restore the calculation only; challenge progress is preserved, never rewound. `snapshot` emits a plain legacy command (for example `split 42.50 3 18`) when only a single default calculation is active and no challenge is in progress, and encodes full workspace state with a tab-delimited, percent-encoded `ws1` header when presets, history, pins, or undo/redo entries are present. Challenge progress rides additively as a `;ch=<round>,<score>,<solved>,<attempts>,<hints>,<streak>,<cleared>` suffix on the `ws1` command. `restore` accepts legacy `split ...` strings (restoring as a free splitter), `ws1` snapshots with or without the challenge suffix (up to 65,536 UTF-8 bytes), and falls back to the initial empty state for invalid or unrecognized inputs.

## Platforms and manifest

Declared in `app.toml` (`id = "bill-split"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web adapter route `/bill-split`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/bill-split-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and defines 25 `expect` checks)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

With both Bill Split and Recipe Scaler web bundles built, run `node ../../examples/roc-web-wasm/test/portions.mjs` to exercise the browser ABI.
