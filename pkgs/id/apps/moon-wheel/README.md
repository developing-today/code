# Moon Wheel

Finish six spins above six play chips. Use A and D to cycle bets. W and S change the numbers within a dozen, straight, split or street. Z cycles the stake from 1 to 3 chips (capped by your stack), and X spins for the stake shown. You can repeat the same bet. Busting to zero ends the run early.

The view declares bracket button rows — `[a] Bet-  [d] Bet+  [w] Pick+  [s] Pick-  [z] Stake  [x] Spin  [help] Help`, plus one button per bet type (`[red]` … `[street]`) and `[stake1]`/`[stake2]`/`[stake3]` — and every token in brackets is a command you can also type. Text aliases work too: `left`/`right`, `up`/`down`, `stake`, `spin`, bet names such as `black` or `straight`, and `help` (or `?`). Rejected input — an unknown word, W/S on a bet with no numbers to pick, a stake above your stack — shows a notice instead of failing silently, and never spends chips.

The view always shows the goal and a hint: how much net you still need, whether the final spin can reach the goal at the current stake, and a DANGER warning when you are all-in or the current bet cannot reach the goal even on a hit.

| Bet          | Coverage                            | Net gain on a hit |
| ------------ | ----------------------------------- | ----------------- |
| Red or Black | 18 pockets of one colour            | 1                 |
| Odd or Even  | 18 nonzero numbers                  | 1                 |
| Low or High  | 1–18 or 19–36                       | 1                 |
| Dozen        | 1–12, 13–24 or 25–36                | 2                 |
| Straight     | A single number from 0 to 36        | 35                |
| Split        | Vertical neighbours such as 1 and 4 | 17                |
| Street       | One row such as 1–3                 | 11                |

The wheel has 37 pockets. Only a straight on zero wins on green. Horizontal splits, corners and simultaneous bets are outside this edition.

When a run ends — won, drawn at exactly the goal, lost, or bust — `next` (aliases `rematch`, `again`, `continue`) starts a rematch on a fresh wheel sequence with the goal raised by one chip per level: level 1 finishes above 6, level 2 above 7, and so on up to level 9. `reset` (aliases `restart`, `replay`) replays the same seed at the same level.

Seed zero route `dxxxaxxax` selects Black three times, Red twice and Street 1–3 once. It ends with 22 chips. On the same seed, `zzxx` (Red at stake 3) busts in two spins and `dxxxxxx` (Black at stake 1) draws at 6.

All chips are fictional, local to the run and have no monetary value. There are no purchases or external services. The seeded sequence is reproducible. Snapshots from before levels existed still restore; newer states append a short level/notice suffix to the same snapshot core.

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) and verified against `game/Game.roc`, the platform adapters, [`roc-world` ABI](../../examples/roc-world/ABI.md), [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), [`roc-stdio` README](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md):

- **Identity & genres:** `id = "moon-wheel"`, `name = "Moon Wheel"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/moon-wheel"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/moon-wheel-web.wasm"`
- **Core ABI hooks & purity:** `purity = "pure"`, `permissions = []`; `game/Game.roc` exports `layout` (`game/Game.roc:269-270`), `wants = |_m| "{}"` (`game/Game.roc:272-273`), `records` (`game/Game.roc:282-283`), `snapshot` (`game/Game.roc:324-325`), and `restore` (`game/Game.roc:333-334`), with 45 inline `expect` checks.
- **Adapter bindings & build scripts:** `program/main.roc:10` ([`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)) and `web/main.roc:10` ([`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)) export `Game.program`; `stdio/main.roc:19` ([`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), Zig host [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) exports `Inspect.stdio(Game.program)` via `id-midway-kit`. All three `build.sh` scripts delegate to `scripts/build-midway.sh` and reject arguments with exit `2`.

## Build and test

From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/moon-wheel/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/moon-wheel/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/moon-wheel/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/moon-wheel/stdio/build.sh
```

- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_m| "{}"` and 45 inline `expect` tests in `game/Game.roc`)

### Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/moon-wheel/app.toml`, `game/Game.roc` (462 lines, 45 inline `expect` checks at `L368-462`), and platform build scripts (`base_sha` `38c583add2be8e7aa3b288a56cf6fa34f157e4fe`, 0 code-level drift):

| Manifest field (`app.toml`)                 | Declared value                                                                                            | Verified source / artifact                                                                                  |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `[app] id`                                  | `"moon-wheel"`                                                                                            | `game/Game.roc:288` (`"app_id":"moon-wheel"` in `records`)                                                  |
| `[app] name` / `version`                    | `"Moon Wheel"` / `"0.1.0"`                                                                                | `README.md` title & manifest metadata                                                                       |
| `[app] primary_genre` / `genres`            | `"puzzle"` / `["puzzle", "logic"]`                                                                        | Six-spin single-zero roulette puzzle                                                                        |
| `[program] kind` / `source`                 | `"roc-world"` / `"program/"`                                                                              | `program/main.roc:10` (`Game.program`, `game/Game.roc:36`) & `program/build.sh` (`scripts/build-midway.sh`) |
| `[interfaces.web] mode` / `route`           | `"adapter"` / `"/moon-wheel"`                                                                             | `web/main.roc:10` (`Game.program`) & `web/build.sh`                                                         |
| `[platforms] supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `program/main.roc`, `web/main.roc`, `stdio/main.roc:19` (`Inspect.stdio(Game.program)`)                     |
| `[platforms] default_surface` / `line_mode` | `"text"` / `true`                                                                                         | `game/Game.roc:269-270` (`layout`) & `stdio/build.sh`                                                       |
| `[platforms] wasm_bundle`                   | `"web/moon-wheel-web.wasm"`                                                                               | `web/build.sh` (`scripts/build-midway.sh`)                                                                  |
| `[platforms] purity` / `permissions`        | `"pure"` / `[]`                                                                                           | `game/Game.roc:272-273` (`wants = \|_m\| "{}"`)                                                             |
