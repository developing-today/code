# Zig 0.17 --fork Overrides & ELF Linker CI for Roc Platforms (Starter Draft)

- **Slug**: `zig-017-fork-overrides-and-elf-linker-ci-for-roc-platforms-starter`
- **Category**: Zig Toolchain & Roc Platform Builds
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Zig 0.16 to 0.17.0 (Oct 2026) & 0.18-dev (Dec 2026): std.Io.Evented, Type Resolution Redesign, zig-pkg & New ELF Linker](./zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Standardize Zig `0.17.0` hygiene for Roc platform and `libghostty` builds in `developing-today/code`:

1. **Pin `0.17.0` & Ignore `zig-pkg/`**: Lock Nix devShells to released `0.17.0` (avoiding `0.18-dev` churn), add `zig-pkg/` to `.gitignore`, and document `zig build --fork=...` for local Roc host edits.
2. **Audit `std.Io` & ELF Linker Output**: Verify new ELF linker output against Android 16 KB `PT_LOAD` alignment and `patchelf` hygiene checks.
