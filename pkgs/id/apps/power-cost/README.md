# Power Cost

[Open Power Cost](https://id-launchpad.developing-today.workers.dev/try/#power-cost) or enter `power 1500 4 30 16.5`. An appliance averaging 1,500 watts for four hours a day uses 6 kWh per day. Over 30 days that is 180 kWh, costing $29.70 at 16.5 cents per kWh.

Enter average watts while running (0.1–99999.9), decimal hours per day (0–24, up to two decimal places), whole days (1–366) and cents per kWh (0–999.999). Enter 1.5 hours for 90 minutes. The app rounds displayed energy to thousandths of a kWh and costs to cents after multiplying the full unrounded energy by a flat rate. Fixed charges and taxes are separate.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Platforms and build

`app.toml` (`id = "power-cost"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web route `/power-cost`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/power-cost-web.wasm"`. In `core/App.roc`, `wants = |_model| "{}"` (no runtime capability subscriptions or requests) and defines 37 `expect` checks.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Challenge mode

Type `play` for the 8-job arcade challenge: exact electricity cost in cents for eight escalating loads (watts, hours, days and cents per kWh given). Answer exactly with
`answer <n>` (or a bare number, or set a pick with `+`/`-` then `answer`);
too low falls short and too high overshoots. Three tries per job, three
lives per campaign, streak bonuses, and three staged `hint`s per job that
shave 15 points each off the award. `undo` takes back one move, `next`
restarts after a win or loss (final grade S/A/B/C), and `quit` returns to
the calculator, which is paused mid-job. The declared button row
(`[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]`) and Panel
actions drive the same commands as the text box and terminal. A running
campaign is carried in the snapshot as a trailing `game ...` record;
legacy calculator snapshots restore unchanged.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
