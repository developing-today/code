# DOS (8086 Real-Mode `.COM`) Clean-Room Fixtures

This directory contains the clean-room Zig 0.16.0 → `wasm32-freestanding` Intel 8086 Real-Mode DOS core and deterministic test fixtures.

- `core/dos_core.zig` — Clean-room MIT 16-bit 8086 Real-Mode CPU + VGA Mode 13h (`320×200`, 256-color DAC) + `INT 10h`/`16h`/`21h` HLE. Zero LGPL SeaBIOS/VGABIOS and zero GPL FreeDOS.
- `core/dos_core.wasm` — Compiled import-free WebAssembly binary (`WebAssembly.Module.imports(mod).length === 0`).
- `build.sh` — Reproducible build script (`#3352` no-args contract).
- `build_fixtures.mjs` — Clean-room 8086 mini-assembler generating `homebrew.com`, negative `.com`/`.wasm` fixtures, and `manifest.json`.
- `homebrew.com` — Deterministic VGA Mode 13h `.COM` executable drawing a gradient + movable 16×16 beacon controlled via `INT 16h`.
- Negative ROM fixtures: `empty.com`, `mz-exe.com`, `elf-header.com`, `oversized.com`.
- Negative WASM security fixtures: `bad-import.wasm`, `oversized-mem.wasm`, `start-section.wasm`.
