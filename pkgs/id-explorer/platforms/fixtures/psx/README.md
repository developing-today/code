# PlayStation (PSX) Clean-Room Zig WASM Core & Fixtures

Clean-room MIT MIPS R3000A + GPU GP0/GP1 + OpenBIOS HLE emulator compiled from
Zig 0.16.0 (`core/psx_core.zig`) to import-free `wasm32-freestanding` WebAssembly
(`core/psx_core.wasm`).

- **Zero Sony BIOS bytes**: boots standard 2048-byte `"PS-X EXE"` homebrew binaries directly into 2 MiB Main RAM (`0x80010000..0x801FFFFF`).
- **Zero WASM imports**: bounded 10 MiB linear memory, no start section, Plaza ABI v1 exports.
- **Rebuild**: `bash pkgs/id-explorer/platforms/fixtures/psx/build.sh` (takes no arguments).
