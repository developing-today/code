# Cartridge machine declarations

The path `platforms/fantasy-console/` remains stable for manifest and registry references. The public category is **cartridge machines**.

Cartridge machine and fixed-capability VM declarations in ID, started for
[IDEA-0491](https://github.com/developing-today/code/issues/18846) from
the ID research fan-out (#18437, Tracks D and F), expanded under
[#23132](https://github.com/developing-today/code/issues/23132) and
[Epic #31813](https://github.com/developing-today/code/issues/31813), and
classified separately from ID/Roc app execution platforms under
[#32083](https://github.com/developing-today/code/issues/32083).

> **Important taxonomy boundary (#32083):** None of the 23 declarations in
> this directory (backing all 25 registered cartridge systems) is an
> **ID/Roc app execution platform**. Ordinary ID/Roc catalog apps compile
> to ~8.4 MiB [Plaza ABI v1](../../examples/roc-world/ABI.md) WebAssembly and run on actual ID/Roc app
> platforms ([`roc-world`](../../examples/roc-world/platform.roc) /
> [`platform-pure.roc`](../../examples/roc-world/platform-pure.roc),
> [`roc-web-wasm`](../../examples/roc-web-wasm/ABI.md), `roc-html`,
> [`roc-stdio`](../../examples/roc-stdio/README.md),
> `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). Every declaration
> here carries `kind = "cartridge-machine"` and `roc_app_platform = false`
> and runs its own supported cartridge, story, or ROM format.

## Three-category taxonomy (#32083)

1. **`roc-app-platform` (`roc_app_platform = true`) — Actual ID/Roc app
   execution platform:** Provides the general guest/presenter/host
   contract (`init`/`update`/`view`, supported `records`/`wants`/`layout`/
   `snapshot`/`restore`, and relevant capabilities) and runs a measured
   strict majority (`runnable_count * 2 > eligible_count`) of ordinary
   eligible catalog apps with explicit numerator/denominator and grouped
   exclusion reasons. Promotion is gated **solely** through
   [#21467](https://github.com/developing-today/code/issues/21467)
   (`id-platform-conformance`:
   [`conformance_kit.rs`](../../crates/id-caps/src/conformance_kit.rs),
   [`platform_conformance_kit.rs`](../../crates/id-caps/tests/platform_conformance_kit.rs), and
   [`platform_conformance_shortfall.py`](../../../../scripts/platform_conformance_shortfall.py)). No cartridge machine is
   auto-promoted without passing that gate.
2. **`cartridge-machine` (`roc_app_platform = false`) — Cartridge machine
   profile / fixed-capability VM runtime:** Describes one fixed machine's
   components, fixed capability footprint, bounds, and honest
   `[compatibility]` scope (`upstream_name`, `tier`, `guest_format`,
   `scope`). A cartridge machine may remain a cartridge machine forever.
3. **`fixture-subset` (`roc_app_platform = false`) — Fixture / preview /
   clean-room subset:** Explicitly discloses reduced guest API/ISA
   compatibility separately from upstream proper names.

_Cross-layer mapping:_ TOML `kind = "roc-app-platform"` corresponds to JS
`runtimeKind = "id-roc-platform"` in [`pkgs/id-explorer/platforms/system-registry.mjs`](../../../id-explorer/platforms/system-registry.mjs)
and [`pkgs/id-explorer/platforms/vm-abi-v1.md`](../../../id-explorer/platforms/vm-abi-v1.md) (`"cartridge-machine"` and
`"fixture-subset"` use identical names in both layers).

## Declaration format

Each `*.toml` file (format version 1, `provenance =
"host-attested-catalogue"`, forward-only `version` and `epoch`) uses the
provider declaration format family (`crates/id-caps/src/declaration.rs`)
to state:

- its classification (`kind`, `roc_app_platform`) and `[compatibility]`
  metadata (`upstream_name`, `tier`, `guest_format`, `scope`),
- the machine's **components** and fixed bounds,
- the **capability expressions** it satisfies (`required` / `optional`),
- its **optional specializations**,
- its **companion processes** (`companions = []`), and
- its **performance class** for ECS-shaped workloads (`ecs-*`).

## Catalogue (23 declarations covering all 25 registered cartridge systems)

| File                   | Epic #31813 system ID(s)       | Upstream name                              | Compatibility tier  | Guest format                                                                                   |
| ---------------------- | ------------------------------ | ------------------------------------------ | ------------------- | ---------------------------------------------------------------------------------------------- |
| `chip8.toml`           | `chip8`, `superchip`, `xochip` | CHIP-8                                     | `cartridge-runtime` | CHIP-8 bytecode ROM (`.ch8`, `.c8`)                                                            |
| `wasm4.toml`           | `wasm4`                        | WASM-4                                     | `cartridge-runtime` | WASM-4 WebAssembly cartridge (`.wasm`)                                                         |
| `microw8.toml`         | `microw8`                      | MicroW8                                    | `cartridge-runtime` | MicroW8 WebAssembly / compressed cartridge (`.wasm`, `.uw8`)                                   |
| `tic80.toml`           | `tic80`                        | TIC-80                                     | `clean-room-subset` | TIC-80 binary cartridge (`.tic`, Lua script chunks only)                                       |
| `uxn.toml`             | `uxn`                          | Uxn / Varvara                              | `clean-room-subset` | Uxn bytecode ROM (`.rom`, default-deny Varvara subset)                                         |
| `zmachine.toml`        | `zmachine`                     | Z-Machine                                  | `clean-room-subset` | Z-code interactive fiction story (`.z3`, `.z5`, `.z8`)                                         |
| `glulx.toml`           | `glulx`                        | Glulx                                      | `clean-room-subset` | Glulx story / Blorb archive (`.ulx`, `.gblorb`, `.blb`, mediated Glk subset)                   |
| `pico8.toml`           | `pico8`                        | PICO-8                                     | `clean-room-subset` | PICO-8 text cartridge (`.p8`, Lua subset; no `.p8.png` / `#include`)                           |
| `pyxel.toml`           | `pyxel`                        | Pyxel                                      | `clean-room-subset` | Pyxel application archive / script (`.pyxapp`, `.py`, AST subset; `fixed_bytecode_vm = false`) |
| `vircon32.toml`        | `vircon32`                     | Vircon32                                   | `clean-room-subset` | Clean-room V32-CART subset binary (`.v32`; **not** binary-compatible with upstream `.v32`)     |
| `liko12.toml`          | `liko12`                       | LIKO-12                                    | `clean-room-subset` | LIKO-12 virtual disk (`.lk12`, DiskOS Lua subset; `fixed_bytecode_vm = false`)                 |
| `zzt.toml`             | `zzt`                          | ZZT                                        | `clean-room-subset` | Classic ZZT world file (`.zzt`, clean-room ZZT-OOP subset)                                     |
| `makecode-arcade.toml` | `makecode-arcade`              | MakeCode Arcade                            | `clean-room-subset` | Offline Arcade Block Simulator bundle (`.mkcd`, `id.arcade-bundle/v1`)                         |
| `lowres-nx.toml`       | `lowres-nx`                    | LowRes NX                                  | `clean-room-subset` | LowRes NX structured BASIC program (`.nx`, BASIC subset; `fixed_bytecode_vm = false`)          |
| `nes.toml`             | `nes`                          | Nintendo Entertainment System (NES)        | `homebrew-subset`   | iNES 1.0 / NES 2.0 homebrew ROM (`.nes`, mappers 0/1/2/3/4/7/11/66, PCM)                       |
| `gb.toml`              | `gb`                           | Game Boy (DMG)                             | `homebrew-subset`   | Game Boy DMG homebrew ROM (`.gb`, firmware-free, PCM)                                          |
| `gbc.toml`             | `gbc`                          | Game Boy Color (CGB)                       | `homebrew-subset`   | Game Boy Color / DMG-compat homebrew ROM (`.gbc`, `.gb`, firmware-free, PCM)                   |
| `gba.toml`             | `gba`                          | Game Boy Advance                           | `homebrew-subset`   | Game Boy Advance homebrew ROM (`.gba`, firmware-free HLE, modes 0/1/2/3/4/5, PCM)              |
| `dos.toml`             | `dos`                          | DOS (8086 Real-Mode)                       | `homebrew-subset`   | DOS 8086 `.COM` and MZ `.EXE` (`.com`, `.exe`, VGA, INT 10h/16h/21h HLE, PCM)                  |
| `snes.toml`            | `snes`                         | Super Nintendo Entertainment System (SNES) | `homebrew-subset`   | SNES LoROM homebrew cartridge (`.sfc`, `.smc`, 256×224 BG1 PPU, PCM)                           |
| `genesis.toml`         | `genesis`                      | Sega Genesis / Mega Drive                  | `homebrew-subset`   | Sega Genesis / Mega Drive homebrew ROM (`.md`, `.bin`, `.gen`, TMSS-free VDP, PCM)             |
| `psx.toml`             | `psx`                          | Sony PlayStation (PSX)                     | `homebrew-subset`   | PlayStation PS-X EXE homebrew executable (`.exe`, `.psx`, OpenBIOS HLE, PCM)                   |
| `n64.toml`             | `n64`                          | Nintendo 64                                | `homebrew-subset`   | Nintendo 64 big-endian homebrew ROM (`.z64`, firmware-free HLE, PCM, no RSP/RDP)               |

## The minimal profile

The canonical profile ID is `cartridge-machine-minimal`. The legacy `fantasy-console-minimal` name remains an alias for saved references.

`minimal-profile.toml` is a profile (`kind = "profile"`), not a cartridge
machine declaration or an ID/Roc platform. It is the smallest fixed bundle
a cartridge can be written against and still run on any cartridge machine
that satisfies it (IDEA-0453, #23024): required capabilities
`display.framebuffer`, `input.gamepad`, `audio.tone`, and `storage.disk`
(with `optional = []`), bounded to a framebuffer of at most 160×160 in
four colours, one to four gamepads, a four-channel tone synth, a save slot
of at most 1 KiB (`1024` bytes), and a 60 Hz step clock with no wall clock
(`wall_clock_visible = false`). The host must be able to snapshot and
restore the whole machine between any two steps
(`granularity = "between-steps"`, `max_bytes = 66560` — 65 KiB, covering
64 KiB RAM plus 1 KiB save storage), which gives rewind and rollback
netplay. The profile forbids ambient capability prefixes (`fs.`, `net.`,
`http.`, `ws.`, `time.`, `random.`, `clipboard.`, `exec.`) and names the
terminal fallbacks in order: `kitty-graphics`, `unicode-half-block`,
`braille`.

The checker proves WASM-4 satisfies the profile and CHIP-8 does not, since
CHIP-8 has a keypad and a beeper rather than gamepads and a tone synth.

## The chip8 audit

The acceptance test for `chip8.toml` is that the `pkgs/id/apps/chip8` Roc
VM app runs under its fixed-machine declaration with no undeclared
capability use (being written in Roc makes `apps/chip8` a Roc app that
interprets CHIP-8 bytecode, not an ID/Roc app execution platform). The
app's scanned footprint, read from the tree:

- `apps/chip8/app.toml`: `purity = "pure"`, `permissions = []`.
- `apps/chip8/game/Game.roc` imports only `lib.RocJson`, `lib.RocText`,
  `lib.Screen`, and `rng.Rng` (pure deterministic LCG seeded at init — no
  host entropy, and no `io.*`/`net.*`/`fs.*`/`time.*` imports). Its model
  owns a 64×32 framebuffer, a 16-key keypad state, and delay and sound
  timer registers.
- Its surfaces (`program/`, `web/`, `stdio/`) are thin adapters over the
  same pure program.

That footprint is exactly the declaration's required capability set:
`display.framebuffer`, `input.keypad`, `timer.delay`, `timer.sound`,
`audio.beep`. Nothing else is declared, and the app reaches for nothing
else.

## Checking

```sh
python3 -B pkgs/id/platforms/fantasy-console/check_declarations.py
python3 -B -m unittest pkgs/id/platforms/fantasy-console/test_check_declarations.py
```

The checker discovers and parses every `*.toml` declaration in this
directory (excluding `minimal-profile.toml`), rejects legacy
`kind = "platform"` fail-closed, validates `kind`, `roc_app_platform`, and
`[compatibility]` metadata, enforces the `#21467` promotion gate
(`[conformance]` strict catalog majority + exact exclusion accounting +
`#21467` evidence reference) before allowing `kind = "roc-app-platform"`
or `roc_app_platform = true`, rejects forbidden ambient capability
prefixes, verifies WASM-4's fixed caps and CHIP-8's constants against
`Game.roc`, audits all top-level `import` statements in `Game.roc`, checks
`fixed_bytecode_vm = false` honesty declarations on `pyxel`, `liko12`, and
`lowres-nx`, and validates `minimal-profile.toml`. It takes no arguments
(#3352): any CLI argument exits `2` before reading files; exit `0` prints
`CHECK_OK ...`; exit `1` prints one `FAIL` line per violated check.

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` platforms are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`60` min).
