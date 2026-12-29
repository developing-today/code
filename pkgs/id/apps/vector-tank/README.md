# Vector Tank

A first-person wireframe tank duel (#26066). You drive one tank against three enemies at first, more in later rounds,
in a walled arena 4000 units square, with up to eight square blocks laid out
by the seed.

## The view

The top panel is what your tank sees, 41 columns wide with the horizon on the
middle row. Every mark ahead within 45 degrees either side is projected with
integer arithmetic: block corners stand as posts of `|`, wall posts every 500
units as `:`, enemy tanks as their number and shells as `*`. Nearer marks are
taller and hide farther ones.

The radar below shows the whole arena from above in cells of 250 units: `#`
blocks, `1` to `6` enemies, `*` shells and `@` you.

Above the view, a `GOAL` line always states the round's job (destroy every
enemy within the round's 600 ticks; how many hits you can still take; the
S-F grade so far), and a status line warns `DANGER` when an enemy has line
of sight and range on you right now — or when one hit is left, or 60 or
fewer ticks remain — and points at the nearest enemy (ahead / left / right,
about how far, and whether `x` will fire or is still reloading). The header
shows score, grade points, falls, ticks left and shots hit/fired. The last
line of the view is a verbatim state-aware `Buttons:` row of bracketed
commands that do something right now, e.g.
`Buttons: [w] [s] [a] [d] [q] [e] [x] [.] [p] [?]` at the start,
`Buttons: [next] [?] [restart]` after a win and
`Buttons: [rematch] [?] [restart]` after a loss; tapping one sends exactly
that token, the same token the text box accepts. There is no `[x]` while
reloading, no drive button into a wall/block/tank, and no `[restart]`
until there is something to restart. Anything the game refuses — unknown
words, extra arguments at any arity, a bad `new` seed, malformed or
unknown host events, unknown mouse buttons, clicks outside the view,
acting while paused or after the round ends — changes nothing but adds a
loud `Notice: ERROR: ...` line saying why and what to do instead; a
blocked drive and firing while reloading still pass the tick, but say so,
and the notice stays up through host wait ticks. A shell that damages but
does not destroy an enemy says so too.

## A tick

Headings come in 32 steps; heading 0 points east and each step right turns
clockwise on the radar. Every action is one tick, in this order:

1. You act: turn a step, drive 50 units forward or back (if walls, blocks and
   tanks leave room), fire (eight ticks to reload, faster under rematch mercy) or wait.
2. Each enemy in turn. If you are within 2500 units and no block cuts the line
   between you, it attacks: it fires when within one step of aiming at you and
   loaded (14 ticks to reload in round 1, faster in later rounds, slower
   under rematch mercy), turns a step toward you, and on even ticks
   closes in while farther than 1200 units and nearly aimed. Otherwise it
   patrols: on ticks 8, 24, 40 and so on it turns to face you, and on other
   even ticks it drives forward, turning four steps right when blocked.
3. Shells, oldest first, fly 150 units in three hops of 50. A shell ends at a
   wall or block, or on the first tank other than its own that it comes
   within 90 units of. Shells last 16 ticks.
4. Reloads count down.

One shell destroys an enemy in round 1, for 100 points times the round; you can take three hits. Destroying all enemies wins the round — `next` continues into the next, harder one: fresh blocks, a repaired tank (max five hits), tougher enemy tanks (an extra hit per round, capped at five), a fourth tank from round 3, a fifth from round 5 and a sixth from round 7, and enemy reloads that keep speeding up (14 ticks in round 1 down to 5 from round 7), so escalation never goes flat. Losing — by hits or by the round's 600 ticks expiring, so camping behind a block is a loss, not a stall — is no dead end either: `rematch` re-deals the same round eased by mercy (enemy reloads 2 ticks slower per consecutive loss, your reload 1 tick faster, enemy tanks one hit weaker from the second rematch) at a 50-point score cost (floored at zero), at the hits the round started with, in a fresh arena seeded by when you fell. Tanks killed before you fell are rolled back with the score, so they cannot be farmed, and intentionally losing to buy easing cannot buy a top grade: every fall (a loss, or a `restart` abandoning a live or won round) costs 5 grade points and is never refunded by `restart` or `rematch` — only a fresh game (`new <seed>` or a new host seed) clears falls.

The grade is S-F from the current round: kills earned this round (50 points against the round's full kill value, so friendly-fire kills earn less), hits left (20), speed (20, only once every enemy is down, so dying fast earns nothing), accuracy (10), less 5 per fall. S needs 90+, then A 75+, B 60+, C 45+, D 30+, else F; a flawless fast round 1 scores 100 and dying with no kills or hits scores 0, so every band is reachable in round 1.

## Commands

- `w` (or `f`, `fwd`, `forward`, `up`), `s` (or `b`, `back`, `down`): drive.
- `a` (or `l`, `left`), `d` (or `r`, `right`): turn a step. `q`/`e` (or `snap-left`/`snap-right`): snap-turn 45 degrees in one tick (a plain turn is 1/32 per 200 ms tick, so a full turn otherwise takes 6.4 s).
- `next` (or `c`, `continue`, `again`): after a win, start the harder next round; after a loss, rematch this round.
- `rematch` (or `retry`): after a loss, replay this round eased by mercy at a 50-point score cost in a fresh arena.
- `x` (or `fire`, `shoot`, `space`, or a literal space): fire.
- `p` (or `P`, `pause`): pause or resume the duel clock; `resume`/`unpause` only resume.
- `help` (or `h`, `?`): toggle controls help without advancing a tick.
- `.` (or `wait`, `hold`): let a tick pass. The host clock does this every 200 ms.
- `restart` (or `reset`): start the same seed again from round 1 at score 0, keeping the falls grade penalty (abandoning a live or won round adds a fall). `new <seed>` (seed 0 to 999999): a fresh game, falls cleared.

On the view, a click on the left third turns left and on the right third
turns right; in the middle a click above the horizon drives forward, below it
backs up and on it fires. A secondary click fires.

## Records and snapshots

`records` reports your tank and every enemy (`[id, x, y, heading, hits,
reload, attacking]`), every shell, the blocks, score, phase, grade and
grade points, falls, mercy, shots/hits, ticks left, the view and the
radar, with an `app_result` score. A snapshot holds the seed and the actions
so far (digit `6` is `next` after a win and `rematch` after a loss, digit
`9` is a `restart` fall, as they were logged); restoring replays them —
rejecting any digit not reachable in that phase, such as a `6` smuggled
into a live round — and checks the tick and score, so grade/falls/mercy
cannot be forged separately and an edited snapshot restores a fresh game
instead. The snapshot format is unchanged and legacy snapshots replay into
the grade/falls/mercy fields exactly: notices set by a tick (blocked,
reloading, hit, round won/lost/expired) are reproduced by the replay, while
a notice for rejected input is transient and is not saved.

## Platforms & Manifest

Declared in `app.toml` (`id = "vector-tank"`, `name = "Vector Tank"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/vector-tank"`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/vector-tank-web.wasm"`
- **Purity & permissions**: `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` subscribes to `time.tick:200` while the round is live and unpaused and emits `{}` otherwise, so the clock never advances a paused or finished duel)
- **Build scripts & tests**: `program/build.sh`, `web/build.sh`, `stdio/build.sh`, and 37 `expect` checks in `game/Game.roc`

## Tests

`roc test game/main.roc` checks the layouts, aiming helpers, the view, three
bot wins and a loss, snapshots and input, plus the GOAL/DANGER/Buttons view,
loud rejected-input notices at any arity, grade bands S-F, the 600-tick
expiry loss, escalation past round 4, mercy easing, restart falls, forged
and legacy snapshots, and win→`next` / lose→`rematch` played to completion
(including a bot loss rematching through snapshot replay).
`test-web.mjs` runs the web build against an independent model, renderer and bot.

Run from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/vector-tank/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/vector-tank/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/vector-tank/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/vector-tank/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/vector-tank/test-web.mjs
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: conforms to the
  [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md); `game/Game.roc:950`
  subscribes to `time.tick:200` while `m.phase == "play" and !m.paused` and
  emits `{}` otherwise, matching `purity = "impure"` and
  `permissions = ["time.tick"]` in `app.toml`.
