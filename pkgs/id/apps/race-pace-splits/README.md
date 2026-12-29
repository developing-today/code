# Race Pace & Split Calculator

Enter `pace` followed by a finish time and a distance in kilometres to see the target pace and every cumulative kilometre split. For example, `pace 50:00 10` reports a 5:00/km target pace and lists all 10 kilometre splits (5:00, 10:00, …, 50:00), summing exactly to 50:00. Enter `predict` followed by a finish time and two distances for an even-pace prediction between race distances: `predict 50:00 10 20` predicts 1:40:00 for 20 km at the same 5:00/km pace.

Finish times are `minutes:seconds` (`50:00`) or `hours:minutes:seconds` (`1:30:00`); distances are whole kilometres from 1 to 200. When a finish time does not divide evenly across the distance, the first splits are one second longer, so the splits still sum exactly to the finish time. Single-line commands are bounded to 4000 UTF-8 bytes (`core/App.roc`), and invalid entries are a typed error in the panel that leave the previous result intact.

## Platforms and capabilities

Declared in `app.toml`:

- Route: `/race-pace-splits` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "semantic"`, `line_mode = true`
- Web WASM bundle: `web/race-pace-splits-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Hosts and checks

Use `example` to try it, `help` for usage, and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which restates the current calculation as a `pace <time> <km>` command in plain form (non-`pace ` snapshots fall back to `init(0)`).

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Pace Call challenge mode

Type `challenge` to start Pace Call, an arcade pace-guessing game that leaves the calculator (and any current calculation) untouched underneath. Each round asks for a pace — an even pace for a distance and target finish time, the pace needed for the rest of a race after a slow split, or the second-half pace of a negative split — and you answer with `answer <m:ss>` (for example `answer 5:00`), a bare `m:ss`, or plain seconds per kilometre. Answers within the round's tolerance (shown in the panel, tightening from ±5s to ±1s as rounds escalate to longer distances and faster paces) clear the round and score points, with bonuses for spare tries, streaks, and difficulty. You have 3 tries per round and 3 lives; exhausting a round's tries costs a life, and the panel warns `DANGER` on your last life or last try. `hint` narrows the pace to a 60s-wide range, then 20s-wide (two hints per round), offset from the pace so the range midpoint is never the answer, and costs 30 points from that round's award — or from your score if you lose the round — so it is never free, even at score 0. Clear 6 rounds to win and earn an S/A/B/C grade (thresholds scale with goal and difficulty); lose all 3 lives and the run ends. After a win, `next` starts a harder run (more rounds, longer distances, tighter tolerance, up to difficulty 5); after a loss, `next` retries the same difficulty with fresh rounds, `challenge` restarts at the first difficulty, `reset` restarts the run at the same difficulty with fresh rounds while keeping your calculation and workspace, and `quit` returns to the calculator. While a run is live or finished, calculator/workspace commands (`pace`, `predict`, `undo`, `example`, …) are refused with a notice, so the calculator cannot be used as an exact-answer oracle and nothing refunds tries, hints, or lives. The panel declares a verbatim, state-aware button row — `Buttons: [Hint] [Quit] [Help] [Reset]` in a run (dropping `[Hint]` once both hints are spent), `Buttons: [Next] [Challenge] [Quit] [Help] [Reset]` after it, `Buttons: [Challenge] [Example] [Help] [Reset]` in the calculator and workspace views — and every label dispatches case-insensitively, exactly as typed text does. Rounds are generated deterministically from the seed in the app state. Snapshots stay backward-compatible: with no run in progress the snapshot is exactly the legacy `pace <time> <km>` form, and a live or finished run only appends an additive `| challenge …` suffix that older snapshots simply lack; restored counters must be mutually reachable in a real run (goal fixed by difficulty, round/streak/score consistent with rounds cleared and lives lost) and carry a matching checksum over every counter and the phase, so hand-edited suffixes fall back to the plain calculator state.

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/race-pace-splits/core/main.roc  # 32 expect checks in core/App.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/race-pace-splits && bash program/build.sh'  # builds program/race-pace-splits.wasm
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/race-pace-splits && bash web/build.sh'      # builds web/race-pace-splits-web.wasm
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/race-pace-splits && bash stdio/build.sh'    # builds stdio/race-pace-splits-stdio
```

## Manifest metadata (`app.toml`)

- **App:** `id = "race-pace-splits"` (`name = "Race Pace & Split Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`)
- **Program & Web:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/race-pace-splits"`)
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & purity:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/race-pace-splits-web.wasm"`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`)

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (Wasm32 8-callback Plaza guest ABI v1: `plaza_*`, `plaza_abi_version() -> 1`, compiled to `program/race-pace-splits.wasm`), [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser Web Wasm ABI v1: `web_*`), and [roc-stdio/README.md](../../examples/roc-stdio/README.md) (stdio host adapter).
- **Capabilities (`wants`) protocol**: [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) — `wants` in [core/App.roc](core/App.roc) (`core/App.roc:91-92`, `wants = |_model| "{}"`) returns `"{}"` unconditionally, matching `purity = "pure"` and `permissions = []` in [app.toml](app.toml).
- **Platform bindings**:
  - [program/main.roc](program/main.roc) — binds `App.program` to [roc-world/platform.roc](../../examples/roc-world/platform.roc).
  - [web/main.roc](web/main.roc) — binds `App.program` to [roc-web-wasm/platform.roc](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/race-pace-splits-web.wasm"`).
  - [stdio/main.roc](stdio/main.roc) — binds `App.stdio_program` to [roc-stdio/platform.roc](../../examples/roc-stdio/platform.roc).
- **Manifest parity ([app.toml](app.toml))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `race-pace-splits` Roc Plaza calculator app (`pkgs/id/apps/race-pace-splits`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)
