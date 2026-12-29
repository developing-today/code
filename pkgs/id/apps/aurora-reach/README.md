# Aurora Reach

## Wake Rush

Launch [the live game](https://id-launchpad.developing-today.workers.dev/try/reach/). Hold the stick left toward Pip. You can also drag over the sea, use WASD or the arrow keys, or steer with a standard gamepad. Time starts on the first steering input or when you press Start. Use Space or the dash button to burst through an incoming charge. Steer back into the lighthouse ring to bank the tow.

- Calm gives you 48 seconds and five hearts. Arcade gives 35 and three. Storm gives 25 and two.
- Bring home one, two or three passengers in one trip for 100, 300 or 600 points. Each pearl adds 80 points, two seconds and a fresh dash. The first three stuns per bay earn 40 each. Earn ten per whole second left plus 150 for a crossing without damage.
- Bank all three to advance. Pick an upgrade, then clear the
  next bay. After three bays, bank your score or start a faster
  lap with `again`. Losing offers `again` as a retry of the same
  level and seed with the score reset; `restart` does the same
  at any time, so neither can farm pearls or cargo. Points carry over, but upgrades reset. The next-bay forecast shows the hunters, reefs, warning time, and hunter speed.
- The real-time mode runs in a browser. The host resolves steering and contacts at a fixed 60 Hz. Roc updates the rescue counters and cooldowns on contacts and a 10 Hz clock. Each save combines a bounded WR1 rules checkpoint with at most 3,240 steering samples since the last bay launch. On reload, the game replays those samples before displaying a pause screen.

### Retry, inspect the finish, and share scores

- Choose **Retry this bay · Practice** from Pause or the results. It restores the bay’s starting score, clock, and upgrades without erasing earlier results. The rest of that run is practice and won’t count toward competitive boards.
- On the results screen, choose **View bay** to see the frozen finish without the overlay, then **Show results** to bring it back.
- Open **Scores & times** to see local history. Recent includes practice and unfinished runs. If the public League is available, signed-in players can explicitly choose to publish a finished standard score. Published results are public and marked self-reported.

## Last Rescue

Launch [the rescue campaign](https://id-launchpad.developing-today.workers.dev/try/reach/#rescue) or enter `rescue 0` in the terminal. Charts 0 through 5 rotate the three passengers and mirror the coastline. Get two to the lighthouse in each of three bays. Save all nine for a perfect rescue.

- Move with `w`, `a`, `s`, `d` or wait with `.`. Every legal move spends one unit of fuel. Krakens aim at your current square. Watch the forecast. Swapping places with one costs a heart too.
- Capital letters jump two tiles. Skip a reef or sail through a strike unhurt. Only the landing tile counts. Try `a` then `A` on the first chart to rescue Pip. The jump costs one charge and he returns two.
- Rue adds four fuel and Bo adds a heart. A can holds six fuel. The pearl is worth 300 points. Each passenger adds 150 and all three together earn a further 200 on docking. Reaching port adds 500 plus ten per unused fuel.
- Docking with two aboard ends that bay immediately. Choose
  `tank`, `jets` or `armor` for the rest of the voyage. `rescue`
  restarts the same chart; `ocean` starts Free Sail. Blocked or
  unknown commands cost no fuel and say why in a Note line.
- The browser saves locally. Its logbook can race a completed voyage turn by turn. Each LR1 replay carries a chart number and accepted actions, capped at 256 bytes. The guest reconstructs the score. A replay does not authenticate who sailed.

Run `node apps/aurora-reach/test-rescue.mjs` from `pkgs/id` on Fleet after building the web guest. The pilot plans routes with a separate model, checks the forecast and score after each action, and reopens checkpoints in a second instance.

## Free Sail

Sail from lighthouse to lighthouse and keep a chain of perfect crossings. The world wraps after 4,096 cells on each axis. Every 64-cell square has 16 lights, spaced 16 cells apart. The voyage works offline, including the score, destination, next direction, and the last three ports.

- Use `w`, `a`, `s`, `d` to sail north, west, south or east one cell.
- Start at (4, 8). Go east four times to deliver your first light. It earns 125 points. Your next light is at (24, 8).
- Earn 100 points per destination. Match the shortest route to earn an extra 25 points per consecutive perfect trip, up to 100 extra. Every eighth delivery adds another 100. Every fifth destination opens a longer crossing.
- Use `sail 72 72` to travel to another crew. Coordinates range
  from 0 to 4095. Travel keeps points and deliveries, clears the
  chain, and starts a fresh leg of at least 16 cells, so sailing
  beside a light cannot farm short crossings.
- Use `reset` for a new voyage.
- `go` sails one step on the shortest course, but only as a capped
  hint: at most four aid steps per leg, and any aid step forfeits
  that leg's chain bonus (the delivery still pays its base 100).
  The aid count is saved in the checkpoint, so reloading cannot
  refill it; a fifth `go` is a loud `ERROR` and moves nothing.

Each browser, Plaza and terminal instance runs the same pure Roc rules. `records` includes your position, heading (north is zero, then clockwise), sector, destination, route statistics, and the lighthouse index in row order (16 when at sea). Your personal course is independent of the cooperative lights visible in the [shared world](https://id-launchpad.developing-today.workers.dev/try/reach/#free).

The `AR1` checkpoint contains only the current leg, counters, three port IDs and the leg's `go` aid count. It is bounded to 128 bytes and never includes remote identities or network traffic. Older AR1 saves without the aid field still load (aid count zero). Personal scores are for play, with no proof of authorship. The counters saturate at one billion deliveries or steps per leg and 300 billion points.

Run `roc test apps/aurora-reach/core/main.roc` from `pkgs/id` on Fleet. After `bash apps/aurora-reach/web/build.sh`, run `node apps/aurora-reach/test-web.mjs` for generated routes, cross-instance restores, malformed inputs and seam crossings.

## Manifest and platforms

`app.toml` declares `id = "aurora-reach"`, `name = "Aurora Reach"`, `version = "0.3.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "adventure"]`, `[program] kind = "roc-world"` (`source = "program/"`), and web adapter route `/aurora-reach` (`mode = "adapter"`).

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface and input:** `default_surface = "semantic"`, `line_mode = true`
- **Web bundle:** `web/aurora-reach-web.wasm`
- **Purity and permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:23` sets `program.wants = |_m| "{}"` and `core/App.roc:236-237` defines `wants = |_model| "{}"`)

## Build and test

From `pkgs/id`, inside `nix develop` on Fleet (`36` `expect` checks across `core/App.roc` [18],
`core/Rescue.roc` [7], and `core/Surf.roc` [11]):

```sh
roc test apps/aurora-reach/core/main.roc
bash apps/aurora-reach/program/build.sh
bash apps/aurora-reach/web/build.sh
bash apps/aurora-reach/stdio/build.sh
node apps/aurora-reach/test-web.mjs
node apps/aurora-reach/test-rescue.mjs
```

## Free Sail controls

Word and arrow aliases canonicalise to `w a s d` (`north`/`up`/`^`,
`east`/`right`/`>`, `south`/`down`/`v`, `west`/`left`/`<`).
Capitalised words, `[bracketed]` buttons and button labels such
as `Jump west`, `Upgrade fuel`, `Next lap` and `Free sail` all
drive the same commands; unknown words are rejected whole with
a loud `ERROR` line, change nothing, and never fire a
destructive command. `help` lists the commands in every mode
and also changes nothing. In Last Rescue a
single capital `W A S D` still jumps, while `West` steps. `go`
sails one step on the shortest wrapped course to the light,
capped at four aid steps per leg with the chain bonus forfeited
on an assisted leg, so it cannot solve a crossing for free.
Each view shows its GOAL, a DANGER or Note line, a grade, and a
button row whose labels are exact commands live in that state:
Free Sail
`Buttons: [w] [a] [s] [d] [go] [reset] [rescue] [help]`, Last
Rescue `Buttons: [w] [a] [s] [d] [.] [W] [A] [S] [D] [rescue]
[ocean]` (upgrade and end screens swap in their own rows), and
Wake Rush `Buttons: [dash] [restart] [ocean]` while playing.

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) (16 `plaza_*` exports + linear `memory`), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) (14 `web_*` exports + linear `memory`), and the [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol).
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `App.program` (`core/App.roc:21-25`); `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) exposes `App.stdio_program` (`core/App.roc:32-40`).
- **Capability declarations:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `core/App.roc:23` (`wants: |_m| "{}"`) and `core/App.roc:236-237` (`wants = |_model| "{}"`).
- **Build scripts & outputs:** `program/build.sh` (`program/aurora-reach.wasm`), `web/build.sh` (`web/aurora-reach-web.wasm`, checked via `wasm_size_budget aurora-reach aurora-reach-web.wasm`), and `stdio/build.sh` (`stdio/aurora-reach-stdio`) enforce a zero-argument interface and exit with status `2` on unexpected arguments.
