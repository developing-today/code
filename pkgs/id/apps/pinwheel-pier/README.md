# Pinwheel Pier

Tilt a two-marble table under the lights of a seaside pier. Score 16 points before the third round drains or the pier closes in 64 beats.

- **A / D** add left or right momentum to both marbles. Momentum persists and bounces off the sides. **S** cancels sideways motion. At launch **S** serves both straight down.
- **X** pulses a pair of linked flippers for a single beat. Use it when either ball is on row 7 and moving down. Each catch scores two points. A pulse takes six beats to recharge (eight from beat 32), even if it misses; pressing flip while recharging spends that beat and says so.
- Pins score one point each. Arrows redirect the marble, spring pins (^) send it up and stars (*) score on the top rail. The two marbles travel independently and can overlap (8). Their headings are below the board.
- **Hint** (H) spends a beat and one point (floored at zero) to report how many beats each marble has before draining if never tilted or flipped.
- A missed catch costs one round and serves a new pair. If both drain together only one round is lost. Odd seeds add a second pair of springs.

This is a solo game. Commands queue three deep until the next beat (430 ms, quickening to 360 ms at beat 32 and 300 ms at beat 48); a full queue, an unknown command, `next` before a result, and game keys after a result all answer with a notice instead of silence. Dispatch is case-insensitive, so the declared `Buttons: [Left] [Right] [Brake] [Flip] [Hint] [Next] [Reset]` row, the text box, and a terminal (`A`/`D`/`S`/`X`/`H`, arrows, `<`/`>`, space) all mean the same thing. Any valid key starts play. On line hosts send **tick** manually. Send **reset** to reopen the same table; **next** after a result switches table. Reaching 16 on a draining beat still wins. Snapshots are P2 (queue length + queue + tape, `h` = paid hint; queued keys are cleared when a result lands); legacy P1 saves still restore.

For a seed-zero jackpot, serve straight and flip on beats 7 and 23. Each period in `s......x................x.` stands for a tick. This earns 16 points with all three rounds intact.

## Platforms and build

`app.toml` registers `id = "pinwheel-pier"` (`version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/pinwheel-pier"`) for `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/pinwheel-pier-web.wasm"`.

In `game/Game.roc`, `wants` returns `"{}"` while `m.phase != "in_progress"` or `(m.ticks == 0 and m.pending == "")`, and `{"v":1,"subscribe":["time.tick:<tempo>"],"requests":[]}` while active, where tempo is 430/360/300 ms by beat. `game/Game.roc` contains 39 inline `expect` tests.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Arcade pass 2 (lane WM tranche FI): the advertised `[<][Brake][>] [Flip]` buttons were dead (capitalised/word commands were case-sensitive and `<`/`>` unmapped) — dispatch is now case-insensitive with a verbatim `Buttons:` row; silent invalid/queue-full/cooldown/next-early/round-over inputs now notice; queued keys no longer survive a result and break snapshot restore; 16-on-a-drain wins; tempo and flip recharge escalate after halfway; paid tape-recorded hint added. Arcade pass (lane RJ): inputs queue three deep between beats (a tilt+flip is no longer dropped), arrows/brake/flip/enter/space aliases canonicalise to the tape keys, button row in view, drained-out notice corrected, and `next` after a result switches table. Snapshots are P2 (queue length + queue + tape); P1 saves still restore.
