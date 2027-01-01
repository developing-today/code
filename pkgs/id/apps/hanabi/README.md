# Hanabi (hanabi)

Cooperative Hanabi for 2 to 5 seats on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), part of the hidden-information game suite (#21455).

The app is pure: the deck is shuffled from the world seed, so the same commands give the same game on every platform.

## How a game goes

1. The deck has five colours (red, yellow, green, blue, white), each with three 1s, two 2s, two 3s, two 4s and one 5. Two or three seats hold five cards each; four or five seats hold four. `seats <n>` picks 2 to 5 seats before the first move.
2. On your turn you do one thing:
   - `hint <seat> <colour|number>` (alias: `clue`) spends a clue token and marks every card in that seat's hand that matches. It must touch at least one card, and you cannot hint yourself.
   - `play <slot>` plays a card. If it continues its colour's firework it scores, and finishing a firework with a 5 returns a clue token. Otherwise it burns a fuse.
   - `discard <slot>` discards a card and returns a clue token. It is refused while all eight tokens are in hand.
3. A played or discarded card is replaced from the deck. Once the deck runs out, every seat, the one who drew the last card included, takes one more turn.
4. The game ends when the last round is over, all five fireworks reach 5, or the third fuse burns. The score is the sum of the fireworks, 25 at most, and carries a grade: 25 legendary, 20+ great, 15+ good, 10+ okay, 5+ poor, below that horrible. `next` then starts a new game with seed + 1, the same seats and the same CPU setting; before the game is over it is refused (`ERROR: game_not_over`).

## Solo play (CPU partners)

`solo` (or `cpu on`) makes every seat except p1 a CPU partner and puts the viewer at p1; `cpu off` returns to hotseat. After p1 acts, the CPU seats take their turns inside the same update until it is p1 again or the game is over, so one human can play a full 2–5 seat game. The CPU plays fair: for its own hand it uses only its hint marks, and it sees other hands in full, exactly as a human seat does. In order, a CPU seat plays a card its marks prove playable (colour and number known and next on that stack, or the number known and every stack waiting for that number); otherwise, with a clue token to spend, hints p1 (or the next seat) about a card that would score now, number first, then about a critical card worth saving (a 5, or the last surviving copy of a needed card); otherwise discards a card its marks prove useless (already past on its stack, a duplicate, or a finished colour), else its oldest unknown card (never a known 5 while anything else can go); otherwise hints anything.

`suggest` names a move for the seat on turn using the same judgement (from that seat's hint marks only) and `auto` makes it, so the `[Auto]` button plays a whole game; the view carries a `[Solo] [Suggest] [Auto] [Next] [Rematch] [Reset] [Help]` button row, the goal, and live warnings (one fuse left, clue tokens empty or full, a low deck or the last round, and the best score still reachable once a critical card has been discarded). `rematch` starts seed + 1 with the same seats and CPU setting at any time, and `play1`..`play5` / `discard1`..`discard5` are slot aliases. CPU moves go through the ordinary hint/play/discard rules, so clue tokens, fuses and the last round behave as usual, and the CPU never misplays a card it could not know was playable.

## Hidden information

Hanabi inverts the usual projection. Every view is for one viewer, picked with `as p1` to `as p5` or `as spectator`.

- A seat sees every other hand in full, with the hints each card has received in brackets.
- Its own hand shows only what hints told it: `R?` for a card known to be red, `?3` for a known 3, `??` for nothing.
- A spectator sees every hand.
- Records carry the fireworks, discards, tokens, deck size and journal, never a hand, so a seat reading the records learns nothing about its own cards.

## Commands

| Command                                                    | Effect                                                 |
| ---------------------------------------------------------- | ------------------------------------------------------ |
| `as p1..p5\|spectator`                                     | Choose the viewer                                      |
| `seats <2-5>`                                              | Set the number of seats before play starts             |
| `solo` \| `cpu on\|off`                                    | CPU partners for every seat except p1, or hotseat      |
| `hint\|clue <seat> <red\|yellow\|green\|blue\|white\|1-5>` | Give a hint (a colour's first letter works too)        |
| `play <slot>`                                              | Play the card in a slot, counted from 1                |
| `discard <slot>`                                           | Discard the card in a slot                             |
| `suggest` \| `auto`                                        | Name a move for the seat on turn, or make it           |
| `play1`..`play5`, `discard1`..`discard5`                   | Slot aliases for `play <slot>` / `discard <slot>`      |
| `next`                                                     | After game over: new game, seed + 1, same seats/CPU    |
| `rematch`                                                  | Any time: new game, seed + 1, same seats/CPU           |
| `reset`                                                    | Start a new game with the same seats (and CPU setting) |
| `help`, `quit`                                             | Show the commands, or end the session                  |

## Manifest, wants, records, and snapshots

Declared in `app.toml` and implemented in `core/App.roc`:

- **Manifest:** `id = "hanabi"`, `name = "Hanabi"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"` (`source = "program/"`), web adapter route `/hanabi` (`mode = "adapter"`, `wasm_bundle = "web/hanabi-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
- **`wants`**: `wants = |_model| "{}"` (`core/App.roc:186`, no host subscriptions or capability requests).
- **`records`**: emits JSON with `app_id` (`"hanabi"`), `viewer`, `phase`, `score`, `grade` (the rating band once the game is over, else `"in_progress"`), `max_score` (best score still reachable), `cpu`, `fireworks`, `clues`, `fuses`, `deck_left`, `discards`, `journal`, `steps`, and `app_result` (`app_id`, `result_kind: "score"`, `players`, `outcome`: final score string when `phase == "over"`, else `"in_progress"`).
- **`snapshot` / `restore`**: encodes JSON tagged `"v": "HANABI1"` with `viewer`, `phase`, `turn`, `clues`, `fuses`, `last_round`, `turns_left`, `seed`, `steps`, `cpu`, `last_msg`, `deck`, `stacks`, `discards`, `journal`, and `hands` (`card`, `c`, `n`). The `cpu` field is additive and optional on restore, so a HANABI1 snapshot from before solo play (no `cpu` field) still restores, with CPU partners off. `restore` validates `"HANABI1"`, 2 to 5 hands within `hand_size`, exact 50-card partition across deck/hands/discards/fireworks, `turn`, `clues <= 8`, `fuses <= 3`, and `phase` (`"play"` | `"over"`), falling back to `init(0)` on decode/version failure or `init(seed)` on invariant failure.

## Build and test

From `pkgs/id`, inside `nix develop` (`core/App.roc` includes 49 inline `expect` tests):

```sh
roc test apps/hanabi/core/main.roc
bash apps/hanabi/program/build.sh
bash apps/hanabi/web/build.sh
bash apps/hanabi/stdio/build.sh
```

- `program/build.sh` builds `program/hanabi.wasm` (`--target=wasm32 --wasm-memory=8454144`), runs `wasm-opt -Os --all-features`, `wasm-tools strip`, and `wasm-tools validate` (`program/main.roc` exposes `App.program`).
- `web/build.sh` builds `web/hanabi-web.wasm` with the same wasm32 build/optimize/strip/validate pipeline and checks `wasm_size_budget hanabi hanabi-web.wasm` (`web/main.roc` exposes `App.program`).
- `stdio/build.sh` builds `stdio/hanabi-stdio` (`--target=x64musl`; `stdio/main.roc` exposes `App.stdio_program`).

## Host ABI & Platform Contract

`hanabi` targets all 8 `id` host platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `[interfaces.web]` `mode = "adapter"` on route `/hanabi` (`wasm_bundle = "web/hanabi-web.wasm"`).

- **`roc-world` Wasm32 host ([`program/main.roc`](program/main.roc) -> `App.program` at [`core/App.roc`](core/App.roc), line 78):** binds to [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and exports the Wasm32 Plaza guest ABI v1 (`plaza_*`, `plaza_abi_version() -> 1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` browser host ([`web/main.roc`](web/main.roc) -> `App.program`):** binds to [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and exports the WASM32 linear-memory ABI specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` line host ([`stdio/main.roc`](stdio/main.roc) -> `App.stdio_program` at [`core/App.roc`](core/App.roc), lines 85–89):** binds to [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and the newline-delimited stdin/stdout host in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **`wants` capability contract ([`core/App.roc`](core/App.roc), line 186):** returns `"{}"` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (no host subscriptions or capability requests), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (1,335 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), and build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) at base commit `53be748209f8` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "hanabi"`, `name = "Hanabi"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/hanabi"`.
- **Platforms & bundle:** `supported` matches all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/hanabi-web.wasm"` matches `web/build.sh`.
- **Purity, capabilities & source anchors:** `purity = "pure"` and `permissions = []` match `wants = |_model| "{}"` (`core/App.roc:185-186`), with `App.program` (`78`), `App.stdio_program` (`85`), `layout` (`821-822`), `records` (`869-888`, emitting `"app_id": "hanabi"`), `snapshot` (`902`), `restore` (`941`), and `49` inline `expect` checks (`1078-1330`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app hanabi` alongside `roc test pkgs/id/apps/hanabi/core/main.roc`.
