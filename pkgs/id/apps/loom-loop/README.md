# Loom Loop

Loom Loop is a three-crossing puzzle over four strands. Each crossing names a
different pair of strands (`A/B`, `A/C`, `B/C`), so no pair crosses twice. The
authored solution is A/B over, A/C under, B/C over (`OUO`). The pure Roc game
package is shared by the ID world, browser WASM and line-oriented host.

## Controls

- `a` / `left` and `d` / `right` move the cursor across the three crossings.
- `flip` / `enter` / `space` cycles the selected crossing from open (`?`) to
  over (`O`) to under (`U`) and back to open (`?`).
- `tap:0`, `tap:1`, and `tap:2` cycle crossings 0, 1, and 2 directly. A primary
  pointer release click JSON event (`type: "pointer"`, `event: "release"`,
  `button: "primary"`, `is_click: true`, `y < 3`, `x < 28`) on one of the first
  three crossing rows does the same.
- `u` / `U` / `undo` / `UNDO` undoes one weave (history retains up to the last
  64 weaves); `r` / `R` / `reset` / `RESET` resets the level to `???`.

Text labels identify each strand pair and `OPEN`/`OVER`/`UNDER` state without
relying on color.

## Platform contract, state, and records

`app.toml` registers `loom-loop` (`primary_genre = "indie"`,
`genres = ["indie", "strategy"]`) on `/loom-loop` (`mode = "adapter"`) for
`roc-world`, `roc-web-wasm` (`wasm_bundle = "web/loom-loop-web.wasm"`),
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh` with `default_surface = "text"`, `line_mode = true`,
`purity = "pure"`, `permissions = []`, and `[accessibility]` declarations
(`input_modalities = ["keypad", "pointer"]`, `timing_pressure = "none"`,
`colour_dependence = "none"`, `text_alternatives = "full"`). `wants` returns
`"{}"`.

The versioned save from `snapshot` is `LL1:<three crossing marks>` using `?`,
`O`, or `U`. `restore` restores the crossings with `cursor = 0` and empty undo
history; invalid saves reset to the authored initial state (`init(0)`).

`records` emits JSON with `app_id`, `save_version` (`1`), `loom`, `solved`, and
`app_result` (`app_id: "loom-loop"`, `result_kind: "puzzle"`, `players: []`,
`outcome: "solved" | "in_progress"`, `summary`).

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/loom-loop/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/loom-loop/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/loom-loop/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/loom-loop/stdio/build.sh
```

The level's legal solution is the Roc golden sequence in `game/Game.roc` (which
includes 12 inline `expect` tests). The build scripts emit
`program/loom-loop.wasm`, `web/loom-loop-web.wasm`, and `stdio/loom-loop-stdio`.
