# Twin Banco

Choose a side and try to finish six deals above six play chips. The view declares its controls verbatim, state-aware:

```
Buttons: [Player] [Bank] [Tie] [Stake] [Deal] [Hint] [Reset]
```

`[Stake]` drops out when you hold a single chip (the stake is locked at 1), and a finished shoe instead declares `Buttons: [Next] [Reset] [Hint]`. Every label works exactly as shown — bracketed, capitalized, or typed as a word (`player`, `bank`/`banker`, `tie`, `stake`, `deal`, `hint`, `next`, `reset`) — so the button deck, the text box, and the terminal all drive the same commands. Keys work too: A/D/W pick Player/Bank/Tie (arrows and P/B/T also pick), S or `1`/`2` sets the stake, X/Enter/Space deals, H or `?` asks for a hint, R resets. Unknown commands, a premature `next`, and an unaffordable stake answer back in the status line instead of failing silently, without touching chips or rounds. The view always shows the goal and how far you are from it, a `DANGER:` line when one chip, an all-in stake, a Tie call, or a last deal puts the shoe at risk, and a contextual `Hint:` line. After a result, `next` escalates to the following seed's shoe while preserving your side/stake setup (a Bank x2 finish starts the next shoe at Bank x2); `reset` replays the same seed. The trail shows each winner in order. The line below it gives the result, your bet and its net change.

Aces count one, tens and faces count zero. Only the last digit of the total counts. An opening eight or nine on either side stops both hands. Otherwise Player draws through five. If Player stands, Bank draws through five too. After a Player draw, Bank follows this table.

| Bank total | Draw when Player's third card is |
| ---------- | -------------------------------- |
| 0 to 2     | Any value                        |
| 3          | Anything except 8                |
| 4          | 2 to 7                           |
| 5          | 4 to 7                           |
| 6          | 6 or 7                           |
| 7          | Never                            |

Player and Bank wins pay even chips. In this no-commission variant a Bank win on six returns Bank stakes without a gain. A tied deal returns both side bets and pays eight to one on Tie. Running out of chips ends play early. A fresh 52-card deck supplies each deal. T means ten. C, D, H and S mean clubs, diamonds, hearts and spades.

Seed zero route `dxaxdxaxdxax` alternates Bank and Player. It finishes with 12 chips and wins. Backing the wrong side every deal, `axdxaxdxaxdx`, loses all six chips on the last deal; staking two into the same trap, `asxdxax`, busts after three deals; three wins against three losses, `dxaxdxdxaxdx`, draws at six chips. Win, lose, bust, and draw routes are all covered by `expect` checks, as are the verbatim button labels and the legacy snapshot bytes (`B11000000000000100010001000` for the winning route, unchanged).

All chips are fictional, local to the run and have no monetary value. There are no purchases or external services. The seeded sequence is reproducible. Use `reset` to replay it. Snapshots use the `B1` encoding in `game/Game.roc` (odd length 15 to 27 UTF-8 bytes encoding the offset seed, current side/stake, and deal logbook; malformed or non-canonical snapshots fall back to `init(0)`).

## Platforms and capabilities

Declared in `app.toml`:

- Identity & program: `id = "twin-banco"`, `name = "Twin Banco"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- Route: `/twin-banco` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/twin-banco-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`game/Game.roc:233` returns `wants = |_m| "{}"`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/twin-banco/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 31 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Arcade pass (lane RJ): word/button controls (`player`/`bank`/`tie`/`stake`/`deal`, enter/space deals), goal-progress and last-deal warnings in view, and `next` after a result starts a fresh shoe instead of replaying the same seed. Arcade-quarter pass (lane WV, issue #31641 tranche FR): bracketed/capitalized button labels and aliases (`banker`, `p`/`b`/`t`, `1`/`2`, `go`, `h`/`?`, `r`, `n`) all drive the same commands as the declared state-aware `Buttons: [...]` row; invalid input, premature `next`, and locked stakes give status feedback; the view carries Goal/DANGER/Hint lines; `next` preserves the finished side/stake setup on the escalated seed; win, lose, bust, and draw are playable to completion in expects; the legacy `B1` snapshot format is unchanged.
