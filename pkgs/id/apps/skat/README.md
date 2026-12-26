# Skat (skat)

Three-seat Skat on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), with the bidding auction, the skat exchange, suit, grand and null contracts, ramsch when every seat passes, per-viewer hands, and solo play against deterministic CPU seats (`solo`: you are `p1`, the CPU plays `p2` and `p3`; default is hotseat). Part of the card games in the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed> [hands]`.

## How a match goes

1. Seats `p1` to `p3`. The 32-card deck has 7, 8, 9, 10, jack, queen, king and ace in four suits. Each seat gets ten cards and two go face down to the skat. The deal moves one seat each hand, starting with `p1`. Forehand sits left of the dealer, then middlehand; the dealer is rearhand.
2. Auction: middlehand bids game values (18, 20, 22, 23, 24, ...) to forehand, who holds or passes. Rearhand then bids to the seat left. The last seat standing is the soloist at the last value held. With no bid at all, forehand may still open; if it passes too, the hand is played as ramsch.
3. The soloist picks up the skat and lays two cards away, or declares straight away for a hand game. Games are clubs, spades, hearts, diamonds, grand or null.
4. Forehand leads. Follow the suit led, where every jack belongs to trump in suit and grand games; otherwise play anything. Jacks rank clubs, spades, hearts, diamonds above every other trump. In null there is no trump and cards rank 7 8 9 10 jack queen king ace.
5. A match is nine hands unless `new` asks for another number (1 to 36); `new <seed>` without a number keeps the current match length. The highest total wins; equal highest totals tie, and the final view grades the result (S/A/B/C/D by winning margin; in solo, by `p1`'s margin). After the match, `next` starts a new match at seed+1, keeping the mode, match length and viewer. Seeds wrap into 1 to 1000000006, so a seed is never silently 0.

In solo play the CPU seats bid, hold or pass by hand strength — more desperately in the last hands, most of all when trailing on the final hand — pick up the skat (or declare a very strong null or grand hand game instead), discard low non-trump points, declare by hand evaluation, and play partner-aware card play (win cheaply, smear points on a partner's trick, shed low, dump points in ramsch, duck under the soloist in null). They decide only from their own hand and public state (auction, trick, scores) — never another hand or the skat unless soloist — and their moves go through the same handlers, so they are journaled and snapshot replay (seed plus moves, CPU off) reproduces the game exactly. There is no hint or auto-play command for the human; the legal-play list and Buttons row state the rules, not a recommendation.

Every view carries `GOAL:`, `DANGER:` and `GRADE:` lines (what wins the hand, what loses it — overbid, defenders reaching 60, one null trick, the ramsch pile, the final hand — and the live or final grade), a leader line, and a state-aware `Buttons: [cmd] [cmd] ...` row. Every bracket label is a command the parser accepts verbatim in that state for that viewer, so a button deck, text box or terminal can send the label exactly: legal bid values and `pass` for the asker, `hold`/`pass` for the answerer, `pickup` plus legal declarations (null only when its value covers the bid), neutral discard pairs from your own hand, exactly your legal plays, the seat switch when you are waiting or spectating (never another seat's cards), and `next`/`new <seed+1> <hands>` after the match. Input is case-insensitive and canonicalised (`BID 018`, `play 10h` record as `bid 18`, `play TH`); empty, unknown, wrong-arity or otherwise invalid input is a loud `ERROR:` and changes no game state at all.

## Scoring

| Item               | Rule                                                                                                                                                                  |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Card points        | ace 11, ten 10, king 4, queen 3, jack 2; the skat belongs to the soloist                                                                                              |
| Suit or grand game | won with 61 or more card points                                                                                                                                       |
| Game value         | base (clubs 12, spades 11, hearts 10, diamonds 9, grand 24) times matadors with or against, plus 1 for the game, 1 for a hand game, 1 for schneider and 1 for schwarz |
| Null               | won by taking no trick; worth 23, or 35 as a hand game                                                                                                                |
| Result             | a won game scores its value, a lost game minus twice its value                                                                                                        |
| Overbid            | a game worth less than the bid is lost at the bid rounded up to its base                                                                                              |
| Ramsch             | jacks are the only trumps, the skat goes to the last trick, and the seat or seats with the most card points lose them                                                 |

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p3` or `as spectator`.

- A seat sees its own hand and, on its turn, its legal plays. The soloist sees the skat it laid away; nobody else ever sees the skat. The matador count is not shown before scoring, since it would leak the soloist's top trumps.
- Records carry the auction, the game, the trick in play and the last one, card counts, tricks taken, scores and the journal, never a card still held.
- A snapshot is the seed, the match length and the accepted moves, with a trailing `check` field. Restore replays the moves, so every hand is the one the seed dealt, and a move list that does not replay is refused. Older snapshots without `check` (or without `solo`) restore exactly as before, aliases in their move list canonicalised; forged fields are bounded (steps, message length and control characters, move length, mode word) and a present `check` must match.

## Commands

| Command                    | Effect                                                      |
| -------------------------- | ----------------------------------------------------------- |
| `solo [on\|off]` / `cpu`   | Toggle solo play: you are `p1`, CPU plays `p2` and `p3`    |
| `as p1\|p2\|p3\|spectator` | Choose the viewer (in solo, only `p1` or `spectator`)      |
| `bid <value>`              | Bid a game value on your turn in the auction                |
| `hold`                     | Hold the value bid to you                                   |
| `pass`                     | Leave the auction                                           |
| `pickup`                   | As soloist, take the skat                                   |
| `discard <card> <card>`    | Lay two cards away after picking up                         |
| `declare <game>`           | `clubs`, `spades`, `hearts`, `diamonds`, `grand` or `null`  |
| `play <card>`              | Play a card: rank then suit, like `JC`, `10H` or `TH`, `7D` |
| `new <seed> [hands]`       | Start a new match (keeping solo mode and, if omitted, length) |
| `next`                     | After the match, rematch at seed+1, keeping the whole setup |
| `help` / `quit`            | Show the commands / leave                                   |

Commands are case-insensitive, take exactly the arguments shown, and anything else — empty input, unknown commands, trailing words, illegal moves — is refused with `ERROR:` and no state change. The Buttons row in every view lists the commands accepted right now, verbatim.

## Manifest & Capabilities

`app.toml` declares app ID `skat` (`name = "Skat"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/skat` (`mode = "adapter"`, `wasm_bundle = "web/skat-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`core/App.roc` emits the empty `wants` envelope `"{}"`.

## Surfaces

## Manifest, wants, records, and snapshots
Declared in `app.toml` and implemented in `core/App.roc`:
- **Manifest:** `id = "skat"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"` (`source = "program/"`), web adapter route `/skat` (`mode = "adapter"`, `wasm_bundle = "web/skat-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
- **`wants`**: returns `"{}"` (no host subscriptions or capability requests).
- **`records`**: emits JSON with `app_id` (`"skat"`), `viewer`, `hand`, `dealer`, `phase`, `turn`, `auction`, `game`, `trick`, `last_trick`, `tricks_taken`, `cards_held`, `scores`, `journal`, `steps`, `last_msg`, and `app_result` (`app_id`, `result_kind: "match"`, `players`, `outcome`: winning seat name, `"tie"`, or `"in_progress"`).
- **`snapshot` / `restore`**: encodes JSON tagged `"v": "SKAT-1"` with `seed`, `hands`, `moves`, `viewer`, `solo` (optional; older snapshots without it restore as hotseat), `steps`, `last_msg`, and a trailing additive `check` field (older snapshots without it restore exactly as before). CPU moves are in `moves`, so restore replays with the CPU off and never double-plays them. `restore` validates `"SKAT-1"`, `1 <= seed < 1000000007`, `1 <= hands <= 36`, move count and per-move length limits, valid `viewer`, `solo` in {`solo`, `hotseat`}, bounded `steps`, a bounded control-free `last_msg`, a matching `check` when present, and full replay without `ERROR` (legacy move aliases compared in canonical form), falling back to `init(0)` on failure.
## Surfaces and build
- `program/` runs on `roc-world`.
- `web/` builds `web/skat-web.wasm` for `roc-web-wasm`; the page buttons are exactly the state-aware Buttons row commands, sent verbatim.
- `stdio/` reads one command per line and prints the viewer's table after each.
From `pkgs/id`, inside `nix develop` (`core/App.roc` includes 45 inline `expect` tests):
```sh
roc test apps/skat/core/main.roc
bash apps/skat/program/build.sh
bash apps/skat/web/build.sh
bash apps/skat/stdio/build.sh
```
