# Crank Castle

Rescue the chimes across the clocktower. Two local players guide Amber and Blue on a shared sliding floor. Catch both rings on every floor before the beat limit runs out.

| Clocksmith | Wind left | Brake | Wind right | Hook | Coil grapple |
| ---------- | --------- | ----- | ---------- | ---- | ------------ |
| Amber      | A         | S     | D          | X    | W            |
| Blue       | J         | K     | L          | M    | I            |

The first command starts the clock. Each beat lasts 1.2 seconds. On line hosts, send `tick` (or `time.tick`) to resolve one beat. Each player has one order slot; their latest command before the beat replaces their previous one. Single-letter orders accept uppercase or lowercase. All typed commands are canonicalised (case, surrounding spaces, and `[brackets]` are ignored, so button labels work typed verbatim); unknown commands and extra words are rejected with a notice and spend no beat. Amber also accepts `left`/`brake`/`right`/`hook`/`coil`, Blue accepts `bleft`/`bbrake`/`bright`/`bhook`/`bcoil`. The view always shows a `GOAL:` line, a `DANGER:` line within 5 beats of the limit, and state-aware `Buttons:` rows offering only live controls.

## Modes

| Mode      | Command                | Floors | Beat Limit | Par | Starting Coils | Modifiers                      |
| --------- | ---------------------- | ------ | ---------- | --- | -------------- | ------------------------------ |
| Classic   | `classic` / `mode 0`   | 5      | 45         | 24  | 3              | Steady gear (original puzzle)  |
| Clockwork | `clockwork` / `mode 1` | 6      | 52         | 30  | 2              | Escapement Drift (`->` / `<-`) |
| Master    | `master` / `mode 2`    | 7      | 56         | 36  | 1              | Drift + Heavy gears            |

Use `mode` to cycle to the next tower. A non-zero seed rotates every ring and sprocket by a per-floor shift (seed 0 is the legacy layout above). After a win, `next` climbs Classic -> Clockwork -> Master, then escalates Master levels 1-5 (beat limit -3 and par -2 per level, one fewer starting coil from level 2); after a timeout, `next` retries the same tower one level easier.

## Mechanics & Scoring

- **Shared sliding floor:** One turn slides 1 notch; two matching turns slide 2; opposing turns cancel, even at the end of the track (`0..4`).
- **Hooks (`X` / `M`):** Catch `o` directly overhead **after** the floor moves. A caught clocksmith hangs from the chain (`@` / `A` or `B`) and can still wind or brake for their partner.
- **Coil Grapple (`W` / `I`):** Spends 1 shared coil charge (max 3) to catch your ring within ±1 notch after the floor moves.
- **Escapement Drift (`->` / `<-`):** Pulls the floor 1 notch each beat unless either player holds **Brake (`S` / `K`)** or counter-winds.
- **Heavy Gears:** Require a double-wind (`A+J` or `D+L`) to move 1 notch; a single wind stalls.
- **Scoring & Ranks:**
  - `+100` per ring caught
  - Combo chain `+25 * combo` per catch (resets on miss)
  - **Sync Climb** (both unhooked smiths catch on the same beat): `+200` bonus and `+1` coil charge
  - **Brass Sprocket (`*`):** `+150` once per floor when ending a beat on `*`
  - **Par Bonus:** `(par - beats) * 30 + 200` on victory within par
  - **Clean Bonus:** `+250` on victory with zero misses
  - Grades: `S` (won, no misses, no hints, within par), `A` (within par+4), `B` (won), `C` (in progress), `D`/`E`/`F` (timed out with at least half / some / no rings), `-` (idle)
  - **Debt:** hints cost 50, undo rewinds cost 30, and abandoning a live run (retry/reset/mode switch mid-run) costs 100 and is recorded. Debt is subtracted from score (saturating at 0) and carries across retry/reset/mode/`next`, so it cannot be farmed away

## Utility Commands

- `hint` or `?` — Dynamic tactical advice; max 5 per run, 50 debt each (S grade needs none)
- `help` or `h` — Show command reference panel
- `legend` — Show board symbol legend panel
- `status` or `score` — Show detailed score, combo, bonus, debt, and undo/retry breakdown
- `undo` or `u` — Clears queued orders if present, otherwise rewinds the last completed beat; max 5 rewinds per run at 30 debt each, never refunds hints, and cannot rewrite a finished (won or timed-out) tower
- `retry` or `r` — Restart the current mode (increments retry counter; abandoning a live run costs 100 debt)
- `reset` — Restart keeping mode, seed, level, and solo setup (same abandon cost mid-run)
- `next` — After a win, climb/escalate; after a timeout, retry one level easier; otherwise explains itself

## Saves & Compatibility

Canonical saves use `CC2<mode>:<undos>:<retries>:<tape><a><b>[P]` for 2-player games and `CC3<mode>:<undos>:<retries>:1:<tape><a><b>[P]` for solo games (trailing `P` when paused; strictly validated, with malformed saves falling back to `init(0)`). New state rides in an additive `;<hints>,<debt>,<abandons>,<seed>,<level>` suffix present only when nonzero, so legacy saves restore and re-snapshot byte-identically; forged suffixes are range-checked and debt must cover the recorded hint/undo/abandon costs. Legacy `CC1` Classic saves are also accepted by `restore`.

## Platforms, Manifest & Build

Declared in `app.toml` (`id = "crank-castle"`, `name = "Crank Castle"`, `version = "0.1.0"`, `primary_genre = "platformer"`, `genres = ["platformer", "puzzle"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/crank-castle"`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/crank-castle-web.wasm`), and `roc-stdio` (`stdio/main.roc`).
- **Surface & capabilities:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]` (`wants` subscribes to `time.tick:1200` while active and returns `{}` when idle, paused, or over).

From the repository root (remote CI is the supported verification path):

```sh
# Run the 98 inline `expect` tests in game/Game.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/crank-castle/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/crank-castle/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/crank-castle/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/crank-castle/stdio/build.sh
```

## Solo Play

Classic seed-zero route (5 floors, 10 hooks, 22 beats, Rank S):

```
a.x.dl.m.
m.dl.x.
aj.x.dl.dl.m.
d.x.aj.j.m.
dl.m.aj.j.x.
```

Clockwork route (6 floors, 12 hooks, 30 beats, Rank S):

```
aj.x.dl.dl.m.
d.x.aj.aj.aj.am.
x.dl.dl.dm.
am.aj.aj.xj.
dl.xl.aj.m.
d.x.aj.aj.aj.aj.am.
```

Master route (7 floors, 14 hooks, 41 beats):

```
aj.x.dl.dl.m.
d.x.aj.aj.aj.aj.am.
x.dl.dl.dl.dm.
aj.aj.x.dl.dl.dl.m.
dl.dl.xl.aj.sm.
dl.x.aj.aj.aj.m.
aj.aj.xj.dl.d.m.
```

Solo play: `solo` (or `cpu`) toggles a cooperative CPU Blue who queues an order whenever Amber does — hook/coil when the floor lands under Blue's ring, otherwise wind toward the open ring. Amber also accepts `left`/`right`/`brake`/`hook`/`coil` and `<>v^`, and the view declares a button row. Solo saves use `CC3` (adds the solo flag); `CC2`/`CC1` saves still restore. The inline tests play a full button-label-only solo win and a tick-to-timeout loss to completion.

Lane SF: `next` climbs to the harder tower after a win (retries after timeout, solo preserved), DANGER warning at 5 beats left.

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
  (`Inspect.stdio(Game.program)` via `id-midway-kit`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & Wants (`WANTS_PROTOCOL.md`)**: `game/Game.roc` exports the
  8-field `program` record (`init`, `update`, `view`, `layout`, `records`,
  `wants`, `snapshot`, `restore`) at line 73; `wants` (lines 947–953) emits
  `{"v":1,"subscribe":["time.tick:1200"],"requests":[]}` while a run is
  active and `"{}"` when idle, over, or paused, matching `purity = "impure"`
  and `permissions = ["time.tick"]` in `app.toml` per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (verified by 98 inline `expect` tests in `game/Game.roc`, including `wants`
  assertions at lines 1389, 1405, 1522, and 1566–1567).
