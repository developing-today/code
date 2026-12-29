# Codenames

A deterministic hidden-information word game for Plaza on `roc-world`, `roc-web-wasm`, line-oriented `roc-stdio`, and the gateway targets `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`. Each board has 25 words: nine red agents, eight blue agents, seven neutral cards, and one assassin. Spymasters see the answer key; operatives and spectators see `hidden` on unrevealed cells until the match ends and `reveal` is run. The key is committed at setup with SHA-256 (`codenames-v1|<seed>|<comma-separated-key>`) and `reveal` reports `commitment=ok` or `commitment=mismatch`.

## Solo arcade mode (default)

You are the red operative. Press **[Hint]** (or type `hint` / `solo`) and a CPU spymaster clues you from the codebook: the clue is a category name (`ANIMAL`, `TOOL`, `PLACE`, …) plus how many red words fit it, or `INITIAL-X` when no safe category covers a red word. You get `count + 1` guesses; type a cell number, a bare number, or the word itself (`guess ice cream`). Any wrong card — neutral or blue — ends your turn, and then a CPU blue team clues and guesses against you before the CPU spymaster clues you again. No viewer switching, ever.

- **Goal:** find all 9 red words before blue finds its 8, before your turn clock empties, and never touch the assassin (instant loss).
- **Clock:** 10 red turns in round 1, one fewer per round down to 6. `CLOCK WARNING` shows at 2 or fewer; running out loses to blue.
- **Score:** a correct agent pays `100 + 25 × streak step` (streak bonus capped at +100), banking a turn with **[End]** after finding an agent pays +25, a neutral card costs 25, a blue card costs 50 (and counts for blue), the assassin costs 300, and winning pays 500 plus 50 per clock turn remaining. Scores floor at 0 and carry across rounds; the CPU scores on the same formula, so the race is always visible.
- **Rounds:** after a match, **[Next]** deals a fresh board one round harder — the CPU blue spymaster's clue cap grows (2, then 3, then 4; from round 4 it also gets the +1 bonus guess), its operatives guess sharper, and your clock shrinks. **[Reset]** restarts the current board from scratch (score and round reset too).
- Boards are dealt from five seed-chosen codebook categories (294 categorized words), so boards cluster and category clues can cover two or three agents — but look-alike words of other colors share categories, and the CPU spymaster never clues a category the assassin shares while a safe category remains. `codebook` lists the categories; `status` restates the goal and score.

Peeking ends the run: switching `as` a spymaster while solo is active turns solo off and hands over to hotseat.

## Hotseat mode

`hotseat` (aliases `2p`, `versus`, `mode hotseat`) restores manual two-team play: each team's spymaster gives a one-word clue and a count (`1..9`, granting `count + 1` guesses), operatives guess until they pass, run out of guesses, or uncover the opposing team, a neutral card, or the assassin. There is no clock in hotseat. `solo` hands blue and the red clue back to the CPU.

`init(seed)` normalizes seed `0` to `1`, starts on `team = "red"`, `phase = "clue"`, `viewer = "red-agent"`, `mode = "solo"` (CPU engages on the first `hint`/`solo`, so a manual game is never hijacked).

## Commands

Buttons are declared in the view text and change with the phase — `[Hint] [Hotseat] [Codebook] [Reset] [Help]` while awaiting a clue, `[End] [Hint] [Codebook] [Reset] [Help]` while guessing, `[Reveal] [Next] [Reset] [Help]` after the match. The text box always works too.

Gameplay commands declared in `app.toml` (`[interfaces.cli]`):

- `as red-spymaster|red-agent|blue-spymaster|blue-agent|spectator` switches the active viewer role
- `clue <word> <count>` gives a clue with `count` in `1..9` (active team's spymaster in `clue` phase; grants `count + 1` guesses)
- `guess <1..25>` reveals a numbered card (active team's operative in `guess` phase)
- `end` passes remaining guesses to the other team (active team's operative in `guess` phase; +25 bank bonus if an agent was found this turn)
- `reveal` publishes the key after `phase == "over"` and reports `commitment=ok` or `commitment=mismatch`

Additional interactive commands handled by `core/App.roc`:

- `hint` engages solo and gives/repeats the CPU clue
- `solo` / `hotseat` switch between CPU and manual play
- `next` starts the next, harder round after a match (score carried over)
- `codebook` lists the CPU clue categories; `status` shows goal and score
- `reset` returns to `init(seed)` for the current board
- `help` / `usage` print the command summary; `quit` emits `BYE codenames`

Aliases are normalized to one canonical command before they reach history, so snapshots and replays tape identically however a command was typed: `pass`/`done` → `end`, `g`/`pick`/`tap` → `guess`, a bare number or board word → `guess <cell>`, `guess <word>` resolves the word (any case, spaces/hyphens optional), `cpu`/`spymaster` → `hint`, `1p`/`mode solo` → `solo`, `2p`/`versus` → `hotseat`, `rematch`/`again` → `next`, `restart` → `reset`, `show` → `reveal`, `red-spy`/`blue-op` → the full role names, clue counts accept `one`…`nine`, and command case is ignored. Clues are rejected with `ERROR: clue_word_on_board` when they match a word on the board, ignoring case and spacing.

## Projection, records, and snapshots

- **View/layout:** `view` and `layout` render the header (round, mode, team, phase, short commitment), a live score line (both scores and agent counts, streak, clock, guesses left, match-point/clock warnings), the current clue, a per-role action line (`ACTION: hint for CPU spymaster clue`, `ACTION: clue <word> <count>`, `ACTION: guess <1..25> or end`, `ACTION: reveal`, `READ ONLY: follow the clue and revealed words`, or `WAIT: <team> <phase>`), the button row, the per-viewer board projection, the latest message, and the last two journal entries. Operatives and spectators never receive unrevealed key labels. `stdio_view` renders the same header, score, clue, buttons, board, and message for the text box.
- **Wants & manifest (`app.toml`):** `core/App.roc:220` defines `wants = |_model| "{}"` (pure app; `app.toml` declares `id = "codenames"`, `name = "Codenames"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.cli] commands = ["as", "clue", "guess", "end", "reveal"]`, `[interfaces.web] mode = "adapter"`, `route = "/codenames"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/codenames-web.wasm"`, `purity = "pure"`, and `permissions = []`).
- **Records:** `records` emits JSON with `app_id`, `phase`, `team`, `commitment`, `opened` (1-based cell numbers), `journal`, `winner`, `steps`, `mode`, `round`, `score_red`, `score_blue`, `streak`, `best_streak`, and `turns_left` — never the unrevealed key.
- **Snapshots:** `snapshot` emits `{ "version": "CODENAMES2", "seed", "history" }` where `seed` is the origin seed of the run and `history` is the canonical command tape, so rounds dealt by `next` replay exactly. `restore` replays `history` from `init(seed)`; legacy `CODENAMES1` snapshots restore onto their original consecutive-slice board and manual game (no CPU joins a tape that never pressed `hint`), and invalid JSON or a mismatched version falls back to `init(1)`.

## Build and test

All rules, projections, and 30 inline `expect` tests live in `core/App.roc`, including a full solo playthrough to completion, the next-round escalation, alias canonicalization, snapshot roundtrips (current and legacy), and the hidden-information oracles. `program/main.roc` is the `roc-world` source entrypoint (`program/build.sh` delegates to `pkgs/id/scripts/build-midway.sh`, while `web/build.sh` and `stdio/build.sh` are standalone build scripts). From the repository root inside the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/codenames/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/codenames/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/codenames/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/codenames/stdio/build.sh
```

- `web/build.sh` builds `web/codenames-web.wasm`.
- `stdio/build.sh` builds `stdio/codenames-stdio`.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, `core/App.roc:57-67`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, `core/App.roc:57-67`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, `core/App.roc:68-77`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability wants contract:**
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol) —
  `core/App.roc:219-220` returns `"{}"` (`wants = |_model| "{}"`), matching `purity = "pure"`
  and `permissions = []` in `app.toml:25-26`.
