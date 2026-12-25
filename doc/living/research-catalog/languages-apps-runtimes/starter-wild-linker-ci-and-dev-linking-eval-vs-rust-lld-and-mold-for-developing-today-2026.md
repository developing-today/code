# Starter Draft: `Wild` Linker CI & Dev Linking Eval vs. `rust-lld` and `mold` for `developing-today/code`

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b051`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [`Wild` Linker & `libwild` Deep Dive](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)

## Evaluation Plan

1. **Local Linux Dev Opt-In**: Add a documented `.cargo/config.toml` snippet testing `wild` (`wild-linker/wild`) on Threadripper/Linux dev workstations for `id` and `fleet` `cargo test` loops, measuring link time vs. default `rust-lld` and `mold`.
2. **Keep `rust-lld` for Release & Wasm**: Retain `rust-lld` / `wasm-ld` for Nix production builds and Wasm targets until Wild's Wasm DWARF and macOS support stabilize.
