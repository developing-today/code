# Nintendo 64 (Homebrew) Clean-Room Zig WASM Core & Fixtures

This directory contains the clean-room MIT Nintendo 64 MIPS R4300i (big-endian)
Zig 0.16.0 `wasm32-freestanding` core and deterministic `.z64` homebrew test
fixtures.

- **Zero imports:** Compiled with `-target wasm32-freestanding -fno-entry -O ReleaseSmall -fstrip --export-memory` and bounded to 12 MiB (`<= 16 MiB` limit).
- **Zero proprietary firmware:** Direct HLE boot loads the `.z64` payload (`0x1000..len`) into 4 MiB RDRAM at the header entry point (`0x80000400`) without any Nintendo IPL3 or CIC-NUS-6102 bytes.
- **Hardware subset:** MIPS R4300i big-endian 32-bit integer ISA (with authentic branch delay slot), 4 MiB RDRAM, VI MMIO (`0xA4400000`, `320×240` RGBA5551/RGBA8888 → RGBA8888 output), and SI/PIF Controller 1 MMIO (`0xA4800000` / `0xBFC007C0`).

## Rebuild

```bash
bash pkgs/id-explorer/platforms/fixtures/n64/build.sh
```
