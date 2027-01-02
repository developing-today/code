# CHIP-8 Bytecode VM

One Roc virtual machine runs three cartridge profiles. Base CHIP-8 uses 4 KiB of RAM and a 64×32 display. Super-CHIP adds 128×64 graphics and RPL flags. XO-CHIP has 64 KiB of RAM and two display planes. The [compatibility table](#compatibility-profiles-31680) lists exact limits, instruction behavior and save versions.

All three profiles share a hex font at `0x050..0x09F`, registers `V0..VF`, a 16-entry call stack and a debugger. An invalid opcode or stack fault halts execution with a diagnostic. The [cartridge library](#cartridge-library-31678) contains 76 approved CC0 images across the three profiles.

- Pure VM logic: `game/Game.roc` (`purity = "pure"`, `permissions = []`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (`web/chip8-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc`
- Line-mode gateway targets (`line_mode = true`, `default_surface = "screen"`): `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

The host supplies the 60 Hz clock. `{"kind":"Tick","count":N}` advances the delay and sound timers by up to 600 ticks. The `tick` line command or an omitted count advances them by one. Both timers stop at zero and neither command advances the program counter. `Step` executes up to 10,000 instructions independently of the timers.

`resume` enables host-paced `runframe` commands. Each frame runs at most 1,000 instructions and advances the timers once. `pause` and `stop` suppress automatic frames. The legacy `run` command requests a single 60-instruction burst and one timer tick. Outside a challenge, `reset` and `restart` return to the inserted image at `0x200` with the original seed and profile. `eject` clears the image.

## Manifest & Accessibility

`app.toml` declares app ID `chip8` (`name = "CHIP-8 VM"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/chip8` (`mode = "adapter"`, `wasm_bundle = "web/chip8-web.wasm"`), `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`[accessibility]` declares `input_modalities = ["keypad"]`, `timing_pressure = "blocking-wait"`, `colour_dependence = "none"`, and `text_alternatives = "full"`.

`game/Game.roc` emits the empty `wants` envelope `"{}"` (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)) and includes 31 inline `expect` checks.

## Hosts and Checks

Run these commands from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/chip8/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/chip8/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/chip8/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/chip8/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/chip8/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/chip8/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/chip8/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/chip8/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/chip8/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/apps/chip8/scripts/smoke_chip8_roms.py
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app chip8
```

- `program/build.sh` builds, optimizes (`wasm-opt -Os --all-features`), strips, and validates `program/chip8.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `web/build.sh` builds, optimizes, strips, validates, and checks `wasm_size_budget` on `web/chip8-web.wasm` (`--target=wasm32 --wasm-memory=8454144`).
- `stdio/build.sh` builds `stdio/chip8-stdio` (`ROC_STDIO_TARGET=x64musl` by default or `ROC_STDIO_TARGET=arm64musl` for native Linux ARM64); `stdio/main.roc` exposes line commands `help`/`?`, `records`/`regs`/`state`, `snapshot`, `restore <json>`, `quit`/`exit`, and VM input lines.
- `python3 scripts/smoke_chip8_roms.py` runs every manifest ROM and all three original fixtures through `stdio/chip8-stdio`. It checks the profile, digest, independent timer ticks, snapshot restoration, deterministic reset and ejection. The [VM benchmark workflow](../../../../.github/workflows/vm-bench.yml) runs these checks on x86_64 and ARM64. The default 120-step smoke window measures startup only.

### Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program`) targeting the Plaza Wasm32 ABI ([`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program`) targeting the Web Wasm ABI ([`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)) at route `/chip8` (`web/chip8-web.wasm`).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`{ init, update, view }` wrapping `Game.program`) targeting [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants protocol**: `game/Game.roc` function `wants` returns `"{}"`, matching `purity = "pure"` and `permissions = []` in `app.toml` ([`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).

## Arcade cartridges

The three built-in demos are separate from the archive. Choose `demo 1` (keypad digit), `demo 2` (counting digit) or `demo 3` (bouncing block). Use `key <0-f>` and `keyup <0-f>` to press and release a key. `next` cycles the demos. Records include `demo_name`, `arcade_score` (lit pixels × 10 + cycles), the goal and the button row `[Demo demo] [Next next] [Run run] [Step step] [Tick tick] [Reset reset]`.

## Cartridge Library (`#31678`)

Verified CC0-1.0 CHIP-8, Super-CHIP and XO-CHIP ROMs from `JohnEarnest/chip8Archive` (pinned at commit `761e3ffc63f43e6a849e80714122feff2afca208`, `programs.json` blob `ca0fd615fb7f8616e1b7fe1299dd3c97a0c2ba08`):

- `cartridges/inventory.json`: full 104-entry licensing & profile audit (`40` `ALLOW_BASE_CHIP8`, `17` `ALLOW_AFTER_31680_SCHIP`, `19` `ALLOW_AFTER_31680_XOCHIP`, `12` `HOLD_MISSING_LICENSE`, `0` `EXCLUDE_NC_OR_GPL`, `16` `EXCLUDE_TRADEMARK_CLONE`), retaining exact upstream ROM IDs, `gitBlobSha1`, and `tickrate`.
- `cartridges/roms/<id>.ch8`: 76 approved binaries (40 CHIP-8, 17 Super-CHIP and 19 XO-CHIP, 516,930 bytes total), verified by byte size, Git blob SHA-1, and SHA-256.
- `cartridges/manifest.json`: M1-compliant `id.cartridge-manifest/v1` entries with lowercase kebab-case `cartridgeId`/`deepLink` slugs and original short descriptions (no copied `chip-8-database` prose); the exact upstream `.ch8` filename is preserved in `upstreamUrl` (and mapped back to `inventory.json` via `extract_upstream_id()`). The 18 normalized slugs retain the upstream filename in `upstreamUrl`. For example, `RPS.ch8` becomes `chip8/rps`.
- `cartridges/THIRD_PARTY_NOTICES.md` and `pkgs/id-explorer/platforms/notices/chip8-archive.json`: M1 `id.license-notice/v1`-compliant notice fragment (validated by `pkgs/id/scripts/check_licenses.py --check`) plus per-ROM attribution table, verbatim `Readme.md` grant, and CC0-1.0 Universal legal code. Strictly no NC and no GPL/AGPL/LGPL content.

## Host-side cartridge overlays

`overlays/host-overlay.schema.json` defines the separate `id.chip8.host-overlay/v1` envelope for host-only controls, AutoHints, graph links, achievements, and save annotations. It does not extend `cartridges/manifest.json` or `id.cartridge-manifest/v1`. Each overlay entry names a manifest `cartridgeId`, matches its `profileId`, and binds both SHA-256 and Git blob SHA-1 to the actual `.ch8` bytes. `scripts/host_overlay.py` validates that binding and the host metadata shape. Achievement and hint predicates are declarative and limited to host-visible emulator state (frame count, PC, V registers, memory bytes, and sound state), so they do not require guest cooperation; runtime UI, predicate evaluation, and graph resolution belong to a consuming host.

The overlay stays outside the ROM archive. It cannot alter ROM bytes or relax the archive importer’s `--verify` checks.

The importer retains the `--fetch-base` spelling for compatibility. It fetches all three approved profiles from the pinned revision. The historical `ALLOW_AFTER_31680_*` verdicts are now eligible. The 12 held entries and 16 excluded entries remain outside the manifest. Generation and verification are offline.

```bash
python3 pkgs/id/apps/chip8/scripts/import_chip8_archive.py --fetch-base
python3 pkgs/id/apps/chip8/scripts/import_chip8_archive.py --generate
python3 pkgs/id/apps/chip8/scripts/import_chip8_archive.py --verify
python3 -m unittest pkgs/id/apps/chip8/scripts/test_import_chip8_archive.py -v
```

## Compatibility Profiles (`#31680`)

The single `game/Game.roc` VM executes three immutable, explicitly selected compatibility profiles with **no silent fallback** between profiles:

| Profile                 | RAM / Max ROM       | Display        |      Planes       | RPL Flags |  Snapshot  | Unknown/Foreign Opcodes             |
| :---------------------- | :------------------ | :------------- | :---------------: | :-------: | :--------: | :---------------------------------- |
| `chip8`                 | 4,096 B / 3,584 B   | 64×32          |         1         |     —     | `v_ver: 2` | Halts `invalid_opcode`              |
| `superchip` (SCHIP 1.1) | 4,096 B / 3,584 B   | 64×32 / 128×64 |         1         | `V0..V7`  | `v_ver: 3` | XO-CHIP-only halts `invalid_opcode` |
| `xochip`                | 65,536 B / 65,024 B | 64×32 / 128×64 | 2 (`#`, `+`, `@`) | `V0..V15` | `v_ver: 3` | Halts `invalid_opcode`              |

### Extended Opcodes & Quirk Matrix

- **SCHIP 1.1 (`superchip`)**: `00CN` (scroll down), `00FB`/`00FC` (scroll right/left 4 px in active grid), `00FD` (halt `error: "exit"`), `00FE`/`00FF` (lores/hires clear), `DXY0` (16×16 sprite, 32 B, binary `VF = 1` on any collision), `FX30` (8×10 big hex font at `0x0A0..0x13F`), `FX75`/`FX85` (RPL clamped to `V0..V7`).
- **XO-CHIP (`xochip`)**: all SCHIP opcodes plus `00DN` (scroll up), `5XY2`/`5XY3` (save/load `Vx..Vy` inclusive ascending or descending, bounds-checked against 65,536 B), `F000 NNNN` (16-bit `I`; all skip ops jump 4 bytes over `F000`), `FN01` (plane bitmask `0..3`), `F002` (16 B audio pattern, bounds-checked), `FX3A` (pitch register). Dual-plane `DXYN`/`DXY0` stores plane 0 bytes before plane 1 bytes when `planes == 3`.
- **Quirks**:
  - `BNNN`: `chip8` / `xochip` use `V0 + NNN`; `superchip` uses `Vx + NNN`.
  - `8XY6`/`8XYE`: `chip8` / `superchip` shift `Vx` in place; `xochip` shifts `Vy` into `Vx`.
  - `FX55`/`FX65`: `chip8` / `superchip` leave `I` unchanged; `xochip` increments `I` by `x + 1`.
  - `8XY1`/`8XY2`/`8XY3`: none clear `VF`.
  - `DXYN`/`DXY0`: `chip8` / `xochip` wrap modulo `(fb_w, fb_h)` (`chip8` treats `DXY0` as 0-row no-op); `superchip` clips pixels at screen edges.
- **Cross-profile save isolation**: `restore_into` / `chip8-stdio` / `adapters/chip8.mjs` / `chip8-console.mjs` refuse restoring a snapshot into a session locked to a different profile with `profile_mismatch` without mutating active state or prior saves.

### Original Clean Test Fixtures

`scripts/smoke_chip8_roms.py` checks three original hand-assembled fixtures through the native `chip8-stdio` host.

- `fixtures/base_smoke.ch8` (`chip8`): font load, draw, collision, register math, loop.
- `fixtures/schip_hires_smoke.ch8` (`superchip`): `00FF`, `FX30`, `DXY0`, `00CN`/`00FB`/`00FC`, `FX75`/`FX85`, `BNNN` `Vx` quirk, `00FD` exit.
- `fixtures/xochip_dualplane_smoke.ch8` (`xochip`): `00FF`, 4-byte skip over `F000`, `F000 1200`, `5XY2`/`5XY3`, `F002`, `FX3A`, dual-plane `DXYN`, `00DN`.

## Score-attack challenge

`challenge` starts a 6-round score-attack across the three cartridges. The VM checks targets after `step`, `run`, `runframe`, their JSON equivalents and `answer`. A 60-step `run` can overshoot a target window. Every step counts against the round budget.

| Round | Cartridge      | Target                                   | Budget | One way through                           |
| ----- | -------------- | ---------------------------------------- | ------ | ----------------------------------------- |
| 1     | keypad-digit   | `V0=10`, lit >= 14                       | 180    | `key a`, `run`                            |
| 2     | counting-digit | >= 100 steps, `V0=1`, lit >= 14          | 180    | `run` x2                                  |
| 3     | bouncing-block | >= 150 steps, `V0>=50`, lit >= 14        | 240    | `run` x3 (lands `V0=58`)                  |
| 4     | keypad-digit   | `V0=15`, lit >= 11                       | 120    | `key f`, `run`                            |
| 5     | counting-digit | >= 40 steps, lit >= 15                   | 90     | single-`step` 49 times (`run` overshoots) |
| 6     | bouncing-block | >= 300 steps, exactly `V0=54`, lit >= 14 | 420    | `run` x6                                  |

Clearing a round scores `(100*round + budget-left + streak*25) * run`, where streak counts consecutive clears before that round. You have 3 lives: a timeout (budget exceeded, or spent without meeting the target) or a VM halt costs a life and retries the round. At 30 or fewer steps left the records flag `challenge_danger` and the message reads `DANGER`. `hint` reveals the round's route for 25 points, once per round. `next` mid-challenge skips the round for a life; after the run is over, `next` banks your score into a harder run (2 lives, every budget shrunk by 30, scoring multiplied by the new run number). `quit` or `challenge off` exits the challenge, keeping the current VM state. `demo`, `load` and `reset` (text and JSON `LoadHex`/`Reset`) are blocked mid-challenge. Clearing at least 4 of 6 rounds wins, graded S (6), A (5) or B (4); running out of lives or finishing below 4 cleared is a `LOSE` (grade F).

Records carry `challenge_phase` (`idle`/`playing`/`over`), `challenge_round`, `challenge_score`, `challenge_lives`, `challenge_streak`, `challenge_cleared`, `challenge_run`, `challenge_used`, `challenge_budget`, `challenge_left`, `challenge_danger`, `challenge_hint_used`, `challenge_target`, `challenge_hint`, `challenge_msg`, `challenge_result` and `challenge_grade`, and the button row gains `[Challenge challenge] [Answer answer] [Hint hint] [Quit quit]`. Snapshots include `chal_*` keys only while a challenge is in progress or over, so idle snapshots stay byte-identical to the pre-challenge format and legacy snapshots restore idle.

## Fleet Schedule & CI Governance

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [ID Roc Game CI Workflow](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) covering Roc game builds and checks.
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) covering `pkgs/id` checks.
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
