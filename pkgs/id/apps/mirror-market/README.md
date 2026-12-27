# Mirror Market

A street market has a row of stalls on each side. Every stall hangs a sign showing its ware, a letter, and which way the sign faces, `<` or `>`. Make your south row the reflection of the north row: the same stalls read right to left, with every sign turned around. The `Mirror` line shows the row you are aiming for.

A trade mirrors a span of your stalls. The stalls in it swap ends, and every sign in it turns. Trading the same pair twice puts the display back, and picking the same stall for both ends turns just that one sign.

A/D or arrow keys move the cursor (wrapping at the ends). X picks one end of a span, and X again picks the other end and makes the trade. U lets go of a picked end, or else takes back the last trade. **H** / `[Hint H]` stages the span whose mirror leaves the most stalls matching (X then makes that trade) for a 50-point hint cost. Buttons `[<] [>] [Trade X] [Hint H] [Undo U]` are declared in the view for the default-controls deck, text box and Quake terminal; word commands (`left`, `right`, `trade`, `hint`, `undo`, `level`, `next`) work too. The `Match` line marks each stall that already matches with `ok`, so nothing depends on colour.

V before play picks the level. The Tutorial is one fixed street of four stalls, two trades from solved. Normal has five stalls and Hard has six. Those are dealt from the seed: the north row is shuffled, and your row starts as its reflection, mixed by random trades. Par is the number of mixing trades, at least three on Normal and five on Hard, and a street that would end one trade from solved gets another. Because the mix is made of trades, every street can be solved.

The live score is 100 per matching stall, minus 25 per trade over par and 50 per hint, plus the solve bonus of 500 and 25 for every trade under twice the par. A solve is graded S/A/B/C against par. After a win, **N** / `[Next N]` deals the next seed one level harder (capped at Hard). Saves hold the seed, the level and every input, at most 600, and restore replays them.

## Manifest and platforms

`app.toml` declares `id = "mirror-market"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"` (`source = "program/"`), and web adapter route `/mirror-market` (`mode = "adapter"`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/mirror-market-web.wasm`), `roc-stdio` (`stdio/main.roc`, where sending `records` prints the JSON `records` output), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`)
- **Snapshots:** `MM1` tape format (`Tape.write` / `Tape.replay`, up to 600 inputs, falling back to `init(0)` on invalid input)

## Build and test

From the repository root (remote CI / Fleet runner inside `nix develop ./pkgs/id` is the supported verification path; `game/Game.roc` contains 33 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mirror-market/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-market/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-market/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-market/stdio/build.sh
```

All three `build.sh` scripts delegate to `pkgs/id/scripts/build-midway.sh`.
