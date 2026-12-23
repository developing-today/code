# Koi-Koi (koi-koi)

Two-seat Koi-Koi on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`), with the 48-card hanafuda deck, month matching, yaku, the koi-koi call and per-viewer hands. Part of the card games in the hidden-information game suite (#21455).

The app is pure (`purity = "pure"`, `permissions = []`, `wants` returns `"{}"`): it reads no clock and no random source. Each round's deck is shuffled from the match seed and the round number, so the same commands give the same game on every platform. `init(seed)` normalizes seed `0` to `1` and reduces positive seeds modulo `1000000007`; `new <seed> [rounds]` requires `seed >= 1` (`ERROR: invalid_seed` otherwise) and `rounds` in `1..12` (default `12`).

## Cards

The deck has twelve months of four cards. A card is named by its month and a letter from its best card down, and views add its picture: `1a:crane`, `3a:curtain`, `9a:sake`, `11a:rainman`, `12d:paulownia`.

| Kind | Cards |
| --- | --- |
| Brights | 1a crane, 3a curtain, 8a moon, 11a rain man, 12a phoenix |
| Animals | 2a, 4a, 5a, 6a butterflies, 7a boar, 8b, 9a sake cup, 10a deer, 11b |
| Ribbons | poetry 1b 2b 3b, blue 6b 9b 10b, plain 4b 5b 7b 11c |
| Plain | every other card; the sake cup also counts as plain |

## How a match goes

1. Seats `p1` and `p2`. Each round deals eight cards to each seat and eight face up to the field; the other 24 are the draw pile. A deal that puts a whole month on the field is shuffled again.
2. The dealer moves first, `p1` in the first round. On a turn a seat plays a hand card. With one field card of its month it captures both; with two it names which one (`play 3c 3a`); with three it captures all four; with none the card joins the field. Then the top card of the pile is turned and matched the same way, taking the best card when two match.
3. A turn that makes or betters the seat's yaku stops play for a choice: `stop` scores the yaku and ends the round, `koikoi` plays on. A seat whose hand is empty stops at once.
4. With no stop before both hands are empty, the round scores nothing.
5. The winner of a round deals the next; after a scoreless round the same seat deals again. A match is twelve rounds unless `new` asks for fewer. The higher total wins; equal totals tie.

## Yaku

| Yaku | Points |
| --- | --- |
| Five brights | 10 |
| Four brights without the rain man | 8 |
| Four brights with the rain man | 7 |
| Three brights without the rain man | 5 |
| Curtain and sake cup | 5 |
| Moon and sake cup | 5 |
| Boar, deer and butterflies | 5, plus 1 per other animal |
| Three poetry ribbons | 5, plus 1 per other ribbon |
| Three blue ribbons | 5, plus 1 per other ribbon |
| Five animals | 1, plus 1 per extra |
| Five ribbons | 1, plus 1 per extra |
| Ten plain cards | 1, plus 1 per extra |

A stop is worth the yaku total, doubled at 7 points or more, and doubled again when the other seat had called koi-koi this round.

## Hidden information, records, and snapshots

Every view is a projection for one viewer, picked with `as p1`, `as p2` or `as spectator`.

- A seat sees its own hand. The field, the captured cards and each seat's yaku are public. Nobody sees the pile.
- **Records:** `records` emits JSON with `app_id`, `viewer`, `round`, `dealer`, `phase`, `turn`, `field`, `captured`, `yaku`, `cards_held`, `pile` (count), `scores`, `journal`, `steps`, `last_msg`, and `app_result` (`app_id: "koi-koi"`, `result_kind: "match"`, `players: ["p1", "p2"]`, `outcome: "in_progress" | "p1" | "p2" | "tie"`), never a card in a hand or the pile.
- **Snapshots:** `snapshot` emits JSON `{ "v": "KOIKOI-1", "seed", "rounds", "moves", "viewer", "steps", "last_msg" }`. `restore` validates version, seed (`1..1000000006`), rounds (`1..12`), viewer, move cap, and full error-free replay, falling back to `init(0)` (seed `1`) on failure.

## Commands

| Command | Effect |
| --- | --- |
| `as p1\|p2\|spectator` | Choose the viewer |
| `play <card> [<field card>]` | Play a hand card, naming the field card when two match |
| `koikoi` | Play on after making a yaku |
| `stop` | Score your yaku and end the round |
| `new <seed> [rounds]` | Start a new match of 1 to 12 rounds |
| `help` / `quit` | Show the commands / leave |

## Surfaces, build, and test

All rules, projections, and 26 inline `expect` tests live in `core/App.roc`. `app.toml` declares web adapter route `/koi-koi` and `wasm_bundle = "web/koi-koi-web.wasm"`.

- `program/build.sh` builds `program/koi-koi.wasm` for `roc-world`.
- `web/build.sh` builds `web/koi-koi-web.wasm` for `roc-web-wasm`; the page buttons send `koikoi`, `stop`, `new 1` and `help`.
- `stdio/build.sh` builds `stdio/koi-koi-stdio`, which reads one command per line and prints the viewer's table after each.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/koi-koi/program/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/koi-koi/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/koi-koi/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/koi-koi/stdio/build.sh
```
