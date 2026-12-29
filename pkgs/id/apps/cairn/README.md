# Cairn

A game about height and control on a four-by-four ridge. Solo by default: you play X and the CPU plays O. Toggle `[cpu]` before the first build for two-player hotseat sharing the cursor; the toggle locks once stones are down, so it cannot be used to dodge a CPU move mid-match. X starts, and each side builds six times (12 builds total).

**GOAL:** outscore the other side after 12 builds. You score the height of every pile you control, plus two points for the tallest total in each row and column (tied lines pay neither player; markers on the right and bottom show who holds each line). The view breaks the SCORE into stones, line points and debt, shows GRADE pace during play, and the result carries an arcade grade (S/A/B/C for a win by margin, D/F for a solo loss), lowered by hints, undos and resets spent.

- **WASD** (or `up`/`down`/`left`/`right`, or a coordinate like `b3`) moves the shared cursor one square.
- **X** (`build`/`place`/`enter`/`space`) adds one stone to empty land or your own pile. To capture an opponent's pile, use **X** with a friendly orthogonal neighbour at least as high as the target; diagonals do not count. The new stone gives you the entire stack.
- **Z** (`double`) adds two stones at once. Each side can do this once, on an empty square or their own single stone. Doubles cannot capture.
- **Hint** (`h`) parks the cursor on the best immediate build and says whether to build or double — but it is paid: one point of debt per hint, at most two per side per match, charged before the answer is shown and never refunded by undo or a mid-match reset.
- **Undo** takes back the last turn (a full round against the CPU), at most three times per match, and does not refund hints or reset debt.
- **Reset**/**Quit** (`q`) restarts the board preserving the setup (CPU/hotseat, level) but always on a fresh seed, so a revealed CPU line or a finished layout cannot be replayed verbatim. Mid-match it also keeps hint debt and undos spent and charges the side to move one point of scouting debt (at most three per side; the buttons disappear at the cap), so probing the CPU then resetting is never free. **Next** unlocks after a result on a fresh seed: a solo win (or any hotseat result) escalates the level (cap 5), a solo draw rematches at the same level, and a solo loss eases the level (floor 1) instead of punishing the loser. Level 1 CPU is greedy best-swing; from level 2 it subtracts your best reply, and from level 3 it also prizes summits and captures. The seed (normalised mod 1000, not shown in the view) sets the starting cursor and rotates CPU/hint tie-breaking, so seeds genuinely play differently.
- A **DANGER** line warns when the opponent can capture one of your piles or raise a permanent summit next turn, or when you trail in the last builds. Every command, accepted or rejected, leaves a notice — unknown words and extra words (loud `ERROR:` notices; `reset junk`/`quit junk` do not wipe anything), edge moves, unsupported captures, locked summits, spent doubles, early `next`, capped hints/undos and post-match builds are all answered, never silent.

Controls are declared in the view as a state-aware row whose labels are exact commands, e.g. at the start `Buttons: [s] [d] [x] [z] [hint] [cpu] [help]` and after a result `Buttons: [undo] [reset] [quit] [next] [help]` — only buttons that do something right now are shown. Buttons, the text box and a terminal all drive the same commands: input is case-insensitive, one pair of brackets is stripped (`[BUILD]` works), and aliases canonicalise before anything reaches the move tape or a snapshot, so spelling never changes the saved state. One command per event.

No solution tapes are published here: the seed is hidden, resets and rematches advance it, and scouting costs points, so a memorised line does not transfer between matches.

Snapshots replay at most 12 moves and preserve the shared cursor and all debt. Legacy C1 (hotseat) and C2 (CPU flag) snapshots restore exactly as before and re-save byte-identically whenever the newer state is at its defaults. C3 is additive only, appending level, hint counts, undos, notice and seed; C4 appends the two reset-debt digits and is used only when a scouting debt exists, so every C1/C2/C3 string keeps its old meaning. Restore replays the move tape and demands the canonical re-save match plus a notice plausible for the position, so illegal histories and forged fields (inflated hints/undos/resets, hint or reset debt for the CPU side, a final or hint notice the position cannot carry, out-of-range level/notice, a CPU match left waiting on O) are rejected with a notice instead of trusted.

## Platforms and build

`app.toml` declares app ID `cairn` (`name = "Cairn"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/cairn` (`mode = "adapter"`, `wasm_bundle = "web/cairn-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). `game/Game.roc:988` emits `wants = |_m| "{}"` and carries 51 inline `expect` checks, including solo win and loss played to completion (also button-label-only), button/alias/case/bracket input, invalid and extra-word input, hint/undo/reset/quit refund and scouting loops, seed handling, CPU escalation and loss easing, the DANGER warning, and forged-snapshot rejection.

From the repository root inside the `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cairn/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cairn/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cairn/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cairn/stdio/build.sh
```

Adapter bindings and build scripts:

- `program/main.roc` and `web/main.roc` expose `Game.program` against the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md); `stdio/main.roc` exposes `Inspect.stdio(Game.program)` via `id-midway-kit` binding `roc-stdio`.
- `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each reject unexpected arguments (`exit 2`) and delegate to `../../scripts/build-midway.sh`.

## Host ABI & Platform Contracts

- **Canonical specs:** [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), [`roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), [`roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig), and [`id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Platform bindings:**
  - `program/main.roc` binds `Game.program` (`game/Game.roc:31-41`) to [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc).
  - `web/main.roc` binds `Game.program` (`game/Game.roc:31-41`) to [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/cairn-web.wasm"`).
  - `stdio/main.roc` binds `Inspect.stdio(Game.program)` via `id-midway-kit` to [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig).
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`):**
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `app.toml:22-23` (`purity = "pure"`, `permissions = []`) matches `wants` (`game/Game.roc:987-988`, `wants = |_m| "{}"`), with zero runtime capability requests and 51 inline `expect` checks in `game/Game.roc`.

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `cairn` Roc Plaza strategy app (`pkgs/id/apps/cairn`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)
