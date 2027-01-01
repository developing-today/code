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
- **Text & workspace commands:** `challenge` (optional seed), `answer`/`guess <number>`, `play` (optional seed), `greet`/`serve`/`music`/`quiet`, `hint`, `next`, `restart`, `quit`, `help`, `status`, `reset`, `example` (replays a sample join + `r0` ok + `time.tick` + `r1` `time.now` ok), `preset save|load|del <name>`, `preset defaults` (loads `quiet-room`, `busy-hour`, and `evening-shift`), `presets`, `history`, `history clear`, `pin a|b [seq]`, `pin clear`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.
- **`records()` JSON:** `{ "joins", "denied", "last_now" }` (numeric fields).
- **Snapshot / restore:** `snapshot()` emits `id.lounge-snapshot/v1` JSON (`schema`, `joins`, `denied`, `counter`, `last_now`, `requests`, `presets`, `game_*`, `chal_*`, `last_game`, `slot_a`, `slot_b`); the game/challenge fields are additive, so legacy snapshots without them restore with both games idle and the exact legacy status view. Restored game fields are bounded to states reachable by playing (unknown challenge status idles it; score/lives/rounds/levels/patience/guests are clamped), and a restored in-progress game shows its prompt immediately. Invalid JSON in `restore()` falls back to `init(0)`.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lounge/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lounge/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app lounge
```

`core/App.roc` includes 39 inline `expect` checks covering presence/capability behavior, the host-the-shift game, and the arcade challenge (including button-only win/lose runs in both games).

## Host-the-shift game

`play` starts a shift: guests arrive one at a time, each clued to want
one of greet, serve, music, or quiet. The prompt carries explicit
`GOAL:` (score 60+ per guest to win) and `DANGER:` (a miss costs
patience; 3 misses end the shift early) lines. Matching the want pays
100 + streak bonus. `hint` (-25) names the want; hints are never free
— any part the score cannot pay becomes hint debt repaid from the
next points earned. The shift ends in SHIFT WON or SHIFT LOST with an
S-F grade. `next` after a shift escalates 10 → 12 → 14 → 16 guests
with the winning target rising to match; `restart` replays the same
shift setup (a replay after seeing guests grades at most C); `quit`
leaves, preserving the setup for `restart`. A shift and a challenge
refuse to start over each other, and `reset`/`example` refuse
mid-game; every refusal explains itself and keeps the prompt and
button row on screen.

## Arcade challenge

`challenge` with an optional seed (`play` with a seed and
`play challenge` are aliases — plain `play` still starts the
host-the-shift game above) starts a 6-round lounge-arithmetic run:
joins, denied greetings, snacks, 5-second clock ticks, hosts and
newcomers, and a final-rush order. The first run uses the host/init
seed (42 when none was given); rounds are deterministic from the seed
and escalate in difficulty. The prompt carries `GOAL:` (finish all 6
rounds before lives run out) and `DANGER:` lines (a wrong answer
costs one of 3 lives, with an urgent warning at 1 life). Answer with
`answer <number>` (alias `guess`), or tap one of the three answer
buttons. Correct answers pay escalating points by round plus a streak
bonus; a wrong answer names both your answer and the correct one and
advances. Finishing all 6 rounds is a WIN; running out of lives is
GAME OVER; either way the final score carries an S-F grade. `hint`
escalates per round in cost and detail (operation, formula, answer
range) and is never free: unpaid cost becomes hint debt. `next`
after a finished run starts a harder level (bigger numbers, more
points per round, capped at level 20); a fresh `challenge` after a
run gets a new seed; `restart` replays the same seed/level but a
replay after seeing answers grades at most C; `quit` leaves,
preserving the setup for `restart`.

Every screen carries a verbatim, state-aware `Buttons: [...]` row
whose labels are exactly typed commands — answer choices plus
`hint`/`restart`/`quit` during a challenge, the four guest actions
during a shift, `next`/`restart`/`quit` after a finished run — so
the default-controls deck, the text box, and the Quake terminal all
drive the same commands and button-only play can win or lose either
game. Typed commands are forgiving about case and copied brackets.
Challenge and shift state are in the snapshot as additive fields
(including hint debt and replay flags); legacy snapshots restore
with both games idle.

## Host ABI & Platform Contracts

- **Canonical ABI & capability specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (native `roc-world` host ABI), [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI), and [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) (capability wire protocol).
- **Platform bindings**:
  - [`program/main.roc`](program/main.roc) — binds `App.program` (`core/App.roc:60`) to the `roc-world` platform.
  - [`web/main.roc`](web/main.roc) — binds `App.program` (`core/App.roc:60`) to the `roc-web-wasm` platform (`wasm_bundle = "web/lounge-web.wasm"`).
  - [`stdio/main.roc`](stdio/main.roc) — binds `App.stdio_program` (`core/App.roc:67`) to the `roc-stdio` platform.
- **Manifest & capability parity ([`app.toml`](app.toml) vs [`core/App.roc`](core/App.roc))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "impure"`, `permissions = ["players", "time.tick:5000", "chat.say", "time.now"]`.
  - For ordinary launches, `wants` ([`core/App.roc`](core/App.roc), lines `1256-1274`) emits `{"v":1,"subscribe":["players","time.tick:5000"],"requests":RocCap.requests(model.cap)}` (issuing `chat.say` on `players` join events and `time.now` on `time.tick` events), matching [`app.toml`](app.toml) with zero runtime ABI drift.

## Offline preview

Launch with seed `18446744073709551615` (U64 max) to use seed-zero rules without live subscriptions or requests. Try `challenge` as participant 1. Offline snapshots carry `"local_only":true` alongside the usual saved data. Ordinary launches and older saves keep their live subscriptions.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.
