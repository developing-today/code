# Koi-Koi (koi-koi)

Two-seat Koi-Koi on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with the 48-card hanafuda deck, month matching, yaku, the koi-koi call and per-viewer hands. Part of the card games in the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each round's deck is shuffled from the match seed and the round number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed> [rounds]`.

## Cards

The deck has twelve months of four cards. A card is named by its month and a letter from its best card down, and views add its picture: `1a:crane`, `3a:curtain`, `9a:sake`, `11a:rainman`, `12d:paulownia`.

| Kind    | Cards                                                               |
| ------- | ------------------------------------------------------------------- |
| Brights | 1a crane, 3a curtain, 8a moon, 11a rain man, 12a phoenix            |
| Animals | 2a, 4a, 5a, 6a butterflies, 7a boar, 8b, 9a sake cup, 10a deer, 11b |
| Ribbons | poetry 1b 2b 3b, blue 6b 9b 10b, plain 4b 5b 7b 11c                 |
| Plain   | every other card; the sake cup also counts as plain                 |

## How a match goes

1. Seats `p1` and `p2`. Each round deals eight cards to each seat and eight face up to the field; the other 24 are the draw pile. A deal that puts a whole month on the field is shuffled again.
2. The dealer moves first, `p1` in the first round. On a turn a seat plays a hand card. With one field card of its month it captures both; with two it names which one (`play 3c 3a`); with three it captures all four; with none the card joins the field. Then the top card of the pile is turned and matched the same way, taking the best card when two match.
3. A turn that makes or betters the seat's yaku stops play for a choice: `stop` scores the yaku and ends the round, `koikoi` plays on. A seat whose hand is empty stops at once.
4. With no stop before both hands are empty, the round scores nothing.
5. The winner of a round deals the next; after a scoreless round the same seat deals again. A match is twelve rounds unless `new` asks for fewer. The higher total wins; equal totals tie.

## Yaku

| Yaku                               | Points                     |
| ---------------------------------- | -------------------------- |
| Five brights                       | 10                         |
| Four brights without the rain man  | 8                          |
| Four brights with the rain man     | 7                          |
| Three brights without the rain man | 5                          |
| Curtain and sake cup               | 5                          |
| Moon and sake cup                  | 5                          |
| Boar, deer and butterflies         | 5, plus 1 per other animal |
| Three poetry ribbons               | 5, plus 1 per other ribbon |
| Three blue ribbons                 | 5, plus 1 per other ribbon |
| Five animals                       | 1, plus 1 per extra        |
| Five ribbons                       | 1, plus 1 per extra        |
| Ten plain cards                    | 1, plus 1 per extra        |

A stop is worth the yaku total, doubled at 7 points or more, and doubled again when the other seat had called koi-koi this round.

## Hidden information

Every view is a projection for one viewer, picked with `as p1`, `as p2` or `as spectator`.

- A seat sees its own hand. The field, the captured cards and each seat's yaku are public. Nobody sees the pile.
- Records carry the field, the captures, the yaku, card counts, scores and the journal, never a card in a hand or the pile.
- A snapshot is the seed, the match length and the accepted moves. Restore replays them, so every round is the one the seed dealt, and a move list that does not replay is refused.

## Commands

| Command                      | Effect                                                 |
| ---------------------------- | ------------------------------------------------------ |
| `as p1\|p2\|spectator`       | Choose the viewer                                      |
| `play <card> [<field card>]` | Play a hand card, naming the field card when two match |
| `koikoi`                     | Play on after making a yaku                            |
| `stop`                       | Score your yaku and end the round                      |
| `new <seed> [rounds]`        | Start a new match of 1 to 12 rounds                    |
| `help` / `quit`              | Show the commands / leave                              |

## Surfaces

- `program/` runs on `roc-world`.
- `web/` builds `web/koi-koi-web.wasm` for `roc-web-wasm`; the page buttons send `koikoi`, `stop`, `new 1` and `help`.
- `stdio/` reads one command per line and prints the viewer's table after each (`roc-stdio`).
- With `line_mode = true` and `default_surface = "semantic"` in `app.toml`, the line adapter also serves `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

## Manifest contract (`app.toml`) and build

- **Identity:** `id = "koi-koi"`, `name = "Koi-Koi"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/koi-koi"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/koi-koi-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 35 inline `expect` tests)
- **Build & test:** From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/koi-koi/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/koi-koi/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/koi-koi/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/koi-koi/stdio/build.sh
```

## Solo play (2026-12-24)

`cpu` plays the seat on turn (own hand + public info only), `hint` advises the seat on turn privately, `next`/`rematch` starts a new match after the end. A declared button row in the view drives the default-controls deck, text box, and Quake terminal.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, `core/App.roc:78-88`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, `core/App.roc:78-88`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, `core/App.roc:90-99`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & Capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol), [`roc-web-wasm` Capability Protocol](../../examples/roc-web-wasm/ABI.md#capability-protocol))**:
  [`core/App.roc`](core/App.roc) (lines 150–151) implements `wants = |_model| "{}"`,
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`; 35 inline `expect` checks in `core/App.roc`).
