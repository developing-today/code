# Starter: ELF Version Scripts & Plugin ABI Isolation for Roc and `id`

- **Slug**: `elf-verdef-version-script-and-plugin-abi-isolation-for-roc-and-id-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b061`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [ELF `DT_VERDEF` Symbol Versioning & `dlmopen` Plugin Isolation (2026)](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
  - [PatchELF 0.19 to 0.19.3 (Jun–Oct 2026): ld.cache, PT_LOAD, DT_VERDEF & Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
  - [Zig 0.16 to 0.17 (Oct 2026): std.Io, Evented Type Resolution, zig pkg & ELF Linker](./zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026.md)

## Goal

Establish a portable Linux/ELF dynamic-plugin ABI and CI symbol-hygiene gate for Roc platforms and `id`/`Fleet` native extensions without relying on `dlmopen` or `RTLD_DEEPBIND`.

## Proposed Architecture & Checks

1. **Single-Entrypoint VTable ABI**: Export exactly one versioned C symbol per plugin `.so` (`<host>_plugin_abi_v1`), letting `rustc`'s auto-generated `cdylib` version script hide all internal and statically linked dependency symbols without colliding with GNU `ld` / `gold`.
2. **Loader Policy**: Load native trusted plugins strictly with `RTLD_NOW | RTLD_LOCAL` (never `RTLD_GLOBAL`, `RTLD_DEEPBIND`, or `dlmopen(LM_ID_NEWLM, ...)`), and require explicit allocator callbacks in the vtable so memory is always freed by its owning module.
3. **CI Dynamic-Symbol Gate**: Run `nm -D --defined-only` / `readelf --dyn-syms --version-info` on every built `.so` to fail CI if unexpected global symbols or unversioned ABI drift appear.

## Open Questions

- Evaluate WASI Component Model (`wasmtime`) as the mandatory isolation boundary for untrusted third-party plugins.
