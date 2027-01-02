# Mirror Vault

A deterministic laser-mirror spatial deduction puzzle written in pure Roc, featuring eight progressive optical vault chambers, cycle-safe ray-casting, par/star efficiency scoring, persistent best-star history, canonical versioned snapshots, and simultaneous multi-attempt replay timelines via [`pkgs/id/packages/id-replay-overlay/`](../../packages/id-replay-overlay/package.roc).

## Multi-Host Fit

Pure, zero-I/O, escape-free line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`).
- Zero ANSI escape bytes (`0x1B`) are emitted by any view or `layout`, and all interactive views stay within 78 columns.

## Gameplay & Mechanics

- **8 Progressive Vault Chambers (`9 x 7` grid)**:
  1. **First Reflection** — Basic `/` mirror reflection around a blocker.
  2. **Minefield Corner** — Multi-mirror deflection around armed hazard mines (`!`).
  3. **Twin Vault** — Fixed half-silvered `/` beam splitter (`%`) energizing two Cyan receptors simultaneously.
  4. **Chromatic Shift** — Routing a Red beam through a Gold prism (`P`) to energize a Gold receptor.
  5. **Spectral Filter** — Splitting a Red beam so one branch hits a Red receptor while the other passes through a Cyan prism and Cyan color filter (`F`).
  6. **Crossfire Mines** — Backslash half-silvered splitter (`$`) routing Westbound Gold beams between twin mines.
  7. **Dual Emitters** — Crossing Red and Cyan beams cleanly in open space without detonating perimeter mines.
  8. **Grand Prism Vault** — Capstone chamber combining two splitters, two chromatic prisms, two color filters, three mines, and three distinct colored receptors (Red, Cyan, Gold).
- **Cycle-Safe Ray-Casting**: Worklist BFS ray tracer tracks visited `(x, y, dir, color)` states with a hard step cap (`512`) so mirrored optical loops terminate cleanly (`cycle_detected = true`) without hanging.
- **Step Budget & Par/Star Scoring**: Every cursor move, mirror placement, rotation, pickup, and laser fire consumes 1 step from the chamber's step budget. Clearing a chamber awards base + step-efficiency + mirror-efficiency points and 1–3 stars (3 stars when within `par_steps` and `par_mirrors`). Persistent `best_score` and per-chamber `best_stars` survive `reset` and chamber switches.
- **Seeded Determinism**: `init(seed)` and `seed <n>` normalize `seed mod 1_000_000` and apply solvability-preserving symmetry transforms (horizontal flip, vertical flip, 180-degree rotation) and chromatic palette shifts.

## Controls

```
Buttons: [up] [down] [left] [right] [/] [\] [rot] [take] [fire] [reset] [help]
```

| Command                                                             | Effect                                                            |
| ------------------------------------------------------------------- | ----------------------------------------------------------------- |
| `up` / `down` / `left` / `right` (`w`/`s`/`a`/`d`, `k`/`j`/`h`/`l`) | Move cursor by 1 cell (1 step)                                    |
| `slash` / `/` / `place /`                                           | Place `/` mirror at cursor (1 step)                               |
| `backslash` / `\` / `place \`                                       | Place `\` mirror at cursor (1 step)                               |
| `rotate` / `rot` / `flip`                                           | Flip placed mirror at cursor between `/` and `\` (1 step)         |
| `pickup` / `take` / `clear` / `rm`                                  | Reclaim placed mirror back to inventory (1 step)                  |
| `fire` / `shoot` / `test` / `space` / `enter`                       | Fire emitters, trace beams, evaluate mines & receptors (1 step)   |
| `next` / `n`                                                        | Advance to next chamber after unlocking current chamber           |
| `chamber <1-8>`                                                     | Jump directly to chamber 1–8                                      |
| `reset` / `retry` / `restart` / `r`                                 | Archive current attempt to replay overlay and retry chamber       |
| `seed <n>`                                                          | Load normalized seed `n mod 1_000_000`                            |
| `legend` / `trace` / `records` / `help` / `back`                    | Inspect glyph legend, replay overlay trace, JSON records, or help |

## Export & Save Schemas

- **`records` JSON**: Emits a single valid JSON object with `app_id: "mirror-vault"`, chamber/step/mirror/receptor/star telemetry, `replay_overlay` (`id.replay-overlay/v1` from `Overlay.encode_json`), and `app_result` (`app_id`, `result_kind: "score"`, `players`, `score`, `outcome`, `summary`).
- **Canonical Snapshot / Restore**: `snapshot` produces `MV1:<seed>:<count>:<tape>`. `restore` strictly validates the `MV1` prefix, canonical decimal integers, tape length, and every command by replaying from `init(seed)` and verifying every command logs itself legally. Tampered or malformed snapshots fall back cleanly to `init(0)`.

## Verification

```sh
roc test pkgs/id/apps/mirror-vault/game/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app mirror-vault
```

## Manifest Drift Audit (`app.toml`)

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, build scripts, and host ABI contracts at `origin/main` (`01a6afa194b9`):

| Manifest Field                              | Declared Value                                                                                            | Verified Source / Contract                                                                                                                                                                                                            |
| :------------------------------------------ | :-------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `[app].id` / `name` / `version`             | `mirror-vault` / `Mirror Vault` / `0.1.0`                                                                 | [`app.toml`](app.toml) (`primary_genre = "puzzle"`, `genres`: `puzzle`, `logic`, `optics`, `replay-overlay`)                                                                                                                          |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                  | [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`program/mirror-vault.wasm (via `build-midway.sh`)`), [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)                                           |
| `[interfaces.web].mode` / `route`           | `adapter` / `/mirror-vault`                                                                               | [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) (`web/mirror-vault-web.wasm`), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)                                                                             |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | 8 supported platforms; standalone CLI via [`stdio/main.roc`](stdio/main.roc) and [`stdio/build.sh`](stdio/build.sh) (`stdio/mirror-vault-stdio (via `build-midway.sh`)`), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                           | Matches [`app.toml`](app.toml) and `roc-world` / `roc-stdio` adapters                                                                                                                                                                 |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                             | `game/Game.roc:1479-1480` returns `wants =                                                                                                                                                                                            | _m  | "{}"` unconditionally (no host capability requests) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) |
| Inline `expect` coverage                    | `32` inline `expect` checks in `game/Game.roc:1683-1970`                                                  | Verified statically against [`game/main.roc`](game/main.roc); **0 code-level drift**                                                                                                                                                  |
