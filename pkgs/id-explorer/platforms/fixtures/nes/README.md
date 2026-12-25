# NES Homebrew Core & Fixtures (`#31719`)

Clean-room MIT implementation of an NES (Ricoh 2A03 / MOS 6502 + 2C02 PPU)
runtime compiled to a strictly **import-free** Zig `0.16.0`
`wasm32-freestanding` binary (`core/nes_core.wasm`), plus an original
assembled 6502 homebrew ROM (`homebrew.nes`) and negative validation fixtures.

## Licensing & Provenance

- **License:** MIT (matching repository `NOTICE`).
- **Audit reference:** `lukexor/tetanes` (`tetanes-core` MIT OR Apache-2.0 @
  `9f18232fc64a756aacb2ef6b75e0d9ea97434431`, audited in M0 — `vendored/`
  AppImage binaries and desktop GUI crate excluded; `tetanes-core` wasm32
  `web-sys` dependency noted as the reason this clean-room import-free WASM
  core was authored for headless Wasmtime / Plaza ABI v1 parity).
- Zero GPL/LGPL/AGPL/NC code, zero proprietary BIOS/firmware, zero commercial ROMs.

## Supported Cartridge Formats & Mapper Allowlist

- **Formats:** iNES 1.0 and NES 2.0 (min `16 + 16,384` B, max `1,048,576` B / 1 MiB).
- **Mapper allowlist:**
  - `0` — NROM (16 KiB mirrored or 32 KiB PRG, CHR-ROM or 8 KiB CHR-RAM)
  - `2` — UxROM (16 KiB switchable `$8000-$BFFF`, fixed last bank `$C000-$FFFF`, CHR-RAM)
  - `3` — CNROM (16/32 KiB PRG, 8 KiB switchable CHR-ROM bank)
- **Rejected fail-closed:** invalid magic, 512-byte trainers (`flags6 & 0x04`),
  VS Unisystem / PlayChoice-10 (`flags7 & 0x03`), mappers outside `{0, 2, 3}`,
  NES 2.0 exponent-multiplier overflow (`exp > 19`), truncated or oversized files.
- **Audio (APU):** intentionally omitted in v1 (`capabilities.audio = "none"`).

## Core Limits

- Linear memory: 2 MiB initial, 4 MiB max (matches `nes.toml` and `NES_MAX_MEMORY_BYTES` 4 MiB cap).
- Imports: **0** (verified pre-compile and via `WebAssembly.Module.imports()`).
- Display: `256 × 240` RGBA8888 (`245,760` bytes), 64-entry NTSC palette.
- Battery SRAM: 8 KiB (`$6000-$7FFF`), persisted in `id.vm-save/v1` snapshots.
- CPU: all 151 official 6502 opcodes, decimal mode (`D` flag) ignored as on real
  Ricoh 2A03 hardware, authentic `JMP (ind)` page-wrap bug, illegal opcodes halt
  deterministically with `illegal_opcode`.

## Homebrew Fixture (`homebrew.nes`)

Mapper 0 (NROM-128, vertical mirroring, battery SRAM flag set).

- Renders a bordered arena with a decorative center pillar and a 16×16 beacon
  metasprite controlled via `$4016`:
  - Arrow keys: move beacon
  - `z` / `Space` (A): switch sprite tile/palette and increment 16-bit battery
    SRAM counter at `$6000-$6001`
  - `Enter` (Start): increment SRAM counter at `$6004`
  - Coordinates persisted at `$6002` (X) and `$6003` (Y)

## Reproducible Build

`build.sh` obeys the `#3352` argument contract (accepts zero arguments; any
argument exits `2`):

```bash
bash pkgs/id-explorer/platforms/fixtures/nes/build.sh
```
