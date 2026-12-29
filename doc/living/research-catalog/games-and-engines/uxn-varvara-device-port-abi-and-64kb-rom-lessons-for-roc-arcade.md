# Starter: Uxn/Varvara Device-Port ABI & 64 KB ROM Lessons for ROC Arcade

- **Slug**: `uxn-varvara-device-port-abi-and-64kb-rom-lessons-for-roc-arcade`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b053`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Deep-Dive**: [Uxn / Varvara: 16-Bit Stack Virtual Machine, Device-Port ABI & Portable ROM Ecosystem (2026)](./uxn-varvara-16bit-virtual-machine-and-rom-ecosystem-2026.md)

## Research Questions to Resolve

1. **Minimal Host Peripheral Surface**: Which subset of Varvara's devices (`System`, `Console`, `Screen`, `Audio`, `Controller`, `Mouse`, `File`, `Datetime`) maps cleanly to ROC Arcade's pure-functional platform effects without leaking wall-clock non-determinism?
2. **State Snapshot Ceiling**: Can ROC Arcade cartridges declare a bounded state budget (e.g., `<= 64 KB` or `<= 256 KB`) so rewind, rollback, and save-state serialization work generically across desktop, Wasm, and embedded hosts?
3. **Headless Console Device**: How should ROC Arcade expose a Varvara-style `Console` byte/event vector for automated CLI regression tests and AI-agent playtesting?

## Concrete Next Steps

- Draft a minimal ROC Arcade peripheral table comparing Varvara's 16-byte device pages against ROC Arcade's typed Roc effect commands.
- Benchmark serialization throughput for 64 KB–256 KB cartridge state snapshots at 60 Hz.
