# Codenames

A deterministic two-team word game for Plaza on `roc-world`, `roc-web-wasm`, line-oriented `roc-stdio`, and the gateway targets `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`. Red and blue each have a spymaster and operatives. The spymaster gives a one-word clue and a count (`1..9`); operatives receive `count + 1` guesses to uncover numbered words until they pass, run out of guesses, or uncover the opposing team, a neutral card, or the assassin.

Each board has 25 words drawn deterministically from the built-in word bank: nine red agents, eight blue agents, seven neutral cards, and one assassin. `init(seed)` normalizes seed `0` to `1`, starts on `team = "red"`, `phase = "clue"`, and `viewer = "red-agent"`, and commits the shuffled board key with SHA-256 (`codenames-v1|<seed>|<comma-separated-key>`). Spymasters see the key; operatives and spectators see `hidden` on unrevealed cells until the match ends and `reveal` is run.

## Commands

Gameplay commands declared in `app.toml` (`[interfaces.cli]`):

- `as red-spymaster|red-agent|blue-spymaster|blue-agent|spectator` switches the active viewer role
- `clue <word> <count>` gives a clue with `count` in `1..9` (active team's spymaster in `clue` phase; grants `count + 1` guesses)
- `guess <1..25>` reveals a numbered card (active team's operative in `guess` phase)
- `end` passes remaining guesses to the other team (active team's operative in `guess` phase)
- `reveal` publishes the key after `phase == "over"` and reports `commitment=ok` or `commitment=mismatch`

Additional interactive commands handled by `core/App.roc`:

- `help` prints the command summary
- `quit` emits `BYE codenames`

Clues are rejected with `ERROR: clue_word_on_board` when they match a word on the board, ignoring ASCII letter case.

## Projection, records, and snapshots

- **Layout:** `layout` renders the header, a per-role action line (`ACTION: clue <word> <count>`, `ACTION: guess <1..25> or end`, `ACTION: reveal`, `READ ONLY: follow the clue and revealed words`, or `WAIT: <team> <phase>`), and the same per-viewer board projection used by `view` and `stdio_view`. Operatives and spectators never receive unrevealed key labels.
- **Wants:** `wants` returns `"{}"` (pure app; `app.toml` declares `purity = "pure"`, `permissions = []`, `default_surface = "text"`, `line_mode = true`, web adapter route `/codenames`, and `wasm_bundle = "web/codenames-web.wasm"`).
- **Records:** `records` emits JSON with `app_id`, `phase`, `team`, `commitment`, `opened` (1-based cell numbers), `journal`, `winner`, and `steps` — never the unrevealed `key`.
- **Snapshots:** `snapshot` emits `{ "version": "CODENAMES1", "seed", "history" }`; `restore` replays `history` from `init(seed)` and falls back to `init(1)` on invalid JSON or a mismatched version.

## Build and test

All rules, projections, and 14 inline `expect` tests live in `core/App.roc`; `program/main.roc` is the `roc-world` source entrypoint (there is no `program/build.sh`). From `pkgs/id`, in the Roc toolchain environment:

```sh
roc test apps/codenames/program/main.roc
bash apps/codenames/web/build.sh
bash apps/codenames/stdio/build.sh
```

- `web/build.sh` builds `web/codenames-web.wasm`.
- `stdio/build.sh` builds `stdio/codenames-stdio`.
