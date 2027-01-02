# Power Cost

[Open Power Cost](https://id-launchpad.developing-today.workers.dev/try/#power-cost) or enter `power 1500 4 30 16.5`. An appliance averaging 1,500 watts for four hours a day uses 6 kWh per day. Over 30 days that is 180 kWh, costing $29.70 at 16.5 cents per kWh.

Enter average watts while running (0.1–99999.9), decimal hours per day (0–24, up to two decimal places), whole days (1–366) and cents per kWh (0–999.999). Enter 1.5 hours for 90 minutes. The app rounds displayed energy to thousandths of a kWh and costs to cents after multiplying the full unrounded energy by a flat rate. Fixed charges and taxes are separate.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Platforms and build

`app.toml` (`id = "power-cost"`, `name = "Power Cost"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/power-cost"`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/power-cost-web.wasm"`. In `core/App.roc:87-88`, `wants = |_model| "{}"` (no runtime capability subscriptions or requests) and defines 50 inline `expect` checks (`core/App.roc:1201-1594`).

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/power-cost/core/main.roc  # 50 inline expect checks in core/App.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/power-cost && bash program/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/power-cost && bash web/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/power-cost && bash stdio/build.sh'
```

## Challenge mode

Type `challenge` (or `play`) for the 8-job arcade challenge: the exact
electricity cost in cents for eight escalating loads (watts, hours, days
and cents per kWh given), with no underpay and no overpay. Answer with
`answer <n>` (or a bare number), or dial a pick with `+`, `+10`, `+100`,
`-`, `-10`, `-100` and commit it with `answer` - the dial alone can land
every exact answer. A miss says too low or too high (with a proximity
band), burns one of three tries per job, and costs points; three misses
burn one of three lives, and losing all three ends the campaign.
Clearing a job pays more on later jobs, with bonuses for tries to spare
and for streaks. Three staged `hint`s per job shave points off that
job's award, and both hint and miss costs rise on later jobs. `undo`
takes back only the last pick change - answers and hints are final, so
they cannot be farmed - and `score` shows the current standing. The
final grade runs S/A/B/C/D/E/F on points earned that set, with a loss
capped at D. `next` after a win banks the score into a harder set whose
loads keep changing (they never repeat an earlier set), `next` after a
loss retries the same set from the banked score, `challenge` restarts
from zero only after a win or loss, and `quit` forfeits the campaign.
The seed varies the loads, so memorised answers do not carry across
seeds. The calculator, workspace and worked `example` are paused
mid-job, and a refused command (`ERROR: ...`) changes nothing; using
the calculator after a win or loss clears the campaign.

The view declares a state-aware `Buttons:` row whose tokens are the
exact commands accepted in that state - for example
`Buttons: challenge | example | presets | history | help` while idle,
`Buttons: + | +10 | +100 | - | -10 | -100 | answer | hint | score | quit`
mid-job (with `undo` added only while a pick change can be taken back),
and `Buttons: next | challenge | score | quit | example | help` after a
win or loss. The Panel actions send those same commands, as do the text
box and the terminal. A running campaign is carried in the snapshot as
a trailing `game ...` record (with an additive seed word for nonzero
seeds); legacy calculator snapshots and older game records restore
unchanged, and forged game records - impossible scores, lives or
status - are rejected.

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
  (`App.stdio_program`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & wants (`core/App.roc:87-88`)**: `app.toml` declares `purity = "pure"` and `permissions = []`, matching `wants = |_model| "{}"` under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), platform entrypoints, and build scripts:

| Manifest Field                              | Declared Value                                     | Source / Build Verification                                                                                    | Status  |
| :------------------------------------------ | :------------------------------------------------- | :------------------------------------------------------------------------------------------------------------- | :------ |
| `[app].id` / `name` / `version`             | `"power-cost"` / `"Power Cost"` / `"0.1.0"`        | Matches `app_id = "power-cost"` (`core/App.roc:83`) and README title                                           | Aligned |
| `[app].primary_genre` / `genres`            | `"calculator"` / `["calculator", "everyday-tool"]` | Matches appliance energy/cost calculator in `core/App.roc`                                                     | Aligned |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                       | `program/main.roc:2,17` binds `roc-world` platform to `App.program` (`core/App.roc:22`)                        | Aligned |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/power-cost"`        | Matches web adapter mount and `web/main.roc:2,10` (`App.program`)                                              | Aligned |
| `[platforms].supported`                     | 8 platforms (`roc-world` .. `roc-ssh`)             | `program/`, `web/`, and `stdio/` (`stdio/main.roc:10` -> `App.stdio_program` at `core/App.roc:29`) all present | Aligned |
| `[platforms].default_surface` / `line_mode` | `"semantic"` / `true`                              | `layout` (`core/App.roc:97`) renders semantic UI; line commands accepted across all hosts                      | Aligned |
| `[platforms].wasm_bundle`                   | `"web/power-cost-web.wasm"`                        | Matches `--output=power-cost-web.wasm` in `web/build.sh:17`                                                    | Aligned |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                    | Matches `wants = \|_model\| "{}"` (`core/App.roc:87-88`); 50 inline `expect` checks                            | Aligned |
