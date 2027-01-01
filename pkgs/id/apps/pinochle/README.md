# Pinochle (pinochle)

Four-seat partnership Pinochle on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), played to 150 with the 48-card pinochle deck. Seats bid for the right to name trump, every seat shows its meld, and twelve tricks decide the counters. Part of the card games in the hidden-information game suite.

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed>`.

## How a hand goes

1. The deck holds two of every nine, jack, queen, king, ten and ace in the four suits. The ten ranks between the king and the ace.
2. `p1` and `p3` play against `p2` and `p4`. Each seat gets twelve cards. `p1` deals the first hand and the deal moves one seat on each hand.
3. The auction opens left of the dealer. `bid <points>` must be at least 20 and higher than the bid before it, and `pass` leaves the auction. It ends when one bid is left standing. When all four seats pass, the dealer is held to 20.
4. The winner of the auction names trump with `trump <suit>`. Every seat's meld is shown and scored, and the winner leads the first trick.
5. `play <card>` plays a card. Follow suit, and beat the best card of the suit led when you can. With none of that suit, play a trump, and beat the best trump when you can. Otherwise play anything. Of two equal cards the first one played wins.

## Meld and scoring

| Meld                                                    | Single | Double |
| ------------------------------------------------------- | ------ | ------ |
| Run (ace, ten, king, queen, jack of trump)              | 15     | 150    |
| Aces around (an ace of each suit)                       | 10     | 100    |
| Kings around                                            | 8      | 80     |
| Queens around                                           | 6      | 60     |
| Jacks around                                            | 4      | 40     |
| Pinochle (queen of spades, jack of diamonds)            | 4      | 30     |
| Royal marriage (king and queen of trump, outside a run) | 4 each |        |
| Marriage (king and queen of another suit)               | 2 each |        |
| Dix (nine of trump)                                     | 1 each |        |

- Every ace, ten and king taken in a trick is a counter worth 1, and the last trick is worth 1 more, so a hand holds 25 counters.
- A side's meld counts only when it takes at least one trick.
- The side that won the auction scores its meld and counters when together they reach the bid, and loses the bid when they do not. The other side scores its meld and counters.
- A side at 150 or more wins. When both sides reach 150 on the same hand, the side that won the auction wins.

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p4` or `as spectator`.

- A seat sees its own hand. Other hands appear only as card counts. A spectator sees no hand at all.
- The auction, trump, every seat's meld, the trick in play, the last trick and the scores are public.
- Records name no card still held: only the cards of the trick in play and the last trick. The journal names no card.
- A snapshot is the seed and the accepted moves. A restore replays them, so every hand is always the one the seed dealt, and a move list that does not replay is refused.

## Commands

| Command                        | Effect                                |
| ------------------------------ | ------------------------------------- |
| `as p1\|p2\|p3\|p4\|spectator` | Choose the viewer                     |
| `bid <points>`                 | Bid in the auction                    |
| `pass`                         | Leave the auction                     |
| `trump <suit>`                 | Name trump after winning the auction  |
| `play <card>`                  | Play a card to the trick              |
| `new <seed>`                   | Start a new match                     |
| `help`, `quit`                 | Show the commands, or end the session |

Cards are written rank then suit, in either case: `AS`, `10H` or `TH`, `QS`, `9C`. Suits are `C`, `D`, `S`, `H` or their names.

## Build and test

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/pinochle/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pinochle/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pinochle/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pinochle/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pinochle/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/pinochle/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pinochle/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pinochle/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pinochle/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app pinochle
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/pinochle/app.toml` (`id = "pinochle"`, `name = "Pinochle"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/pinochle"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/pinochle-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:162` `wants = |_model| "{}"`; see [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (24 `expect` checks via `roc test pkgs/id/apps/pinochle/core/main.roc`)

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
- **Capability protocol (`core/App.roc:162`)**: `wants = |_model| "{}"` declares
  zero subscriptions or host capability requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md),
  matching `purity = "pure"` and `permissions = []` in `app.toml`.

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "pinochle"`, `name = "Pinochle"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/pinochle"`.
- **Platforms & purity:** `supported` lists all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/pinochle-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source anchors:** `App.program` (`core/App.roc:79-89`), `App.stdio_program` (`91-96`), `wants = |_model| "{}"` (`161-162`), `layout` (`677-678`), `records` (`708-709`), `snapshot` (`745-746`), `restore` (`765-766`), and `24` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app pinochle` alongside the `roc check` and `roc test` commands above.
