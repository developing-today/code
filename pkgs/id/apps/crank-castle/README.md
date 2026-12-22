# Crank Castle

Rescue the chimes on the fifth floor. Two local players guide Amber and Blue on a shared sliding floor. Catch both rings on every floor within 45 beats. Your score is the number of rings caught, up to ten.

| Clocksmith | Wind left | Wind right | Hook |
| --- | --- | --- | --- |
| Amber | A | D | X |
| Blue | J | L | M |

The first command starts the clock. Each beat lasts 1.2 seconds. On line hosts, send a `tick` to resolve one beat. Each player has one order slot. Their latest command before the beat replaces their previous one. Queued orders appear by name and clear on the beat. A player who gives no order rests.

- One turn slides the floor one notch. Two turns in the same direction slide it two. Opposing turns cancel, even at the end of the track.
- Hooks catch **o** directly overhead **after** the floor moves. For example, open with **X** and **J** together to slide left and catch Amber's ring in one beat.
- A caught clocksmith hangs from the chain and can still wind the gear. Finish the other hook to climb. The next floor starts centered.

Use `reset` to restart. Both players share one input device, with no remote seat assignment. The fixed puzzle works at every seed. Saves include the pending order for each player and every completed beat, at most 140 bytes.

Seed-zero route, one floor per line. Each dot means one tick. Type adjacent letters before that beat.

```
a.x.dl.m.
m.dl.x.
aj.x.dl.dl.m.
d.x.aj.j.m.
dl.m.aj.j.x.
```
## Platforms & Capabilities

`app.toml` declares the runtime contract for `crank-castle` (web adapter route `/crank-castle`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/crank-castle-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` emits `{"v":1,"subscribe":["time.tick:1200"],"requests":[]}` while active, and `{}` when `idle(m)` or `over(m)` is true.

Build each target from `pkgs/id` using `bash apps/crank-castle/program/build.sh`, `bash apps/crank-castle/web/build.sh`, and `bash apps/crank-castle/stdio/build.sh`.
