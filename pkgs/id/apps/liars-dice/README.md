# Liar's Dice (liars-dice)

Liar's Dice for 2 to 6 seats on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), part of the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source, so the same commands give the same game on every platform.

## How a game goes

1. Every seat starts with five dice. `seats <n>` picks 2 to 6 seats before the first roll.
2. Each round, every seat still in the game runs `roll <salt>`. Its dice come from the SHA-256 of `seed|round|seat|salt`, so nobody picks their own dice, and the seat commits to them as the SHA-256 of `salt|round|dice`. Bidding opens once every seat has committed.
3. On your turn, `bid <quantity> <face>` claims that at least that many dice on the table show that face. A bid must raise the last one: more dice, or the same number of a higher face.
4. Instead of bidding, `liar` (or `call`) challenges the last bid. Every seat's dice and salt are revealed and checked against its commitment. If the bid holds, the caller loses a die; if not, the bidder does.
5. The seat that lost a die opens the next round. A seat with no dice is out, and the last seat with dice wins.
6. `solo` (or `cpu`) makes every seat after `p1` a computer seat and puts the viewer on `p1`; `solo` again returns to hotseat. Computer seats roll and bid or call on their own, deciding from their own dice and the public bid and counts only. In solo, `roll` with no salt picks one for you, `raise` makes a sensible bid for you, `hint` reports your count of the bid face and the expected count among the other dice, and `next` starts another game (seed + 1, same seats, cpu mode kept) once one is over. Set `seats <n>` before `solo` for more computer seats.

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p6` or `as spectator`.

- A seat sees its own dice, and only the dice count and commitment of every other seat.
- A spectator sees counts and commitments only.
- In solo mode the viewer is `p1` or spectator: `as` a computer seat is refused (`cpu_seat_hidden`), computer seats are marked `(cpu)`, and their dice and salts appear only at a reveal, like any seat's.
- The journal records each commitment, bid and reveal. Dice reach it only when a call reveals them, each with `ok` or `mismatch`.
- Records carry the counts, commitments and journal, never unrevealed dice or salts.

The commitment is a plain SHA-256 in Roc, checked against the FIPS 180-2 test vectors. Dice use only hash bytes below 252, so every face is equally likely.

## Commands

| Command                 | Effect                                                                           |
| ----------------------- | -------------------------------------------------------------------------------- |
| `solo`, `cpu`           | Toggle computer seats after `p1` (viewer becomes `p1`)                           |
| `as p1..p6\|spectator`  | Choose the viewer                                                                |
| `seats <2-6>`           | Set the number of seats before the first roll                                    |
| `roll [salt]`           | Roll and commit; no salt picks one for the viewer, else 8 to 64 of `a-z 0-9 - _` |
| `bid <quantity> <face>` | Raise the bid, on your turn                                                      |
| `raise`                 | Make a sensible bid for the viewer, on its turn                                  |
| `liar`, `call`          | Challenge the last bid, on your turn                                             |
| `hint`                  | Your count of the bid face and the expected count                                |
| `next`                  | After a game is over, start another (seed + 1)                                   |
| `reset`                 | Start a new game with the same seats                                             |
| `help`, `quit`          | Show the commands, or end the session                                            |

The stdio view carries a `[Solo] [Roll] [Raise] [Liar] [Hint] [Next]` button row.

## Manifest, wants, records, and snapshots

Declared in [`app.toml`](app.toml) and implemented in [`core/App.roc`](core/App.roc):

- **Manifest:** `id = "liars-dice"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`, `[program] kind = "roc-world"` (`source = "program/"`), web adapter route `/liars-dice` (`mode = "adapter"`, `wasm_bundle = "web/liars-dice-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
- **`wants`**: returns `"{}"` (no host subscriptions or capability requests).
- **`records`**: emits JSON with `app_id` (`"liars-dice"`), `viewer`, `round`, `phase`, `bid`, `winner`, `counts`, `commits`, `journal`, `steps`, `cpu`, and `app_result` (`app_id`, `result_kind: "match"`, `players`, `outcome`: winning seat name or `"in_progress"`).
- **`snapshot` / `restore`**: encodes JSON tagged `"v": "LDICE1"` with `viewer`, `phase`, `round`, `turn`, `has_bid`, `bid_seat`, `bid_qty`, `bid_face`, `winner`, `seed`, `steps`, `cpu`, `last_msg`, `journal`, and `seats` (`name`, `count`, `dice`, `salt`, `commit`). `restore` validates `"LDICE1"`, 2 to 6 seats (`p1..pN`), `count <= 5`, rolled dice matching `count` with faces `1..6`, `phase` (`"roll"` | `"bid"` | `"over"`), `turn < n`, `bid.seat < n`, and `bid.face <= 6`, falling back to `init(0)` on decode/version failure or `init(seed)` on invariant failure. A snapshot from before cpu mode has no `cpu` field and restores with it off.

## Build and test

From `pkgs/id`, inside `nix develop` ([`core/App.roc`](core/App.roc) includes 39 inline `expect` tests):

```sh
roc test apps/liars-dice/core/main.roc
bash apps/liars-dice/program/build.sh
bash apps/liars-dice/web/build.sh
bash apps/liars-dice/stdio/build.sh
# From the repository root:
python3 -I pkgs/id/scripts/roc_app_census.py --check --app liars-dice
```

## Host ABI & Platform Contracts

This app targets three Roc platform bindings with zero runtime ABI drift against [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`, `default_surface = "semantic"`, `line_mode = true`):

- **`roc-world` ([`program/main.roc`](program/main.roc)):** exports `App.program` (`core/App.roc:80`) against the host ABI documented in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` ([`web/main.roc`](web/main.roc)):** exports `App.program` (`core/App.roc:80`) to `web/liars-dice-web.wasm` (served via the `/liars-dice` adapter route) against [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` ([`stdio/main.roc`](stdio/main.roc)):** wraps `App.stdio_program` (`core/App.roc:87`) for line-oriented terminal and gateway transports (`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability wants:** [`core/App.roc`](core/App.roc) (`core/App.roc:129-130`) defines `wants = |_model| "{}"` under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.
