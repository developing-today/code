# Slipstream Sleds

Slipstream Sleds is a two-rider, hotseat race. Each round records one choice
for each rider, then resolves both choices together. On straight rounds,
`draft` gains one heat when that rider starts behind. When riders are tied, a
drafting sled tucks in and holds position while a coasting sled moves ahead.
On every fourth round, `boost` spends two heat to move three spaces instead
of one. The track is twelve spaces long; riders crossing the line in the same
round tie, even if their distances differ. Sleds never occupy or block one another, so a boost
can pass a trailing sled without contact.

The pure rules live in `game/Game.roc`. The `program/`, `web/`, and `stdio/`
entrypoints import that same module for `roc-world`, `roc-web-wasm`, and
`roc-stdio`. This first slice is hotseat only; it has no online matchmaking
or protected remote seats.

## Play

Choose Coast, Draft, or Boost for each rider. In line play, enter `p1 coast`,
`p1 draft`, or `p1 boost`, then one of the same commands for `p2`. The game
waits for both inputs before it changes either rider, so input arrival order
does not decide the outcome. In the browser, tap the six labelled controls
below the board. Enter `reset` to rematch on the fixed starting grid.

Draft on straights to build heat. A turn boost is available only with at
least two heat. The board explains which section is active and shows pending
choices; the touch controls wrap at 360 px.

The versioned `S1` snapshot is an even-length ASCII save from 4 to 100 UTF-8
bytes: a four-byte header (`S1` plus two pending-choice digits) plus two
choices per round for at most 48 rounds (even repeated tied drafts advance on
turns). The journal stores resolved action pairs; replay starts from the fixed
initial state and re-applies those pairs, falling back to `init(0)` on
malformed snapshots. `records` publishes the current result as JSON with an
`app_result` record. Named Roc expects (`19` in `game/Game.roc`) cover
simultaneous input order, drafting, turn boosting and passing, finish ties,
reset/rematch, replay, and snapshot bounds.

## Platforms and capabilities

Declared in `app.toml`:

- Identity & genres: `id = "slipstream-sleds"`, `name = "Slipstream Sleds"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`
- Program: `[program]` (`kind = "roc-world"`, `source = "program/"`)
- Route: `/slipstream-sleds` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/slipstream-sleds-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Build and test

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/slipstream-sleds/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/slipstream-sleds/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/slipstream-sleds/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/slipstream-sleds/stdio/build.sh
```

The nightly/manual `id roc game` workflow runs these checks; the commands
above exercise all three advertised entrypoints.
