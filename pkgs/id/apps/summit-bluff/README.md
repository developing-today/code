# Summit Bluff

A pass-and-play version of Liar's Dice. Four seats get three dice each
(human seats fewer at high escalation, below). **U** sets 1–4 local
humans and **V** cycles difficulty before the opening bid. In shared
play, pass the device before pressing **X** to reveal your cup. The
view states the GOAL (last cup standing) and the DANGER (a lost
challenge costs one die; 0 dice is out).

1. A bid claims there are at least the stated number of dice showing
   that face across all cups. Ones are ordinary, no wilds. **A/D**
   step through higher bids, **W/S** jump six steps and **X** commits
   a bid. Three twos beat three ones. Four ones beat three sixes.
2. Instead of raising, press **Z** to challenge the previous bid.
   The bidder loses one die if the count falls short. Otherwise the
   challenger loses a die. The table reports the count after each call.
3. Reroll after each challenge. The loser opens, or the next surviving
   player opens if the loser is out. Last player with dice wins;
   solo play ends in an explicit YOU WIN / YOU LOSE banner.

Score is 100 per challenge won, 100 per die still in your cup, and
+500 for the last cup. P1's final grade runs S (win, 1000+) / A
(win, 800+) / B (win) / C–E (lose with 300/200/100+) / F. The view
shows only neutral arithmetic on your own visible cup (how many of
the bid face you hold, how many are needed in total) — never a
verdict on whether challenging wins, and there is no auto-play.

**C** advances one CPU seat in manual hosts; **advance** runs
every CPU seat in a row until a human is to bid or the match ends.
Keys are case-insensitive and bracketed button labels work as typed. The view ends with a verbatim,
state-aware `Buttons:` row whose labels are exact typed commands
for the default-controls deck, text box and Quake terminal — e.g.
`Buttons: [left] [right] [up] [down] [bid] [humans] [level] [reset] [help]`
at the opening, `[cpu] [advance] …` on a CPU turn, `[challenge] …` at the
maximum bid, `[next] [reset] [help]` when the match is over. Word
commands (`left`, `right`, `up`, `down`, `bid`, `reveal`,
`challenge`, `cpu`, `advance`, `humans`, `level`, `next`, `reset`, `help`)
work too. Illegal or unknown input changes nothing but an alert
line explaining why. After the match, **N** / `[next]` escalates on
a win (difficulty up to Hard, then human seats start a die down to
1, then the ladder restarts) or retries the same round on a loss,
always on the next seed with the same humans. **reset** restarts on
the next seed too, preserving humans, difficulty, round and
handicap, so known dice cannot be farmed. Easy makes small raises,
normal considers its own dice and the number of unseen dice, and
hard compares support for all six faces. Bots receive no
information about other cups.

The deterministic replay uses the `S5` snapshot encoding in
`game/Game.roc` (odd length 21 to 967 UTF-8 bytes encoding the
offset seed, human count, difficulty, round, handicap, alert note,
cursor, and action path; malformed, forged or non-canonical
snapshots fall back to `init(0)`). Legacy `S4` snapshots (17 to 963
bytes) still restore additively as round 1, handicap 0, no alert.
The cover screen is intended for trusted local games.

## Platforms and capabilities

Declared in `app.toml` (`id = "summit-bluff"`, `name = "Summit Bluff"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"`, `source = "program/"`):

- Route: `/summit-bluff` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms (8): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/summit-bluff-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`game/Game.roc:391-392` defines `wants : Model -> Str` / `wants = |_m| "{}"`; see [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md))

## Tests and builds

From the repository root (remote CI is the supported verification path; `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/summit-bluff/game/main.roc  # 53 expect checks in game/Game.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/summit-bluff/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/summit-bluff/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/summit-bluff/stdio/build.sh
```

## Host ABI & Platform Contracts

See [`roc-world` ABI.md](../../examples/roc-world/ABI.md), [`roc-web-wasm` ABI.md](../../examples/roc-web-wasm/ABI.md), [`roc-stdio` README.md](../../examples/roc-stdio/README.md), and [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) for the shared host ABI and capability-request contracts. All three `build.sh` scripts delegate to `pkgs/id/scripts/build-midway.sh` and reject arguments with exit `2`.

- **Core entrypoint & purity:** `game/Game.roc` exports `Game.program` (`line 26`) with `layout` (`lines 388–389`), `wants = |_m| "{}"` (`lines 391–392`), `records` (`lines 394–395`), `snapshot` (`lines 415–416`), and `restore` (`lines 444–445`), matching `app.toml` (`purity = "pure"`, `permissions = []`).
- **Host adapters & platform bindings:** `program/main.roc` (`roc-world`, [`platform.roc`](../../examples/roc-world/platform.roc)) and `web/main.roc` (`roc-web-wasm`, [`platform.roc`](../../examples/roc-web-wasm/platform.roc), bundle `web/summit-bluff-web.wasm`) bind `Game.program`; `stdio/main.roc` (`roc-stdio`, [`platform.roc`](../../examples/roc-stdio/platform.roc), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) binds `Inspect.stdio(Game.program)` via `id-midway-kit`.
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/summit-bluff"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) serve the same deterministic `text` surface (`line_mode = true`).
- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) (`purity = "pure"`, `permissions = []`, matching `wants = |_m| "{}"` at `game/Game.roc:392` and 53 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.
