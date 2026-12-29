# ELF `STT_GNU_IFUNC` Relocation-Time Execution (`Weird ELF Machines`, Jul 2026), `DT_RELR` Packed Relative Relocations, & Safe CPU Dispatch for `id`, `fleet`, & `Roc` DLL Boundaries (2026)

- **Lane**: `research-library-lane3` (Languages, Apps & Runtimes)
- **Batch**: `research-library-lane3-b133-v1`
- **Date**: 2026-12-28
- **Status**: Living Research Reference
- **Related Tracking**: `Refs #20785`

## 1. Executive Summary

Dynamic linking boundaries in `developing-today/code` (`id` native libraries on Linux/Android, `fleet` Nix-packaged services, and `Roc` C-ABI/DLL host plugins) face two opposing pressures: minimizing startup relocation overhead and binary bloat across PIEs/shared objects, while preventing the dynamic loader (`ld.so` / Android Bionic) from executing untrusted or pre-`RELRO` code during relocation.

Two bodies of ELF engineering and security work sharpen those boundaries:

1. **Relocation-Time Code Execution & Self-Modifying `RELA` Chains (`Weird ELF Machines`, Jul 16, 2026)**: Demonstrates that ELF relocation metadata is a loader-driven state machine capable of both **arbitrary address writes (AAW)** (earlier `R_X86_64_RELATIVE` entries patching `r_offset`/`r_addend` of subsequent `RELA` entries) and **relocation-time arbitrary address calls (AAC)** via `R_X86_64_GLOB_DAT` referencing an `STT_GNU_IFUNC` symbol (`st_info` type `10` on GNU systems). Because `ld.so` invokes the `IFUNC` resolver **before `main()` and before `PT_GNU_RELRO` protection locks `.got`**, any untrusted shared object loaded via `dlopen` (or tampered dependency in the supply chain, as in the 2024 XZ Utils backdoor) can execute arbitrary code and mutate globals prior to entry-point validation ([Weird ELF Machines Part 1, Jul 16, 2026](https://mini-chip.kr/posts/weird-elf-machines-part-1/)).
2. **`DT_RELR` Packed Relative Relocations (`-z pack-relative-relocs` / `--pack-dyn-relocs=relr`)**: Replaces bloated 24-byte `RELA` relative relocation entries (`*loc += base`) with a compact word stream where **even entries encode a base address** and **odd entries encode a bitmap** of consecutive relocations ([MaskRay — Relative relocations and RELR](https://maskray.me/blog/relative-relocations-and-relr)). Now supported across **Android Bionic**, **Fuchsia**, **FreeBSD 13.1+**, **glibc 2.36+**, **musl** (merged Aug 2022), **lld 15+**, and **GNU ld** (`x86`/PowerPC64 in binutils `2.38`, `aarch64` May 2024, `loongarch` Jul 2024) — but carrying a strict **`GLIBC_ABI_DT_RELR` version-dependency gate** on glibc that must be handled cleanly in Nix and cross-compilation pipelines.

## 2. `STT_GNU_IFUNC` Mechanics & Relocation-Time Attack Surface

### 2.1 How `STT_GNU_IFUNC` Works in the Dynamic Linker

An `IFUNC` (Indirect Function) is a GNU toolchain extension (`__attribute__((ifunc("resolver")))`) that lets a single exported symbol dispatch to the best CPU-specific implementation at load time ([The Linux Concept Journey — IFUNC, Mar 20, 2026](https://medium.com/@boutnaru/the-linux-concept-journey-ifunc-indirect-function-0c74a75b38a8); [HackTricks ELF Basics](https://hacktricks.wiki/en/binary-exploitation/basic-stack-binary-exploitation-methodology/elf-tricks.html)):

- The symbol table marks the entry with type `STT_GNU_IFUNC` (`<OS specific>: 10` in `readelf`).
- When `ld.so` (or Android Bionic's `linker.cpp`) processes a `GLOB_DAT` / `IRELATIVE` relocation targeting an `STT_GNU_IFUNC` symbol, the loader **invokes the resolver function** and writes its returned function pointer into the GOT slot ([MaskRay — All about Global Offset Table](https://maskray.me/blog/all-about-global-offset-table); [Android Bionic `linker.cpp`](https://android.googlesource.com/platform/bionic/+/3597b80/linker/linker.cpp)).
- Note that AArch64's Large GOT indirection optimization explicitly excludes `STT_GNU_IFUNC` symbols ([ARM `aaelf64`](https://github.com/ARM-software/abi-aa/blob/main/aaelf64/aaelf64.rst)).

### 2.2 Pre-Entry Execution & `RELRO` Ordering Failure Modes

Jimin Jeong's July 2026 analysis ([Weird ELF Machines Part 1](https://mini-chip.kr/posts/weird-elf-machines-part-1/)) isolates why `IFUNC` + `RELA` is uniquely hazardous at plugin/DLL boundaries:

- **Runs Before Host Entry Point**: `R_X86_64_GLOB_DAT` + `STT_GNU_IFUNC` triggers a function call inside the loader's relocation loop with **no call instruction in the binary's executable code** and before `main()` (or any host post-`dlopen` signature/version check) ever executes.
- **Executes Before `PT_GNU_RELRO` Locks `.got`**: Even when linked with `-z relro -z now` (full RELRO), the dynamic linker must resolve relocations — including `IFUNC` resolvers — _before_ calling `mprotect(..., PROT_READ)` on the `PT_GNU_RELRO` segment. This exact pre-RELRO window was exploited in the 2024 XZ Utils backdoor to patch GOT/linkage tables before read-only protection took effect ([Knownsec 404 — Techniques Learned from the XZ Backdoor](https://medium.com/@knownsec404team/techniques-learned-from-the-xz-backdoor-74b0a8d45c30)).
- **Self-Modifying `RELA` Sequences**: In crafted ELF objects, an earlier `R_X86_64_RELATIVE` relocation can overwrite the `r_offset` or `r_addend` of a later relocation entry before the loader processes it, chaining arbitrary memory writes with `STT_GNU_IFUNC` relocation-time calls.
- **Cross-Libc Portability Trap**: Relying on `STT_GNU_IFUNC` breaks or degrades portability across minimal/non-GNU loaders and complicates static-PIE / `dlmopen` isolation.

## 3. `DT_RELR` Packed Relative Relocations vs. `RELA` & Mach-O Chained Fixups

### 3.1 Encoding & Size/Startup Impact

In `-pie` or `-shared` binaries, non-preemptible internal pointers (vtables, jump tables, static dispatch tables) generate thousands of `R_*_RELATIVE` entries (`*loc += base`), each consuming 24 bytes in 64-bit `RELA` ([MaskRay — Relative relocations and RELR](https://maskray.me/blog/relative-relocations-and-relr)).

`DT_RELR` (`.relr.dyn`, section type `SHT_RELR`, dynamic tags `DT_RELR`, `DT_RELRSZ`, `DT_RELRENT`) compresses relative relocations with no explicit addends into an array of pointer-sized words:

- **Even word**: Base address of a relocation location.
- **Odd word**: Bitmask encoding up to `63` (on 64-bit) consecutive pointer-sized addresses following the previous base.
- **Lazy binding does not apply** to `DT_RELR`; all relative relocations resolve eagerly in a single tight cache-friendly scan ([ziglang/zig #12809](https://github.com/ziglang/zig/issues/12809)).

### 3.2 Cross-Platform & Linker Support Matrix

| Target / Toolchain       | Flag / Mechanism                                             | Minimum Version                                                  | Key Caveat / Compatibility Gate                                                                                                                                                                            |
| ------------------------ | ------------------------------------------------------------ | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **glibc (Linux)**        | `-z pack-relative-relocs`                                    | `glibc 2.36+`                                                    | Linker injects `GLIBC_ABI_DT_RELR` version dependency on `libc.so.*`; glibc 2.36+ rejects `DT_RELR` objects lacking `GLIBC_ABI_DT_RELR` ([MaskRay](https://maskray.me/blog/relative-relocations-and-relr)) |
| **musl (Linux)**         | `--pack-dyn-relocs=relr` / `-z pack-relative-relocs`         | `musl` post-Aug 2022 (Alpine 3.18+)                              | No `GLIBC_ABI_DT_RELR` tag needed; older musl loaders silently fail to relocate if shipped unguarded                                                                                                       |
| **Android Bionic**       | `--pack-dyn-relocs=relr` (lld)                               | Android API 30+ (replaced `DT_ANDROID_REL/RELA`)                 | Much more compact than legacy `DT_ANDROID_RELA`; keep 16 KB `PT_LOAD`/`RELRO` alignment intact                                                                                                             |
| **LLVM `ld.lld`**        | `-z pack-relative-relocs` (glibc) / `--pack-dyn-relocs=relr` | `lld 15.0+`                                                      | Added in `lld 15` (`D120701`) alongside BLAKE3 `--build-id` ([lld 15 Release Notes](https://releases.llvm.org/15.0.0/tools/lld/docs/ReleaseNotes.html))                                                    |
| **GNU `ld` (binutils)**  | `-z pack-relative-relocs`                                    | `2.38` (x86/PPC64), May 2024 (`aarch64`), Jul 2024 (`loongarch`) | Architecture coverage lagged x86 by 2+ years; verify target arch in Nix toolchains                                                                                                                         |
| **macOS / iOS (Mach-O)** | `LC_DYLD_CHAINED_FIXUPS`                                     | Modern `ld64` / `dyld`                                           | Encodes bind/rebase chains directly in-place inside data pages rather than a separate opcode stream ([LIEF Changelog](https://lief.re/doc/latest/changelog.html))                                          |

## 4. Concrete Recommendations for `id`, `fleet`, & `Roc`

1. **Ban `STT_GNU_IFUNC` in Untrusted or Third-Party Plugin `.so` Boundaries**: Never allow `dlopen`-loaded plugins in `id`, `fleet`, or `Roc` hosts to rely on `STT_GNU_IFUNC`. Add a CI ELF hygiene check (`readelf -sW <artifact> | grep -i IFUNC`) alongside `DT_VERDEF` and `PT_GNU_RELRO` checks to flag unexpected `STT_GNU_IFUNC` symbols in first-party and vendored C/Rust/Zig shared libraries; isolate untrusted extensions behind WebAssembly (WASI `0.3` / `wasmcart`) rather than native `dlopen`.
2. **Use Explicit Runtime CPU Dispatch Instead of `IFUNC`**: For SIMD/BLAS hot paths in Rust (`is_x86_feature_detected!`, `std::arch::is_aarch64_feature_detected!`, or atomic function-pointer initialization on first call) and Zig (`std.Target.Cpu`), perform explicit in-process dispatch _after_ `main()` and _after_ full RELRO protection rather than emitting `STT_GNU_IFUNC` resolvers.
3. **Enable `-z pack-relative-relocs` (`DT_RELR`) Selectively with Version Pinning**:
   - **Nix / `fleet` Linux (`glibc 2.36+` & modern `musl`)**: Enable `-Wl,-z,pack-relative-relocs` via `lld`/`mold` to shrink PIE and `.so` relocation tables and speed up cold starts, verifying `readelf -d` shows `DT_RELR` and (for glibc) `GLIBC_ABI_DT_RELR`.
   - **Cross-Distro Static/Portable Binaries**: Guard `-z pack-relative-relocs` behind minimum glibc `>= 2.36` (or musl `>= 1.2.4`) targets so binaries never fail obscurely on older loaders.
   - **Android (`id`)**: Keep `lld` RELR packing enabled on `minSdk >= 30` alongside 16 KB page alignment (`-Wl,-z,max-page-size=16384`).

## 5. Related Catalog Entries

- [ELF `DT_VERDEF` Symbol Versioning & `dlmopen` Plugin Isolation (2026)](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
- [glibc `2.43`–`2.44` & Dec 2026 Dynamic Linker Breakthroughs: `mfixup`, Chained Fixups, Direct Binding, & `ld.so`/`libc` Decoupling](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)
- [musl `1.2.5`–`1.2.6` (2025–2026): CVEs, Rust `1.93` Bundled Sysroot, `crt-static`, & `dlopen` Boundaries vs. glibc `2.44`](./musl-125-to-126-2025-2026-cves-rust-193-bundled-sysroot-crt-static-glibc-leak-and-dlopen-boundaries-vs-glibc-244-for-id-and-fleet-2026.md)
- [`patchelf` `0.19`–`0.19.3` (Jun–Oct 2026): `ldcache`, `PT_LOAD`, `DT_VERDEF`, & Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
- [`abi-cafe` & `libabigail` `abidiff`: Cross-Compiler C-ABI Verification for Rust, Zig, & Roc DLL Boundaries (2026)](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [`stabby` `72.116` & Rust ABI-Stable Plugin Boundaries (2025–2026): Niche Sum Types, Vtables, `libloading`, & Safe Linking](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)

## 6. Primary Sources

- [Jimin Jeong — Weird ELF Machines (Part 1): Relocation Abuse for Arbitrary Writes and Calls (Jul 16, 2026)](https://mini-chip.kr/posts/weird-elf-machines-part-1/)
- [MaskRay — Relative relocations and RELR (`DT_RELR`, `GLIBC_ABI_DT_RELR`, musl/Android/GNU ld history)](https://maskray.me/blog/relative-relocations-and-relr)
- [MaskRay — All about Global Offset Table (`STT_GNU_IFUNC`, `-z relro`, `PT_GNU_RELRO`)](https://maskray.me/blog/all-about-global-offset-table)
- [LLVM `lld` 15.0.0 Release Notes (`-z pack-relative-relocs` `D120701`, BLAKE3 `--build-id`)](https://releases.llvm.org/15.0.0/tools/lld/docs/ReleaseNotes.html)
- [Android Bionic — `linker/linker.cpp` (`STT_GNU_IFUNC` & GNU RELRO protection)](https://android.googlesource.com/platform/bionic/+/3597b80/linker/linker.cpp)
- [ARM — ELF for the Arm 64-bit Architecture (`aaelf64.rst`, `STT_GNU_IFUNC` Large GOT exclusion)](https://github.com/ARM-software/abi-aa/blob/main/aaelf64/aaelf64.rst)
- [The Linux Concept Journey — IFUNC (Indirect Function) (Mar 20, 2026)](https://medium.com/@boutnaru/the-linux-concept-journey-ifunc-indirect-function-0c74a75b38a8)
- [Knownsec 404 — Techniques Learned from the XZ Backdoor (`STT_GNU_IFUNC` pre-RELRO abuse)](https://medium.com/@knownsec404team/techniques-learned-from-the-xz-backdoor-74b0a8d45c30)
- [HackTricks — ELF Basic Information (`STT_GNU_IFUNC`, `DT_RELR`, `DT_RPATH`/`DT_RUNPATH`)](https://hacktricks.wiki/en/binary-exploitation/basic-stack-binary-exploitation-methodology/elf-tricks.html)
- [LIEF Documentation Changelog (`LC_DYLD_CHAINED_FIXUPS`, `LC_DYLD_EXPORTS_TRIE`)](https://lief.re/doc/latest/changelog.html)
- [GitHub — `ziglang/zig` #12809 (glibc 2.36 `DT_RELR` & `-z pack-relative-relocs`)](https://github.com/ziglang/zig/issues/12809)
