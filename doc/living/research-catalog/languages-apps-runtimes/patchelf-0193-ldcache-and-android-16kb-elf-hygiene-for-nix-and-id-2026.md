# Starter Synthesis: PatchELF `0.19.3` `ldcache` & Android 16 KB ELF Hygiene for Nix & `id`

- **Slug**: `patchelf-0193-ldcache-and-android-16kb-elf-hygiene-for-nix-and-id-2026`
- **Category**: `languages-apps-runtimes`
- **Lane**: Lane 3 — Languages, Apps & Runtimes
- **Status**: `r1` (starter synthesis)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [PatchELF `0.19.0`–`0.19.3` Deep Dive](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
  - [Android 16 KB Page-Size Enforcement](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [`cargo-zigbuild` `0.20`–`0.25`](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)

## Key Takeaways

- Upgrading Nix build environments to **`patchelf >= 0.19.3`** eliminates real-world AArch64/musl `PT_LOAD` overlap, `PHDR` coverage, and `DT_VERDEF` relocation crashes when `strip` and `autoPatchelfHook` run in sequence.
- **`--build-resolution-cache`** (`.note.nixos.ldcache`) is worth benchmarking on heavy Nix-packaged CLIs in `developing-today/code` to cut dynamic-loader startup overhead.
- Keep `patchelf` strictly out of Android NDK `.so` post-processing unless followed by an explicit `readelf -l` 16 KB `PT_LOAD` alignment gate.

## Open Gaps

- Verify which Nixpkgs channel revision pins `patchelf 0.19.3` in our flake inputs.
