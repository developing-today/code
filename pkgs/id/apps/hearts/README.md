# Hearts (hearts)

Four-seat Hearts for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, part of the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform. The seed always matters: it is normalised into a non-zero range, so no seed value collapses to an ignored default deal.

## How a match goes

1. Seats `n`, `e`, `s` and `w` each get 13 cards. The deal publishes the SHA-256 of the shuffled deck in the journal.
2. Each seat passes three cards: left on the first hand, right on the second, across on the third, and no pass on the fourth. The cycle then repeats.
3. The holder of the two of clubs leads it. Players follow suit when they can, and the highest card of the suit led takes the trick and leads the next.
4. Each heart taken is a point and the queen of spades is 13. A seat that takes all 26 shoots the moon, and every other seat takes 26 instead.
5. When the hand ends, the journal reveals the deck, every original hand and every pass, and checks the deck against its commitment.
6. The match ends when a seat reaches the target, 100 by default. The lowest score wins, and a tie shares the win. `next` then rematches at seed + 1 with the same target and CPU setting; `reset` replays the same deal, also keeping target and CPU setting.

Every view states the stakes in three lines: **GOAL** (lowest score wins, the target, and the point values), **DANGER** (whether the queen of spades is still out, in the trick, or gone; whether hearts are broken; what the open trick is worth and who is winning it; who is closest to the target; who leads; and the current heat), and **GRADE** (a provisional letter for your standing and assist use while the match runs, final once it ends — winning big with few assists grades S, trailing far grades D). Scores are shown as total + this hand + assist debt.

Heat is the escalating challenge: it starts at 1, rises with the hand number, and rises again when a seat is within one hand of the target. The CPU seats play sharper as heat climbs.

## Solo play (CPU opponents)

`solo` (or `cpu on`) makes e, s and w CPU opponents and you seat n; `cpu off` returns to hotseat. The CPU seats pass and play inside the same update until your pass or your play, deciding fairly from their own hand and the public table only — never from another seat's cards.

`hint` suggests your pass or play and `auto` makes that move for you, but neither is a free oracle: a hint adds +1 assist debt, an auto +2, each seat gets at most 4 assists per hand, and the debt is added to that seat's score when the hand ends. Once the cap is spent, both are refused and disappear from the button row.

The view declares a state-aware button row, `Buttons: [cmd] [cmd] ...`, where every bracket label is exactly a command the parser accepts verbatim in that state: your legal cards on your turn, `[hint] [auto]` only while it is your move and an assist remains, `[solo]` or `[cpu off]`, `[next]` only once the match is over, and `[reset] [help]` throughout. Commands are case-insensitive, so a label sent as written and a typed command parse the same way. Junk — empty input, an unknown command, the wrong number of arguments, an illegal card — is refused with a loud `ERROR:` message and changes no game state (no step counted, no CPU move). `quit` really quits: play refuses until `reset` or `new` starts again.

## Rules enforced

- The first trick is led with the two of clubs, and takes no heart and no queen of spades unless a hand holds nothing else it may play.
- A seat must follow the suit led when it can.
- Hearts cannot be led until a heart has been played, unless the leader holds only hearts.

## Hidden information

Every view is a projection for one viewer, picked with `as n`, `as e`, `as s`, `as w` or `as spectator`.

- A seat sees its own hand, the cards it passed and received, and its legal plays on its turn.
- Other hands appear only as card counts. A spectator sees no hand at all. The danger line reports only public table state (scores, the open trick, hearts broken, and whether the queen has been played yet, which everyone at the table watched happen).
- Records carry counts, scores, assist debt, the open trick, the commitment and the journal, never a card still in a hand; a hint message is redacted there because it names cards from the viewer's own hand. The journal names cards only as they are played and in the reveal after the hand.
- A restore rebuilds the deal from the seed and hand number, so the deck and the commitment are always the dealer's own, and bounds every stored field against what a real game can reach: cards held once with honest hand sizes, points taken matching the completed tricks, scores and winners consistent with the target, passes out of the dealt hand, consecutive trick seats with the turn to match, an honest last trick and broken flag, assist debt within its cap, and no journal reveal of the hand still being played. Newer snapshot fields ride as an additive suffix, so older snapshots still restore, with zero debt/assists and quit off.

## Commands

| Command                     | Effect                                                                                               |
| --------------------------- | ---------------------------------------------------------------------------------------------------- |
| `as n\|e\|s\|w\|spectator`  | Choose the viewer                                                                                    |
| `solo` \| `cpu on\|off`     | CPU opponents for e/s/w (you are n), or hotseat                                                      |
| `hint` \| `auto`            | Suggest a pass/play (+1 debt), or make the suggested move (+2 debt); cap 4 assists per seat per hand |
| `pass <card> <card> <card>` | Pass three cards during the passing phase                                                            |
| `play <card>` or `<card>`   | Play a card on your turn                                                                             |
| `next` \| `reset`           | After match over: rematch at seed + 1; replay the same deal (both keep target and CPU setting)       |
| `new <seed> [target]`       | Start a new match; the target is 1 to 1000 points, 100 by default (keeps the CPU setting)            |
| `help`, `quit`              | Show the commands, or quit until `reset`/`new`                                                       |

Cards are written rank then suit, in either case: `2C`, `10D` or `TD`, `QS`, `AH`. Commands are case-insensitive too.

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/hearts/app.toml` and verified against `core/App.roc` and the host adapters (see the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing:** `id = "hearts"`, `name = "Hearts"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/hearts"`), `wasm_bundle = "web/hearts-web.wasm"`.
- **Supported Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:174` (33 inline `expect` tests).
- **Adapter Bindings:** `program/main.roc` and `web/main.roc` export `program = App.program`; `stdio/main.roc` exports `program = App.stdio_program`.

## Build and test

From repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hearts/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hearts/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hearts/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hearts/stdio/build.sh
```

- `program/build.sh` builds `program/hearts.wasm` (`--target=wasm32 --wasm-memory=8454144`), runs `wasm-opt -Os --all-features`, `wasm-tools strip`, and `wasm-tools validate`.
- `web/build.sh` builds `web/hearts-web.wasm` with the same wasm32 build/optimize/strip/validate pipeline and checks `wasm_size_budget hearts hearts-web.wasm`.
- `stdio/build.sh` builds `stdio/hearts-stdio` (`--target=x64musl`).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T02:00:41Z` (`origin/main` `d1184387a266`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                        | Verified source / contract alignment                                                                                                                                                                                               |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "hearts"`, `name = "Hearts"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`                                                                                                 | Matches `layout`/`records` `app_id = "hearts"` (`core/App.roc:958,969,991`) and directory `pkgs/id/apps/hearts/`.                                                                                                                  |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                        | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:93`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/hearts.wasm`.    |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/hearts"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/hearts-web.wasm`.                                  |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/hearts-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L16`) binds `App.stdio_program` (`core/App.roc:100`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/hearts-stdio`. `core/App.roc` has 33 inline `expect` checks (`L1323-1711`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                              | `wants = \|_model\| "{}"` (`core/App.roc:173-174`) declares no host subscriptions or capability requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                             |
