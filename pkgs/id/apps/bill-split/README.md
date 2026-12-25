# Bill Split

Enter `split 42.50 3 18` to share a $42.50 bill among three people with an 18% tip. Two people pay $16.72 each and one pays $16.71. Together they pay exactly $50.15.

Use a dollar amount from `0` to `999999.99` (up to two decimal places), `1` to `100` people, and a whole tip percentage from `0` to `100`. Use a period for cents and omit currency and percent signs. The tip rounds once to the nearest cent, with half a cent rounded up. The largest and smallest shares differ by at most one cent. Inputs are single-line and limited to 160 UTF-8 bytes (multiline input is rejected); tabs and extra spaces between words are accepted. Invalid entries leave the previous split intact and explain what to fix, including a usage line when `split` has the wrong number of words.

## Challenge rounds

`challenge` starts a graded arcade campaign on top of the splitter: each round states a bill, a headcount, and an exact target total — find the whole tip percent that hits it. Answer with the normal `split <bill> <people> <tip_pct>` command. The view always shows the goal line, a live `Score / Solved / Streak / Attempts / Hints / Fails` line, and a danger/warning line (`Danger: OVER target (close)`, under-target `(far)`, wrong bill/people, round lost, game over, or exact-but-uneven shares — distance is banded close/far, never the exact amount, so one probe cannot hand over the exact tip correction), plus a state-aware declared button row whose labels are verbatim working commands: `Buttons: [challenge] [example] [help] [reset]` before a campaign, `[hint] [next] [reset] [help]` in a live round, `[next] [example] [reset] [help]` after a clear, `[next] [reset] [help]` after a loss, and `[reset] [help]` at game over. The layout header states the goal and danger (`GOAL: clear 8 rounds. DANGER: 5 attempts/round, 3 fails = GAME OVER.`).

- Eight escalating rounds form a campaign; clearing all eight wins it (`CHAMPION`, with a final grade over the 800-point maximum), and `next` then continues into endless higher levels. The run's seed rotates the round table and nudges the bills, so seeded runs are not identical replays; each level past the first multiplies bills and raises tip percents instead of repeating the same rounds. An exact whole-percent answer always exists.
- You have **5 scored attempts per round** (a correct fifth attempt still clears). Running out loses the round, resets the streak, and records a fail; **3 failed rounds end the campaign** in `GAME OVER`, after which `challenge`/`next`/`hint` refuse and `reset` restarts (the free splitter still works). A lost round cannot be cleared late.
- Scoring: 100 points per clear at level 1 (+25 per extra level), −15 per hint, −10 per extra attempt, floor 10. Grades are relative to the level base (S = full base, A = base−15, B = base−30, otherwise C), so higher levels do not hand out S for a hinted clear. Re-entering the winning split after a clear awards nothing twice.
- `hint` first narrows the tip to a ±5% range, then reveals the exact tip and the full command (max two charged hints per round; asking again repeats the paid reveal at no extra charge and says so). `next` advances after a clear or a loss; skipping a live round records a fail and resets the streak (so higher-level rounds cannot be farmed by skipping), and a third skip ends the campaign in `GAME OVER` with a final grade. `challenge` mid-round resumes without resetting attempts. `reset` clears the calculation, workspace, and campaign progress but keeps the seed, so a seeded campaign restarts identically.
- No free peeks during a live round: `example` is locked until the round is cleared, `history`/`export`/`compare`/`presets` are locked (they would echo saved splits or their summaries verbatim), and replaying a saved split via preset load or undo/redo counts as one scored attempt when it changes the calculation — the same price as submitting it, restated in the reply (`Replay counts as attempt 1/5`, plus round-lost/game-over when that was the last attempt) — and never clears the round by itself. The example split is not any round's answer.
- Illegal input is rejected with feedback and no state change: `hint`/`next` before starting, extra words after `challenge`/`hint`/`next`/`help`/`example`/`reset`/`compare`, unknown commands, and invalid splits (which do not consume an attempt).

Word and button aliases are canonicalised before the command is dispatched, logged, or snapshotted, so tapes and snapshots only ever contain canonical commands: `play`/`start`/`game`/`[challenge]` → `challenge`, `h`/`clue`/`[hint]` → `hint`, `skip`/`n`/`[next]` → `next`, `restart`/`[reset]` → `reset`, `demo`/`[example]` → `example`, `divide`/`share`/`[split]` → `split`, `[help]` → `help`. Any capitalisation works (`PLAY`, `ChAlLeNgE`, `[HiNt]`, `SPLIT`, `Preset SAVE Dinner`, `pin A`, `export CSV`, `history CLEAR`); only the command and subcommand words are rewritten, so a preset named `play` or `Dinner` keeps its exact name.

## Commands and snapshots

- `split <amount> <people> <tip_pct>` — compute total, tip, and per-person shares (also the challenge answer).
- `challenge` / `hint` / `next` — start or resume a round, get a hint, advance/skip a round.
- `example` — load the example split (locked during an uncleared challenge round).
- `reset` — clear the calculation, workspace, and campaign state back to the initial prompt, keeping the seed.
- `help` — display usage and workspace command help.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Preset loads and undo/redo replay restore the calculation only; campaign progress is preserved, never rewound (but see the live-round attempt charge above). `snapshot` emits a plain legacy command (for example `split 42.50 3 18`) when only a single default calculation is active, no campaign is in progress, and the seed is the default; otherwise it encodes full workspace state with a tab-delimited, percent-encoded `ws1` header. Campaign progress rides additively as a `;ch=<round>,<score>,<solved>,<attempts>,<hints>,<streak>,<cleared>,<seed>,<fails>,<failed>` suffix on the `ws1` command. `restore` accepts legacy `split ...` strings (restoring as a free splitter), `ws1` snapshots with no suffix, with the current ten-field suffix, or with the older seven-field suffix (seed/fails/failed default to a fresh unseeded campaign), up to 65,536 UTF-8 bytes. Suffix fields are validated for reachability in real play — round cap, hint/fail limits, attempts never above the per-round limit (a fifth attempt must have cleared or failed the round), solved/streak/score consistency (including solved+fails within the round and scores in multiples of five), no clear without a solve and no solve without a clear — so a hand-edited snapshot cannot mint score or overflow later arithmetic; invalid or unrecognized inputs fall back to the initial empty state.

## Platforms and manifest

Declared in `app.toml` (`id = "bill-split"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web adapter route `/bill-split`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/bill-split-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and defines 37 `expect` checks)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

With both Bill Split and Recipe Scaler web bundles built, run `node ../../examples/roc-web-wasm/test/portions.mjs` to exercise the browser ABI.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
