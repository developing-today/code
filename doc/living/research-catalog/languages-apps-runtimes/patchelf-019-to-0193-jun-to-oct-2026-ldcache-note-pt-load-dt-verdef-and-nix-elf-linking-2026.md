# PatchELF (`0.19.0`–`0.19.3`, Jun–Oct 2026) & Nix Dynamic Linking: `.note.nixos.ldcache`, `PT_LOAD` / `DT_VERDEF` Hardening & ELF ABI Hygiene

- **Slug**: `patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026`
- **Category**: `languages-apps-runtimes`
- **Lane**: Lane 3 — Languages, Apps & Runtimes
- **Status**: `r2` (deep-dive complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [PatchELF `0.19.3` `ldcache` & Android 16 KB ELF Hygiene for Nix & `id`](./patchelf-0193-ldcache-and-android-16kb-elf-hygiene-for-nix-and-id-2026.md)
  - [Android 16 KB Page-Size Enforcement & ELF `PT_LOAD`/`RELRO` Alignment](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [`cargo-zigbuild` `0.20`–`0.25` glibc Symbol Pinning](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)

## 1. Executive Summary & 2026 Release Arc

After three years on `0.18.0` (April 2023; PyPI `0.18.0.0` was subsequently yanked in favor of `0.19.3.0`), **NixOS/patchelf** (GPLv3+) shipped **`0.19.0`** on June 26, 2026, followed rapidly by **`0.19.1`** (July 6, 2026), **`0.19.2`** (October 1, 2026), and **`0.19.3`** (October 30, 2026) ([PatchELF GitHub Releases](https://github.com/NixOS/patchelf/releases), [PatchELF ChangeLog](https://github.com/NixOS/patchelf/blob/master/ChangeLog.md), [PyPI `patchelf`](https://pypi.org/project/patchelf/0.18.0.0/)).

Because Nix (`autoPatchelfHook`), `auditwheel`, and cross-distro binary packagers rewrite `PT_INTERP`, `DT_RUNPATH`/`DT_RPATH`, `DT_NEEDED`, and `DT_SONAME` in place on precompiled ELF binaries, subtle ELF segment/relocation bugs in `patchelf` directly cause pre-`main()` dynamic loader crashes across x86-64, AArch64, and musl toolchains.

## 2. Architecture & `0.19` Feature Highlights

- **Core ELF Rewriting Operations**: `--set-interpreter`, `--set-rpath`, `--shrink-rpath` (with `--allowed-rpath-prefixes` to strip build-sandbox paths like `/tmp/build-*`), `--add-needed` / `--remove-needed` / `--replace-needed`, and `--set-soname` ([NixOS/patchelf README](https://github.com/nixos/patchelf)).
- **New `--build-resolution-cache` (`.note.nixos.ldcache`)**: Pre-resolves each `DT_NEEDED` dependency against the binary's `RUNPATH`/`RPATH` at package time and embeds the resolved paths in a `.note.nixos.ldcache` ELF note. Dynamic loaders that understand the note can skip repeated directory `stat()`/`openat()` walks across long Nix store `RUNPATH` lists at process startup.
- **Build Flexibility**: Supports GNU Autotools, CMake+Ninja, Meson+Ninja, and `nix build .#patchelf-musl` for static musl packaging across `x86_64`, `aarch64`, `armv7l`, `i686`, `ppc64le`, `riscv64`, `s390x`, and even `patchelf-win32`.

## 3. Critical `0.19.3` ELF/ABI Bug Fixes & Remaining Failure Modes

- **Overlapping `PT_LOAD` & Writable `.dynamic` (`#672`)**: Growing an executable's interpreter and then rewriting its `RPATH` previously created overlapping `PT_LOAD` segment mappings or dropped writable coverage of `.dynamic`, breaking `DT_DEBUG` updates in musl bootstrap GCC and GNAT. `0.19.3` reuses the header `PT_LOAD` segment for growth and reserves sufficient file/virtual address space even after `strip` removes padding.
- **Program Header (`PHDR`) Coverage on Repeated Rewrites (`#675`, `#679`)**: Repeated rewrites that split note segments could push the program header table outside any `PT_LOAD` segment, causing invalid `PHDR` coverage on x86-64 and assertion failures on AArch64 (observed when patching `Grpc.Tools` binaries).
- **Stale Symbol Version Definitions (`DT_VERDEF`, `#664`, `#665`)**: Relocating `.gnu.version_d` without updating `DT_VERDEF` caused the dynamic loader to read stale symbol-version tables and segfault before `main()`.
- **Remaining Known Limit**: Debug-only objects (e.g., Insync's `QtWebEngineProcess.debug`) still reject patching with `data offset extends past file end` and must be skipped or stripped before running `patchelf`.

## 4. Cross-Platform, Nix & Android Implications

- **Nix & Cloudflare Binary Cache**: Upgrading Nixpkgs/CI derivations to `patchelf >= 0.19.3` eliminates multi-pass `strip` + `autoPatchelfHook` corruption on AArch64 and musl binaries, while `--build-resolution-cache` offers measurable cold-start savings for CLI tools with deep Nix store `RUNPATH` chains.
- **Android 16 KB Caution**: Never run `patchelf` blindly on Android `.so` libraries after NDK `r28` linking without re-verifying `PT_LOAD` `p_align == 0x4000` (16 KB) via `readelf -l`, since post-link segment growth can break Android 15/16 page alignment.

## 5. Primary Citations

- [`NixOS/patchelf` GitHub Releases (`0.19.0`–`0.19.3`)](https://github.com/NixOS/patchelf/releases)
- [`NixOS/patchelf` README (`--build-resolution-cache`, `.note.nixos.ldcache`)](https://github.com/nixos/patchelf)
- [`NixOS/patchelf` `ChangeLog.md`](https://github.com/NixOS/patchelf/blob/master/ChangeLog.md)
- [PyPI `patchelf` Yank Notice (`0.18.0.0` → `0.19.3.0`)](https://pypi.org/project/patchelf/0.18.0.0/)
