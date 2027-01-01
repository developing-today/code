# Quiet March

Two caravans race for one bridge with sealed plans, for two players at one screen — or solo against a CPU caravan. A road of seven cells runs between them, and cell `3` is the bridge.

**Goal:** first to 3 bridges wins. After 7 rounds the higher score wins, or the game is drawn.

Each round both caravans seal a plan of two destination cells and a bid from their purse, which starts at 10. Caravan A types its plan first, and the view hides it until caravan B has sealed theirs. Then both plans resolve at once:

- A caravan whose plan touches the bridge claims it. When both do, the higher bid wins it, and an equal bid leaves it empty — beat the rival bid, do not match it.
- Every bid is spent, won or lost, so the purse shrinks through the game.
- **Forage:** each distinct non-bridge cell in your plan that the rival did not also visit refunds 1 coin (never above your starting purse). So `3 3` is a pure bridge grab, while `2 3` hedges with forage, and `0 6 0` is a coin-saving bluff.
- Arcade points are 100 per bridge + 10 per forage + 5 per coin left, minus 25 per debt (see hints/retry below). A finished march is graded S–F: a win grades S–C on margin and purse left (debt caps it), a draw grades D, and a solo loss grades D or F.

## Controls

The view's state-aware button row lists exactly the commands accepted in the current state, each parsing verbatim — bracketed or not, in any case — through the same path as typed text. At a fresh march:

```
Buttons: safe | bold | bluff | all-in | cpu | versus | hint | help | retry
```

Mid-march the mode commands drop out; after a caravan A win the row is `next | retry | help`, after a loss or draw just `retry | help`. The view also carries explicit `GOAL:` / `DANGER:` / `SCORE:` lines. Anything not accepted — junk text, an off-road cell, a bid above the purse, `next` before it is earned — is a loud `ERROR:` and changes nothing.

- `safe` — bridge + forage cell, bid 1. `bold` — bid 3. `bluff` — `0 6 0`, saves coins. `all-in` (also `all in` / `allin`) — whole purse.
- A typed plan is three numbers, two cells from `0` to `6` and a bid, such as `2 3 4` (commas and a leading `plan`/`seal` also parse).
- `cpu` before the first plan makes caravan B a CPU rival (escalating bids with a seed jitter, so the exact bid is not computable from the view; match-point surges; save/bluff rounds while ahead); `versus` switches back to two players. Mode locks once the march starts.
- `hint` suggests a plan for the caravan to seal (it never reveals A's sealed plan), capped at 3 per march; each hint adds 1 debt. `help` toggles the rules in the view.
- `next` is earned only by caravan A winning the march: it starts the next level (max 9), where the CPU purse grows by 2 and its bids grow by 1 per level, and wins are tallied. `retry` after a loss or draw eases a level; retrying a march under way — or a won march, to farm a better grade — adds 1 debt instead. Debt cuts arcade points, caps the grade, and survives retry, `next`, and snapshot restore.
- Match point, the final round, and a nearly empty purse are called out on the `DANGER:` line.

Snapshots replay the sealed plans and control tokens (`QM1:`/`QM2:` record the mode the tape started in; `cpu`/`versus` switches ride the tape), so a half-sealed round, help/hint/debt state, and level progression all restore exactly; legacy snapshots still restore, and oversized forged tapes are rejected.

The game runs on `roc-world`, in the browser (`roc-web-wasm`) and in the terminal (`roc-stdio`, where `records` prints the state). Run the rules oracles and the browser check with:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/quiet-march/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/quiet-march/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/quiet-march/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/quiet-march/stdio/build.sh
node pkgs/id/apps/quiet-march/test-web.mjs
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/quiet-march/app.toml` (`id = "quiet-march"`, `name = "Quiet March"`, `version = "0.1.0"`, `primary_genre = "strategy"`, `genres = ["strategy", "tactics"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at `route = "/quiet-march"`)
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "screen"`, `line_mode = true`, `wasm_bundle = "web/quiet-march-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc:573` returns `wants = |_m| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (20 `expect` checks via `roc test pkgs/id/apps/quiet-march/game/main.roc`)

## Host ABI & Platform Contracts

Verified line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), and the living host specifications:

- **Core ABI hooks & wants:** [`game/Game.roc`](game/Game.roc) exports `Game.program` with `layout` (`game/Game.roc:560-561`), `records` (`game/Game.roc:563-564`), `wants = |_m| "{}"` (`game/Game.roc:572-573`) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), `snapshot` (`game/Game.roc:580-581`), and `restore` (`game/Game.roc:590-591`), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).
- **Host adapters & builds:** [`program/main.roc`](program/main.roc) (`L10`, [`roc-world` ABI](../../examples/roc-world/ABI.md), [`platform.roc`](../../examples/roc-world/platform.roc)) and [`web/main.roc`](web/main.roc) (`L10`, [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), [`platform.roc`](../../examples/roc-web-wasm/platform.roc), bundle `web/quiet-march-web.wasm`) bind `Game.program`; [`stdio/main.roc`](stdio/main.roc) (`L12`, [`roc-stdio` README](../../examples/roc-stdio/README.md), [`platform.roc`](../../examples/roc-stdio/platform.roc), Zig host [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) binds `Inspect.stdio(Game.program)` via `id-midway-kit`. `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`.
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/quiet-march"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) serve the same deterministic `screen` surface (`line_mode = true`).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T18:07:50Z` (`origin/main` `82fc60566434`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                           | Verified source / contract alignment                                                                                                                                                                                                                                      |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "quiet-march"`, `name = "Quiet March"`, `version = "0.1.0"`, `primary_genre = "strategy"`, `genres = ["strategy", "tactics"]`                                                                                   | Matches `records` `"app_id":"quiet-march"` in [`game/Game.roc`](game/Game.roc) (`L568`) and directory `pkgs/id/apps/quiet-march/`.                                                                                                                                        |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                           | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:76`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                 |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/quiet-march"`                                                                                                                                                                          | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh) (verified with [`test-web.mjs`](test-web.mjs)). |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "screen"`, `line_mode = true`, `wasm_bundle = "web/quiet-march-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L12`) binds `Inspect.stdio(Game.program)`; [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` contains 20 inline `expect` checks (`L619-814`).                      |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                 | `wants = \|_m\| "{}"` (`game/Game.roc:572-573`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                                                                  |
