# Oh Hell (oh-hell)

Oh Hell for 3 to 5 seats on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), with exact bids, trump from the up-card and per-viewer hands. Part of the card games in the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed>`.

## How a match goes

1. Seats `p1` to `p5` play clockwise, four by default. `seats <3-5>` changes the number before the first bid.
2. A match is 19 hands. Hand sizes climb from 1 card to 10 and fall back to 1. After the deal, the next card of the deck is turned up, and its suit is trump for the hand. The journal publishes the SHA-256 of the shuffled deck.
3. Starting left of the dealer, each seat bids once: the exact number of tricks it expects to take, from 0 to the hand size. Bids are public.
4. The seat left of the dealer leads. Players follow suit when they can, and any card may be led. The highest trump takes the trick, or the highest card of the suit led when no trump was played.
5. When the hand ends, each seat scores, and the journal reveals the deck and every original hand and checks the deck against its commitment. The deal moves one seat clockwise.
6. After the 19th hand the highest total wins. A tie is shared.

## Scoring

| Result                     | Points          |
| -------------------------- | --------------- |
| Seat takes exactly its bid | 10 plus the bid |
| Seat takes more or fewer   | 0               |

There is no rule against the bids adding up to the hand size.

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p5` or `as spectator`.

- A seat sees its own hand and, on its turn, its legal plays.
- Other hands appear only as card counts. A spectator sees no hand at all.
- Records carry counts, the up-card, bids, tricks won, scores, the open trick, the commitment and the journal, never a card still in a hand. The journal names cards only as they are played and in the reveal after the hand.
- A restore rebuilds the deal from the seed, attempt salt, the seat count and the hand number, so the deck, the up-card and the commitment are always the dealer's own. It refuses unreachable snapshots: a card a seat was not dealt, wrong per-seat counts, a broken bid pattern or trick order, a forged last trick, scores above the attainable bound, winners that are not the argmax (or the forfeit set), or an early "over". Snapshot fields for attempt/debt/hints/forfeit are additive only, so clean legacy snapshots are byte-identical and legacy snapshots still restore.

## Commands

| Command                | Effect                                                                                                                                                           |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `as p1..p5\|spectator` | Pick your seat before bidding (one pick per attempt; locked once bidding starts so CPU hands stay hidden; spectating and returning to your own seat are allowed) |
| `seats <3-5>`          | Set the number of seats before the first bid                                                                                                                     |
| `bid <0-hand size>`    | Bid on your turn during the bidding phase                                                                                                                        |
| `play <card>`          | Play a card on your turn                                                                                                                                         |
| `cpu`                  | CPU bids/plays the seat on turn (never your own seat, even while spectating), for solo play                                                                      |
| `hint`                 | Suggest your bid/card, on your turn, once per hand, +5 debt                                                                                                      |
| `next`                 | After the match: a win escalates (+1 seat to 5, then a 15-debt champion handicap), a loss eases (-1 seat to 3), both on a fresh salted deal                      |
| `reset`                | Restart the setup on a fresh salted deal (never the peeked board); +25 debt mid-match                                                                            |
| `new <seed>`           | Start a new match with the same seats; +30 debt mid-match (seed-shopping is priced)                                                                              |
| `help`, `quit`         | Show the commands, or quit (mid-match quit is a forfeit: a recorded loss, +50 debt)                                                                              |

Cards are written rank then suit, in either case: `2C`, `10D` or `TD`, `QS`, `AH`.

**Goal:** the highest total after hand 19 wins; an exact bid scores
10+bid, a miss 0. The view always shows `GOAL:`, `SCORE:` (your gross,
debt and net) and `GRADE:` lines — grade bands S>=200, A>=160, B>=120,
C>=80, D>=40, F<40 on net score (gross minus debt), projected at the
current pace — and a state- and viewer-aware button row listing only
buttons that work verbatim in that state: `Buttons: [Cpu] [Help]
[Reset] [Quit]` when another seat is on turn, `[Hint]` instead of
`[Cpu]` on your turn with the hint unspent, and `Buttons: [Next]
[Reset] [Help] [Quit]` once it is over. A viewer-scoped `DANGER:` line
fires when your exact bid is gone, must be ducked home, or you trail
the leader in the final hand, and a `RESULT: YOU WIN` / `YOU LOSE`
line at the end. Debt (hints, mid-match reset/new, forfeit, champion
handicap) survives reset and snapshot/restore and is capped; every
reset/retry/next re-deals with an attempt salt, so a peeked board never
replays identically. Button labels work verbatim; capitals, brackets,
one-letter keys (`c`/`h`/`n`/`r`), word numbers (`bid one`, `seats
three`) and capital seats (`as P2`) canonicalise to the same commands.
Empty, malformed, extra-argument and unknown input is always refused
with an `ERROR:` message and changes no state, never silently ignored.

## Manifest and capabilities

Declared in [`app.toml`](app.toml) and implemented in [`core/App.roc`](core/App.roc):

- **Identity**: `id = "oh-hell"`, `name = "Oh Hell"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`.
- **Program & web adapter**: `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/oh-hell"`).
- **Platforms**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/oh-hell-web.wasm"`.
- **Capabilities**: `purity = "pure"`, `permissions = []`; `core/App.roc:174` exports `wants = |_model| "{}"` (accepted as an empty wants payload by `id_caps::world_caps::parse_wants`) and defines 26 inline `expect` checks.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/oh-hell/core/main.roc
bash apps/oh-hell/program/build.sh
bash apps/oh-hell/web/build.sh
bash apps/oh-hell/stdio/build.sh
```

The `program/main.roc` and `web/main.roc` adapters expose `App.program`, while `stdio/main.roc` exposes `App.stdio_program` from `core/App.roc`. Build outputs:

- `program/build.sh` builds `program/oh-hell.wasm` (`--target=wasm32 --wasm-memory=8454144`), runs `wasm-opt -Os --all-features`, `wasm-tools strip`, and `wasm-tools validate`.
- `web/build.sh` builds `web/oh-hell-web.wasm` (`--target=wasm32 --wasm-memory=8454144`), runs `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`, and enforces `wasm_size_budget oh-hell oh-hell-web.wasm` via `../../../examples/wasm-size-budget.sh`.
- `stdio/build.sh` builds `stdio/oh-hell-stdio` (`--target=x64musl`).

Solo play (2026-12-24, hardened lane WK; second arcade pass lane JI):
`cpu` bids/plays the other seats (it refuses your own seat, even while
spectating), so one human can play against CPU seats; the viewer is
locked once bidding starts so CPU hands stay hidden; `hint` suggests
your bid/card on your turn, once per hand, for +5 debt; `next` after
the match escalates a win (+1 seat, then champion handicap) or eases a
loss (-1 seat); `reset`/`new` mid-match cost debt and re-deal a salted
board; `quit` mid-match is a forfeit. Button row is state-aware with
no dead buttons: `[Cpu]` or `[Hint]` as the turn dictates, then
`Buttons: [Next] [Reset] [Help] [Quit]`.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T23:00:48Z` (`origin/main` `a28d53ab675c`, producer `Gemini`, reconciled README `expect` count to `26` at `b0d0a6e4e58a`; 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                         | Verified source / contract alignment                                                                                                                                                                                               |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "oh-hell"`, `name = "Oh Hell"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`                                                                                                | Matches `layout`/`records` `app_id = "oh-hell"` (`core/App.roc:894,906,933`) and directory `pkgs/id/apps/oh-hell/`.                                                                                                                |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                         | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:83`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/oh-hell.wasm`.   |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/oh-hell"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/oh-hell-web.wasm`.                                 |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/oh-hell-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L16`) binds `App.stdio_program` (`core/App.roc:90`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/oh-hell-stdio`. `core/App.roc` has 26 inline `expect` checks (`L1041-1643`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                               | `wants = \|_model\| "{}"` (`core/App.roc:173-174`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                        |
