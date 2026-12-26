# Lounge

Platform-agnostic presence & capabilities lounge app extracted from `pkgs/id/examples/lounge/`.
Subscribes to `players` and `time.tick:5000`, greets arrivals via `chat.say` (preserving full UTF-8 names via `Line.sanitize`), and polls `time.now` on ticks with identical records and views across `roc-world`, `roc-web-wasm`, and `roc-stdio`.

## Manifest & Platform Summary (`app.toml`)

- **App ID / Name / Version:** `lounge` / Lounge / `0.1.0`
- **Genres:** `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/lounge"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`
- **Web WASM bundle:** `web/lounge-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["players", "time.tick:5000", "chat.say", "time.now"]` (`core/App.roc` `wants` subscribes to `players` and `time.tick:5000` and emits `RocCap.requests(model.cap)` for `chat.say` / `time.now`)

## Events, commands, and schemas

`core/App.roc` handles both JSON capability events and single-line text commands (max 512 UTF-8 bytes):

- **JSON host events:** `players` (`event: "joined"`, sanitizing `participant.name` and issuing `chat.say`), `time.tick` (issuing `time.now`), and `result` (`id`, `ok`, and `value.now` for `time.now`, incrementing `denied` when `chat.say` fails).
- **Text & workspace commands:** `help`, `status`, `reset`, `example` (replays a sample join + `r0` ok + `time.tick` + `r1` `time.now` ok), `preset save|load|del <name>`, `preset defaults` (loads `quiet-room`, `busy-hour`, and `evening-shift`), `presets`, `history`, `history clear`, `pin a|b [seq]`, `pin clear`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.
- **`records()` JSON:** `{ "joins", "denied", "last_now" }` (numeric fields).
- **Snapshot / restore:** `snapshot()` emits `id.lounge-snapshot/v1` JSON (`schema`, `joins`, `denied`, `counter`, `last_now`, `requests`, `presets`, `game_*`, `chal_*`, `slot_a`, `slot_b`); the `chal_*` challenge fields are additive, so legacy snapshots without them restore with the challenge idle. Invalid JSON in `restore()` falls back to `init(0)`.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lounge/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/stdio/build.sh
```

`core/App.roc` includes 28 inline `expect` checks covering presence/capability behavior, the host-the-shift game, and the arcade challenge.

## Host-the-shift game

`play` starts a shift: 10 guests arrive one at a time, each clued to want
one of `[greet]`, `[serve]`, `[music]`, or `[quiet]`. Matching the want
pays 100 + streak bonus; a miss costs patience (3 misses end the shift
early). `hint` (-25) names the want. Score 600+ wins the shift
(S/A/B/C/D grade); `next` after a shift is a busier 12-guest shift.
Unknown commands now report an error instead of silently doing nothing.
Game state is in records/snapshot (legacy snapshots restore with it off).

## Arcade challenge

`challenge [seed]` (default seed 42; `play <seed>` and `play challenge`
are aliases — plain `play` still starts the host-the-shift game above)
starts a 6-round lounge-arithmetic run: joins, denied greetings, snacks,
5-second clock ticks, hosts and newcomers, and a final-rush order. The
rounds are fully deterministic from the seed and escalate in difficulty.
Answer with `answer <number>` (alias `guess`). Correct answers pay
100/150/200/250/300/400 by round plus 25 per current streak (a perfect
run scores 1775); a wrong answer names both your answer and the correct
one, costs one of 3 lives, and advances — at 1 life the prompt shows a
DANGER warning. Finishing all 6 rounds is a WIN; running out of lives is
GAME OVER. `hint` escalates per round: -30 names the operation, -60 shows
the formula, -120 gives the answer range. `next` after a finished run
starts a harder level (bigger numbers, +50 per round); `restart` replays
the same seed/level; `quit` leaves the challenge (or the shift). While a
challenge is running, `hint`/`next` act on it; otherwise they keep their
host-the-shift meaning. The declared button row
`[Challenge] [Hint] [Next] [Help]` appears in the layout and in
help/challenge/shift views for default-controls, text-box, and Quake
terminal surfaces; keyboard/text commands are unchanged. Challenge state
is in the snapshot as additive `chal_*` fields (legacy snapshots restore
with it idle).

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (native `roc-world` host ABI) and [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI).
- **Platform bindings**:
  - `program/main.roc` — binds `App.program` to the `roc-world` platform.
  - `web/main.roc` — binds `App.program` to the `roc-web-wasm` platform (`wasm_bundle = "web/lounge-web.wasm"`).
  - `stdio/main.roc` — binds `App.stdio_program` to the `roc-stdio` platform.
- **Manifest & capability parity (`app.toml` vs `core/App.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "impure"`, `permissions = ["players", "time.tick:5000", "chat.say", "time.now"]`.
  - `wants` (`core/App.roc:849-862`) emits `{"v":1,"subscribe":["players","time.tick:5000"],"requests":RocCap.requests(model.cap)}` (issuing `chat.say` on `players` join events and `time.now` on `time.tick` events), matching `app.toml` with zero runtime ABI drift.
