# Lantern Boxes

Connect nine festival posts to light four lanterns. **A** goes first. Each player claims one open edge per turn. Whoever completes a square earns its lantern, even if the rival strung all three other sides.

## Controls

- `a` and `d` cycle backward and forward through the open edges. The cursor wraps in reading order and skips claimed edges.
- `x` adds the selected string. In text mode, plus signs mark the posts, brackets mark the cursor, and letters inside the boxes show who owns the lanterns.
- `reset` starts again. All seeds have the same starting layout.
- Events with `pid == 0` are ignored, and once all twelve strings are placed only `reset` changes state.

Completing one or two boxes gives the same player another turn. After all twelve strings are up, the higher lantern count wins; two apiece is a draw. Both players share the controls without seat reservations or a clock.

At seed 0 play `xxxdxxxxxxxxx` one letter at a time. Leave the upper middle vertical string for last. **B** takes the two lower lanterns, then closes both upper squares at once to win 4 to 0.

## Platform contract, state, and records

`app.toml` registers `lantern-boxes` on `/lantern-boxes` (`mode = "adapter"`) for `roc-world`, `roc-web-wasm` (`wasm_bundle = "web/lantern-boxes-web.wasm"`), and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`. `wants` returns `"{}"`.

`snapshot` encodes version 1 saves as `L1<cursor><moves...>` (4 to 28 ASCII characters: two-digit zero-padded cursor `00`–`11` followed by up to twelve two-digit claimed edge indices in play order). `restore` replays the move sequence, checks cursor bounds and validity, requires exact round-trip equality with `snapshot`, and falls back to `init(0)` otherwise.

`records` emits JSON with `turns`, `a_score`, `b_score`, and `app_result` (`app_id: "lantern-boxes"`, `result_kind: "match"`, `players: ["A", "B"]`, `outcome: "in_progress" | "A" | "B" | "draw"`, `summary`).

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lantern-boxes/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-boxes/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-boxes/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-boxes/stdio/build.sh
```

`game/Game.roc` includes 11 inline `expect` tests; the three `build.sh` scripts delegate to `pkgs/id/scripts/build-midway.sh`.
