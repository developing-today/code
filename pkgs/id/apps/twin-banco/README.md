# Twin Banco

Choose a side and try to finish six deals above six play chips. A picks Player, D picks Bank and W picks Tie. S switches between one and two chips when affordable. X deals. The trail shows each winner in order. The line below it gives the result, your bet and its net change.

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

Seed zero route `dxaxdxaxdxax` alternates Bank and Player. It finishes with 12 chips.

All chips are fictional, local to the run and have no monetary value. There are no purchases or external services. The seeded sequence is reproducible. Use `reset` to replay it. Snapshots use the `B1` encoding in `game/Game.roc` (odd length 15 to 27 UTF-8 bytes encoding the offset seed, current side/stake, and deal logbook; malformed or non-canonical snapshots fall back to `init(0)`).

## Platforms and capabilities

Declared in `app.toml`:

- Route: `/twin-banco` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/twin-banco-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/twin-banco/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 15 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Arcade pass (lane RJ): word/button controls (`player`/`bank`/`tie`/`stake`/`deal`, enter/space deals), goal-progress and last-deal warnings in view, and `next` after a result starts a fresh shoe instead of replaying the same seed.
