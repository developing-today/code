# Summit Bluff

A pass-and-play version of Liar's Dice. Four seats get three dice each.
**U** sets 1–4 local humans and **V** cycles difficulty before the opening
bid. In shared play, pass the device before pressing **X** to see your cup.

1. A bid claims there are at least the stated number of dice showing
   that face across all cups. Ones are ordinary. **A/D** step through
   higher bids, **W/S** jump six steps and **X** commits a bid.
   Three twos beat three ones. Four ones beat three sixes.
2. Instead of raising, press **Z** to challenge the previous bid.
   The bidder loses one die if the count falls short. Otherwise the
   challenger loses a die. The table reports the count after each call.
3. Reroll after each challenge. The loser opens, or the next surviving
   player opens if the loser is out. Last player with dice wins.

**B** plays one decision automatically. **C** advances a CPU in manual
hosts. Buttons `[< -1] [> +1] [^ +6] [v -6] [Bid X] [Challenge Z] [Auto B]`
are declared in the view for the default-controls deck, text box and
Quake terminal, and word commands (`left`, `right`, `up`, `down`, `bid`,
`challenge`, `cpu`, `auto`, `humans`, `level`, `next`) work too. The view
shows live points (100 per die left, +500 for the last cup) and whether
your cup alone covers the standing bid or the bid cannot be true. After
the match, **N** / `[Next N]` rematches on the next seed with the same
humans and difficulty. Easy makes small raises, normal considers its own dice and the
number of unseen dice, and hard compares support for all six faces.
Bots receive no information about other cups. **reset** restarts.

The deterministic replay uses the `S4` snapshot encoding in `game/Game.roc`
(odd length 17 to 963 UTF-8 bytes encoding the offset seed, human count,
difficulty, cursor, and action path; malformed or non-canonical snapshots
fall back to `init(0)`). The cover screen is intended for trusted local games.

## Platforms and capabilities

Declared in `app.toml`:

- Route: `/summit-bluff` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms (8): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/summit-bluff-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `{"v":1,"subscribe":[],"requests":[]}`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/summit-bluff/` (each build script delegates to `scripts/build-midway.sh`):

```sh
roc test game/main.roc        # 30 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
