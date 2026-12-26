# Galley Rush

A deterministic two-cook hotseat game for the `id` world, browser WASM and
line-oriented host. Each round shows one kitchen ticket. Cook A and Cook B
lock a dish choice; the second lock resolves the single shared oven slot.
Matching the ticket scores a point. Any disagreement burns that one dish.
There is no timer, background tick, online seat assignment or hidden
information in this first slice.

## Play

Inputs are ASCII-trimmed before matching:

- Choose `0` (`soup`/`Soup`), `1` (`stew`/`Stew`), or `2` (`tart`/`Tart`) for the active cook.
- `tab`, `next`, or `p` swaps the active cook until one of them locks a dish; then the other cook chooses. A cook can lock only once per round.
- Explicit cook claims are accepted as `a 0`, `a 1`, `a 2`, `a soup`/`A soup`, `a stew`/`A stew`, `a tart`/`A tart`, and the matching `b`/`B` forms.
- On touch, a primary pointer release click (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":0..2,"y":2}`) selects Soup (`0`), Stew (`1`), or Tart (`2`) for the active cook. Press, drag, secondary clicks, and off-row taps are ignored.
- At widths below 48 layout columns (`layout(model, width, height)`), the compact view keeps the ticket and all three recipe targets on short, stable rows for phone screens.
- The eight-round ticket sequence (`(seed + round - 1) % 3`) is derived from `seed % 1000000`. Six or more matched tickets saves the service (`service_saved`); fewer yields `service_failed`.
- `r`, `R`, `reset`, or `RESET` restarts the shift with the same seed. Once `done` is true, all other gameplay inputs are ignored until reset.
- The `roc-stdio` wrapper (`stdio/main.roc`) opens with `READY galley-rush round=1/8 cook=A`, accepts `records` or `state` (returns `Game.program.records`), `quit` or `exit` (returns `BYE galley-rush <records>`), and empty lines (re-renders `view`).

## Records, Wants, and Snapshots

- **`wants`**: Returns `"{}"` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `round`, `score`, `burnt`, `points`, `best_streak`, `baked`, `active_cook` (`"A"` or `"B"`), `ticket` (`"Soup"`, `"Stew"`, or `"Tart"`), `done`, and `app_result` (`app_id: "galley-rush"`, `result_kind: "match"`, `players: ["Cook A", "Cook B"]`, `outcome` in `"in_progress" | "service_saved" | "service_failed"`, `summary`).
- **`snapshot` / `restore`**: Version-3 JSON save (`<= 384` UTF-8 bytes) containing `version` (`3`), `seed` (`0..=999999`), `round` (`1..=8`), `score`, `burnt`, `baked`, `claim_a`, `claim_b` (`9` when unlocked, `0..=2` when locked), `active` (`0` or `1`), `points`, `streak`, `best_streak`, and `solo` (`0` or `1`). `restore` also accepts legacy `version` `1` and `2` saves (defaulting `points`/`streak`/`best_streak` to `0` on `v1` and `solo` to `false` on `v1`/`v2`), validates all counter and pending-claim invariants, and falls back to `init(0)` on invalid or oversized saves.

## Platforms, Build, and Check

Declared in `app.toml`:

- **App ID / Route**: `id = "galley-rush"`, `name = "Galley Rush"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/galley-rush"`, `wasm_bundle = "web/galley-rush-web.wasm"`.
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` (`default_surface = "text"`, `line_mode = true`). Hotseat only in this slice; it does not claim paired network seats.
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`).

Build and test commands:

```sh
cd game && roc test main.roc   # 27 inline expect tests in game/Game.roc
cd ../program && ./build.sh
cd ../web && ./build.sh
cd ../stdio && ./build.sh
```

Build and test the compiled hosts on Fleet; no generated WebAssembly binaries
are committed.

Second pass (lane UB): `solo` toggles a CPU cook who locks with you
(reads ticket names early, rush clues can fool it); `next` after service
starts a new shift instead of replaying identical tickets; `hint`
names the dish for 25 pts; goal/DANGER line tracks the 6-of-8 target;
invalid text input explains the choices. Snapshot v3 carries solo;
v1/v2 saves restore as two-cook.
