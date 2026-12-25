# CHIP-8 Bytecode VM

A platform-agnostic Roc CHIP-8 virtual machine and debugger with 4 KB memory, built-in hex fontset (`0x050..0x09F`), 16 general-purpose registers `V0..VF`, 16-level call stack, 64x32 XOR sprite framebuffer, and clean halt diagnostics (`invalid_opcode`, `stack_overflow`, `stack_underflow`).

- Pure VM logic: `game/Game.roc` (`purity = "pure"`, `permissions = []`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (`web/chip8-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc`
- Line-mode gateway targets (`line_mode = true`, `default_surface = "screen"`): `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

A debugger can advance the delay and sound timers independently of instructions with `{"kind":"Tick","count":N}` (elapsed 60 Hz ticks; omitted count means one) or the `tick` line command (one tick). Timer values stop at zero. The VM has no implicit wall clock; adapters can supply elapsed ticks without changing instruction-step timing.

## Manifest & Accessibility

`app.toml` declares app ID `chip8` (`name = "CHIP-8 VM"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/chip8` (`mode = "adapter"`, `wasm_bundle = "web/chip8-web.wasm"`), `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`[accessibility]` declares `input_modalities = ["keypad"]`, `timing_pressure = "blocking-wait"`, `colour_dependence = "none"`, and `text_alternatives = "full"`.

`game/Game.roc` emits the empty `wants` envelope `"{}"`.

## Arcade cartridges

No ROM file needed: `demo 1` (keypad digit — press `key <0-f>`, `keyup <0-f>` releases), `demo 2` (counting digit) or `demo 3` (bouncing block); `next` cycles cartridges. `run` executes a 60-instruction frame burst plus one timer tick, `step` one instruction. Records carry `demo_name`, `arcade_score` (lit pixels × 10 + cycles), the goal and the button row `[Demo demo] [Next next] [Run run] [Step step] [Tick tick] [Reset reset]`.

## Cartridge Library (`#31678`)

Verified CC0-1.0 base CHIP-8 ROMs from `JohnEarnest/chip8Archive` (pinned at commit `761e3ffc63f43e6a849e80714122feff2afca208`, `programs.json` blob `ca0fd615fb7f8616e1b7fe1299dd3c97a0c2ba08`):

- `cartridges/inventory.json`: full 104-entry licensing & profile audit (`40` `ALLOW_BASE_CHIP8`, `17` `ALLOW_AFTER_31680_SCHIP`, `19` `ALLOW_AFTER_31680_XOCHIP`, `12` `HOLD_MISSING_LICENSE`, `0` `EXCLUDE_NC_OR_GPL`, `16` `EXCLUDE_TRADEMARK_CLONE`).
- `cartridges/roms/<id>.ch8`: the 40 approved base CHIP-8 ROM binaries (57,815 bytes total), verified by byte size, Git blob SHA-1, and SHA-256.
- `cartridges/manifest.json`: `id.cartridge-manifest/v1` catalog with original short descriptions (no copied `chip-8-database` prose).
- `cartridges/THIRD_PARTY_NOTICES.md` and `pkgs/id-explorer/platforms/notices/chip8-archive.json`: verbatim `Readme.md` grant, CC0-1.0 Universal legal code, and per-ROM attribution notices. Strictly no NC and no GPL/AGPL/LGPL content.

Importer & verifier CLI (strict `#3352` argument contract):

```bash
python3 pkgs/id/apps/chip8/scripts/import_chip8_archive.py --fetch-base
python3 pkgs/id/apps/chip8/scripts/import_chip8_archive.py --generate
python3 pkgs/id/apps/chip8/scripts/import_chip8_archive.py --verify
python3 -m unittest pkgs/id/apps/chip8/scripts/test_import_chip8_archive.py -v
```

