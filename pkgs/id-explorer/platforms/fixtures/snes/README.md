# SNES Homebrew Fixtures (Clean-Room WDC 65816 + LoROM)

Clean-room MIT Zig 0.16.0 → `wasm32-freestanding` SNES core (`core/snes_core.zig` → `core/snes_core.wasm`) and deterministic WDC 65816 LoROM homebrew fixtures (`homebrew.sfc`, 512-byte-headered `homebrew.smc`, negative ROM & WASM security fixtures, and `manifest.json`).

## Rebuild

```bash
bash pkgs/id-explorer/platforms/fixtures/snes/build.sh
```

## Notes

- Zero proprietary Nintendo ROM, BIOS, CIC, or SPC700 bytes.
- Import-free `wasm32-freestanding` binary (`WebAssembly.Module.imports(mod).length === 0`), no start section, bounded 4 MiB linear memory.
- `homebrew.sfc` executes genuine 65816 instructions to upload BGR555 CGRAM palette colors, 4bpp 8×8 tiles, and a 32×28 BG1 tilemap into VRAM, handles VBlank NMI (`$FFEA`), reads Joypad 1 (`$4218/$4219`) to scroll BG1 and cycle backdrop colors, increments a 16-bit WRAM frame counter (`$0000..$0001`), and persists action counts to cartridge SRAM (`$70:0000`).
