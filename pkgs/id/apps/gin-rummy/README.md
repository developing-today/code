# Gin Rummy (gin-rummy)

Gin Rummy for one player against the CPU (`solo`) or two players hotseat, for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, part of the hidden-information game suite (#26244).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform.

## How a hand goes

1. Each player gets ten cards, and the next card starts the discard pile. The non-dealer may take that upcard or pass, then the dealer may. If both pass, the non-dealer draws from the stock.
2. On each turn a player draws, from the stock or the top of the discard pile, then discards. A card just taken from the discard pile cannot be thrown back the same turn.
3. A player can discard with `knock` when the ten cards left have 10 or less deadwood, or with `gin` when they have none. A knock with no deadwood counts as gin.
4. Both hands are shown. Unless the knocker has gin, the defender lays off cards that extend the knocker's melds.
5. The winner of the hand deals the next. When a discard leaves two cards in the stock, the hand is a wash and is dealt again by the same dealer.

## Melds and deadwood

Melds are sets of three or four cards of one rank and runs of three or more in one suit. Aces are low, so `QC KC AC` is not a run. Cards in no meld are deadwood: aces count 1, number cards their value, and faces 10.

The app always arranges each hand into the melds that leave the least deadwood. For the defender it tries both that arrangement and the one that saves the cards it can lay off, and keeps whichever leaves less deadwood after laying off.

## Scoring

| Result                                  | Points                                                 |
| --------------------------------------- | ------------------------------------------------------ |
| Knock, defender has more deadwood       | The knocker scores the difference                      |
| Undercut, defender has the same or less | The defender scores 25 plus the difference             |
| Gin                                     | The knocker scores 25 plus all the defender's deadwood |

The first player to reach the target, 100 by default, wins the match. The final totals add 100 for the game and 25 for every hand each player won, and the finished match is graded (`GRADE: S/A/B/C/D`) by the winning margin as a share of the target, so every grade is reachable at any target.

## Hidden information

Every view is a projection for one viewer, picked with `as p1`, `as p2` or `as spectator`.

- A player sees their own hand and its best melds, the other player's card count, the stock count and the discard pile. There is no free oracle: the projection never names the best throw, a throw must name its card, and `hint` is one per hand.
- A spectator sees no hand. In a CPU match `as p2` is refused (`cpu_hand_hidden`), `duo` ends the CPU match, and `as solo` cannot resume a hotseat match, so the CPU hand cannot be peeked and played against.
- Records carry hand sizes, the discard pile, scores, the grade and the journal, never a card in a hand. The journal shows both hands only when a hand ends.
- A restore rebuilds the deck from the seed and hand number and refuses a snapshot whose hands and discard pile are not exactly the cards dealt and drawn so far, whose scores could not have been earned from the hands won, whose phase/turn/passes are impossible, or whose viewer would expose the CPU hand. The snapshot keys `cpu` and `hints` are additive: legacy `GIN1` snapshots without them restore with the CPU seat derived from the viewer and a fresh hint.

## Commands

| Command                      | Effect                                                                                                                               |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `solo [seed] [target]`       | New match as p1 against the CPU p2, which replies at once                                                                            |
| `duo`                        | Two-player hotseat as p1; ends any CPU match                                                                                         |
| `as p1\|p2\|solo\|spectator` | Choose the viewer (CPU hand stays hidden in a CPU match)                                                                             |
| `hint`                       | Name the best throw, or whether taking the top discard pays; one per hand                                                            |
| `take`, `pass`               | Take or pass the upcard; `take` later takes the top discard                                                                          |
| `draw`                       | Draw from the stock                                                                                                                  |
| `discard <card>`             | Discard that card to end your turn                                                                                                   |
| `knock <card>`, `gin <card>` | Discard that card and end the hand                                                                                                   |
| `wait`                       | Let a pending CPU turn move                                                                                                          |
| `new [seed] [target]`        | New match (target 10 to 1000); omitted target keeps the current one, bare `new` restarts at the same target/viewer with a mixed seed |
| `help`, `quit`               | Show the commands, or end the session                                                                                                |

Cards are written rank then suit, in either case: `AC`, `7D`, `10H` or `TH`, `KS`.

Every projection ends with a state-aware `Buttons:` row whose labels are exact typed commands — `Buttons: take | pass | hint | help`, `Buttons: discard AC | discard 2C | … | knock KH | hint | help`, `Buttons: new | solo | duo | help` after the match — offering only legal moves, so a button deck, the text box and a terminal all drive the identical update. In the discard phase every throwable card gets its own `discard <card>` button, plus the `knock <card>`/`gin <card>` button when one is legal, so the game is playable button-only without an auto-best oracle. Text aliases (`grab`, `skip`, `stock`, `throw`, `cpu`, `again`, capitalised and legacy bracketed forms) canonicalise to the same commands, producing the identical model; empty commands and stray arguments are refused with a reason instead of being silently ignored.

`GOAL:` and `DANGER:` lines state the race (points still needed, match-point range at 25 or less) and the live threats: a gin/undercut that can end the match, the stock running down toward the wash, the CPU's current knock threshold, and undercut risk. The CPU takes the top discard when it cuts its deadwood or connects with its hand at level deadwood, throws to preserve pair/run potential and shed safe cards (copies/neighbours already in the public discard pile) instead of feeding connectors, hunts gin at deadwood 1–2 with a deep stock, and knocks earlier as the stock runs down, when a small knock wins the match, when the human is in gin range of the target, or when it leads big.

## Manifest metadata (`app.toml`)

- **App ID / Route:** `gin-rummy` (`Gin Rummy`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/gin-rummy`)
- **Supported platforms (8):** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/gin-rummy-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (matches `core/App.roc:160` `wants = |_model| "{}"` under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and 29 inline `expect` tests in `core/App.roc`)

## Build and test

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/gin-rummy/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/gin-rummy/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/gin-rummy/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/gin-rummy/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app gin-rummy
```

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc))**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program` at `core/App.roc:80-90`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc))**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program` at `core/App.roc:80-90`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio ([`stdio/main.roc`](stdio/main.roc))**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:92-97`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol ([`core/App.roc`](core/App.roc), lines `159-160`)**: `wants = |_model| "{}"` declares
  zero subscriptions or host capability requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md),
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).

## Manifest Drift Audit (`app.toml`)

- **Audited against `origin/main` (`d938d447943d`) on `2026-12-30T17:56:04Z`:**
  - [`app.toml`](app.toml) parses cleanly: `id = "gin-rummy"`, `name = "Gin Rummy"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/gin-rummy"`, `wasm_bundle = "web/gin-rummy-web.wasm"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
  - [`core/App.roc`](core/App.roc) exports `program` (`core/App.roc:80-90`) and `stdio_program` (`core/App.roc:92-97`), implements `wants = |_model| "{}"` (`core/App.roc:159-160`), and contains `29` inline `expect` assertions (`core/App.roc:1246-1631`); zero code-level manifest drift observed.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.
