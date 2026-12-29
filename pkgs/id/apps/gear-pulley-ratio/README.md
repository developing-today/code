# Gear & Pulley Ratio

Work out the ratio, output speed and torque of a gear pair or a pair of belt pulleys, and the belt length. A 12-tooth gear driving a 36-tooth gear at 900 RPM gives a 3.00:1 reduction: the output turns at 300 RPM with about 3.00 times the torque, before friction losses. A 100 mm pulley driving a 300 mm pulley at 1500 RPM on 500 mm centres turns it at 500 RPM and needs about 1648.3 mm of belt.

Enter `gear 12 36 900` on the line-based host: the driving teeth, the driven teeth and the input RPM. Enter `pulley 100 300 1500 500` for pulleys: the driving and driven diameters in millimetres, the input RPM and, optionally, the centre distance in millimetres for the belt length. The `example`, `help` and `reset` commands work across hosts.

Arcade challenge: type `challenge` for seeded rounds that ask for the output RPM from gear teeth or pulley diameters and an input RPM, with an exact integer answer — seed 0 starts with a 180 mm pulley driving 240 mm at 600 RPM (450 RPM out). Every 4th round is reverse: the output speed is given and you find the input RPM. Answer with a plain number (`450`, `450 rpm` or `guess 450`). You have 3 tries/lives per round, with too-high/too-low feedback and a danger warning on the last try; a correct answer banks 100 points plus 10 per streak, 10 per unused try and 10 per round past the first (cap +50), and earns a grade (S/A/B/C, or F for a loss or skip). `hint` costs 25 points once per round and gives the formula and a range, and reaching the 300-point goal raises it by 300. `next` banks your score into a harder round (wider ratios, less round speeds); skipping a live round costs 25 points and resets the streak, while advancing after a win or loss is free. The calculator itself is locked while a round is live — it would give the answer away — and unlocks when the round ends; `undo` cannot take back a hint, guess or skip (that information is already revealed), but can undo a win, a start, or a `next`. `reset` clears the challenge and score but keeps the last calculator result; resetting mid-challenge (or typing `challenge` after a finished round) advances the seed so the next run deals fresh rounds and a revealed answer cannot be replayed, while `next` keeps the score and seed. All of `challenge`/`next`/`hint`/`undo`/`reset`/`help` are case-insensitive with aliases (`play`, `skip`, `clue`, `back`, `restart`). Every surface shows the Challenge Score line, a `GOAL: … DANGER: … Grade …` line (points still needed, what loses the round, grade at stake or earned), and a state-aware `Buttons:` row — for example `Buttons: [hint] [next] [undo] [help] [reset]` while a round is live, dropping `undo` once a hint or guess makes it refuse, and `Buttons: [challenge] [example] [help] [reset]` while idle — where every label is a verbatim typed command that works in that state. Challenge snapshots encode the full state including the undo stack and are validated against the seeded round, so forged rounds, streaks or scores are rejected; legacy snapshots that are just a `gear …` or `pulley …` command still restore as before.

Tooth counts run from 1 to 10000, diameters and centre distances from 0.1 to 9999.9 mm, and speeds from 0.01 to 999999.99 RPM. The centre distance must be more than half of the two diameters added together, or the pulleys would overlap. The belt length uses the open-belt formula 2C + π(D1 + D2)/2 + (D2 − D1)²/4C with π to ten digits, worked as one exact fraction and rounded once to 0.1 mm. Speeds round half up to 0.01 RPM and ratios to two decimals. It makes no network requests.

## Platforms and build

`app.toml` (`id = "gear-pulley-ratio"`, `name = "Gear & Pulley Ratio"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/gear-pulley-ratio`) declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/gear-pulley-ratio-web.wasm"` (`core/App.roc` returns `wants = |_model| "{}"` and includes 59 inline `expect` tests).

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/gear-pulley-ratio/core/main.roc  # 59 inline expect checks in core/App.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/gear-pulley-ratio && bash program/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/gear-pulley-ratio && bash web/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/gear-pulley-ratio && bash stdio/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/gear-pulley-ratio && node test-web.mjs'
```

## Host ABI & Platform Contract

`gear-pulley-ratio` targets all 8 `id` host platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `[interfaces.web]` `mode = "adapter"` on route `/gear-pulley-ratio` (`wasm_bundle = "web/gear-pulley-ratio-web.wasm"`).

- **`roc-world` host (`program/main.roc` -> `App.program`):** targets the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` browser host (`web/main.roc` -> `App.program`):** exports the WASM32 linear-memory ABI specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` line host (`stdio/main.roc` -> `App.stdio_program`):** binds to the newline-delimited stdin/stdout host in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **`wants` capability contract (`core/App.roc:32-33`):** returns `"{}"` (no host subscriptions or capability requests per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching `purity = "pure"` and `permissions = []` in `app.toml`.

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `gear-pulley-ratio` Roc Plaza calculator app (`pkgs/id/apps/gear-pulley-ratio`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)
