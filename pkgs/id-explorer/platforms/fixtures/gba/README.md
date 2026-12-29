# GBA Homebrew Fixtures & Clean-Room WASM Core (`#31718`)

Clean-room MIT Game Boy Advance runtime and original homebrew test fixtures for
Epic #31813 (M6 PR C).

- `core/gba_core.zig` → `core/gba_core.wasm`: import-free Zig `0.16.0`
  `wasm32-freestanding` ARM7TDMI (ARM + Thumb) + PPU (Modes 0, 3, 4 + basic OBJ)
  - DMA0–3 + firmware-free HLE boot & HLE SWI core. Bounded linear memory
    (4 MiB / 64 pages).
- `build_fixtures.mjs`: clean-room ARM/Thumb mini-assembler producing:
  - `homebrew.gba` (zero Nintendo logo bytes, valid `0x96` fixed byte, valid
    `0xBD` complement checksum, Mode 3 BGR555 marker moved by D-pad, button A
    cycles color via a Thumb `BX` subroutine and persists state in SRAM
    `0x0E000000`, genuine ARM IRQ handler for `SWI 0x05` `VBlankIntrWait`).
  - Negative `.gba` fixtures: `bad-checksum.gba`, `bad-fixed-byte.gba`,
    `truncated.gba`, `bad-entry.gba`.
  - Negative `.wasm` fixtures: `bad-import.wasm`, `oversized-mem.wasm`,
    `start-section.wasm`.
  - `manifest.json` (`id.cartridge-manifest/v1`).
- `build.sh`: strict zero-arg `#3352` script (any argument exits `2`).
  Reproduces `core/gba_core.wasm` and all fixtures bit-for-bit.

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences (`94/94` workflows verified across `187` workflow files).
- [ID Explorer Deploy Workflow](../../../../../.github/workflows/id-explorer-deploy.yml) — repository CI workflow covering `pkgs/id-explorer` deployment checks.
- [Patch Series Exchange Contract](../../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
