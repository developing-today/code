# `libghostty-vt` 1.0.1–1.0.2 & Ghostty 1.4.0: Zig 0.17, `glibc` `memcpy` Dynamic-Link Wins, Windows DLL ABI, Scrollback Compression, and PTY Threading (2026)

- **Catalog lane:** Lane 3 — Languages, Apps & Runtimes
- **Status:** Active refresh (2026; extends the `libghostty-vt 1.0.0` Nov 6, 2026 entry with `1.0.1`–`1.0.2` and Ghostty `1.4.0`)
- **Last verified:** 2027-01-01
- **Tracking:** `Refs #20785`
- **Relevance to `developing-today/code`:** Concrete Zig `0.17` C-ABI/DLL packaging blueprint (Windows `x86_64`/`aarch64` DLL + import libs + relocatable `pkg-config`, Linux `glibc` vs. `compiler_rt` symbol dispatch, Darwin static `memset` interposition), plus high-throughput VT/PTY/memory engineering directly applicable to `super`, `launchpad`, and `id` terminal/agentic UIs.

## Executive Summary

Between October 27 and November 24, 2026, Ghostty shipped **`1.4.0`** (2,889 commits, 172 contributors, requiring **Zig `0.17`**) followed by **`libghostty-vt 1.0.0`** (Nov 6), **`1.0.1`** (Nov 11), and **`1.0.2`** (Nov 24). Beyond terminal features, these releases expose four transferable systems-engineering lessons for Rust/Zig/C-ABI runtimes:

1. **Dynamic-link `glibc` vs. Zig `compiler_rt` & symbol shadowing (`libghostty-vt 1.0.1`):** Dynamically linked Linux builds switched from Zig's `compiler_rt` to `glibc`'s IFUNC-dispatched `memset`/`memcpy`/`memmove`, winning every benchmark (**`+23%`** ASCII throughput on `arm64`, **`+10%`** on `x86_64`, **`+4%`–`10%`** on resize). Conversely, statically linked Darwin builds had to be fixed so `libghostty-vt`'s `memset` no longer shadowed `libSystem`'s implementation.
2. **Prebuilt Windows DLL/ABI packaging (`libghostty-vt 1.0.1` + Ghostty `1.4.0`):** Ghostty formally dropped its Windows GUI roadmap, making `libghostty` the official Windows boundary—shipping prebuilt `x86_64` and `aarch64` (`*-windows-gnu`) zips with DLLs, import libraries, static libraries, C headers, CMake configs, and relocatable `pkg-config` files, with zero `libc++` dependency and freestanding build support across macOS, Linux, Windows (MSVC/GNU), FreeBSD, Android, iOS, and WebAssembly.
3. **Virtual-memory, parser & PTY-pipeline performance engineering (`1.0.1`–`1.0.2`, `1.4.0`):**
   - Eliminating per-trim page decommit page-fault storms under scrollback line limits jumped 1,000-line-limit ASCII throughput **`6.7x` on Linux** (`298` → `1,983 MB/s`) and **`1.8x` on macOS** (`2,214` → `4,093 MB/s`).
   - Decoupling PTY reads onto a dedicated drain thread (working around macOS's ~`1 KiB` per-`read()` PTY cap) raised end-to-end macOS I/O throughput **`25%`–`55%`** (`cat` of a 150 MB file: `1.5 s` → `566 ms`), while VT parser rewrites pushed plain ASCII from `128` to `725 MB/s` (**`5.7x`**) and reduced CSI digit parsing to **14 instructions / 2 branches** on `x86_64` (from 23 / 5).
   - Idle scrollback compression cut resident memory **`70%`–`90%`** on macOS and 64-bit Linux (raising default scrollback from `10 MB` to `50 MB`), empty terminal screen memory dropped **`128 KiB` → `16 KiB`**, and releasing GPU resources on 20 hidden macOS tabs dropped GPU memory **`385 MiB` → `18 MiB`** (`< 1 ms` rebuild).
4. **Security & protocol surface (`1.4.0`):** Patched **10 GHSAs** (including `GHSA-4hwh-wx3w-3fqg` CR paste protection, `GHSA-mhff-mv4q-fp63` Kitty graphics file/OOB boundary, `GHSA-hcr9-7hcr-mjm8`/`GHSA-hp9c-qp4q-cpw3` tmux control mode crashes, `GHSA-w9q4-5jvv-mcv4` scrollback cursor UAF/corruption, `GHSA-2r63-vmw6-3m3c` zsh directory escape injection, plus 4 macOS advisories and Sparkle `2.9.6` `CVE-2026-47121`/`CVE-2026-47122`), and pioneered **`OSC 7501`** (Program Status Protocol: idle/working/done/blocked/failed) parsed in `libghostty`.

## Release Matrix (`Oct`–`Nov 2026`)

| Artifact                  | Release Date | Key ABI, Packaging & Performance Changes                                                                                                                                                                                                                                                                                                                                          | Primary Reference                                                                   |
| ------------------------- | ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **Ghostty `1.4.0`**       | Oct 27, 2026 | Zig `0.17` required; off-`@cImport` build; dedicated PTY drain thread (`+25%`–`55%` macOS I/O); idle scrollback compression (`70%`–`90%` RSS cut); Linux/FreeBSD EGL+`DMABUF` render thread (GTK `4.18`, `libadwaita 1.7`, true fractional scaling); 100% Kitty graphics (`16x` SIMD parse); `OSC 5522` clipboard; `OSC 7501` status parsing; 10 GHSAs patched.                   | [Ghostty 1.4.0 Release Notes](https://ghostty.org/docs/install/release-notes/1-4-0) |
| **`libghostty-vt 1.0.0`** | Nov 6, 2026  | First stable C ABI release (`libc++`-free, freestanding-capable, CI-tested on macOS, Linux, Windows MSVC/GNU, FreeBSD, Android, iOS, Wasm).                                                                                                                                                                                                                                       | [libghostty-vt Release Notes](https://lib.ghostty.org/vt/release-notes.html)        |
| **`libghostty-vt 1.0.1`** | Nov 11, 2026 | Prebuilt Windows `x86_64`/`aarch64` (`*-windows-gnu`) DLL/import/static zips + relocatable `pkg-config`; Linux `glibc` `memset`/`memcpy`/`memmove` (`+23%` arm64, `+10%` x86_64); Darwin static `memset` shadowing fix; AVX-512 system `simdutf` fix; line-limit decommit storm fix (`6.7x` Linux / `1.8x` macOS); CSI 14-insn parser; failed `RenderState` dirty-row safety fix. | [libghostty-vt Release Notes](https://lib.ghostty.org/vt/release-notes.html)        |
| **`libghostty-vt 1.0.2`** | Nov 24, 2026 | Single-copy styled row move for `IL`/`DL` with `DECSLRM` margins (`1.8x` x86_64, `1.6x` M1 Pro); one-pass `OSC 8` hyperlink hashing (`1.3x`); `CHA`/`HPA`/CR + blank-row erase speedups (`3%`–`6%`); C API ignores `OSC 72` Kitty DnD queries so apps fall back; snapshot pending-wrap preservation at any column.                                                                | [libghostty-vt Release Notes](https://lib.ghostty.org/vt/release-notes.html)        |

## Deep Dive: Dynamic Linking, Symbol Interposition & ABI Boundaries

### 1. `glibc` IFUNC Memory Primitives vs. Zig `compiler_rt`

- **Observation (`1.0.1`):** Zig's bundled `compiler_rt` emits portable `memcpy`/`memset`/`memmove` loops that do not exploit runtime CPU-feature dispatch (e.g., ERMS/AVX2/AVX-512 on x86_64 or MOPS/NEON/SVE variants on arm64) the way `glibc` IFUNC resolvers do.
- **Measured Result:** Delegating `memset`/`memcpy`/`memmove` to `glibc` on dynamically linked Linux builds improved ASCII throughput (no scrollback) by **`23%` on `arm64`** and **`10%` on `x86_64`**, and sped up terminal resizing by **`4%`–`10%`**.
- **Design Trade-off:** Static `musl` or freestanding Wasm builds still rely on `compiler_rt`, whereas dynamically linked Linux builds should avoid overriding libc memory primitives—and on Darwin static builds, libraries must ensure internal `memset` symbols are hidden/unexported so they never shadow `libSystem`'s tuned routines (fixed in `1.0.1`).

### 2. Cross-Platform C ABI & Windows DLL Packaging

- **Artifact Contract (`1.0.1`):** Each prebuilt Windows zip (`x86_64` and `aarch64` `*-windows-gnu`) bundles the `.dll`, import library, static library, C headers, CMake config, and **relocatable `pkg-config`** files.
- **ABI Defensive Fixes (`1.0.1`–`1.0.2`):**
  - C enum validation was rewritten to avoid scanning every field on hot paths.
  - Unimplemented host-dependent protocols (`OSC 72` Kitty drag-and-drop) are explicitly ignored in C API terminals—including their capability queries—preventing guest TUIs from registering for events a host embedding cannot deliver.
  - Failed `RenderState` updates keep unfinished rows marked dirty rather than clean, preventing host renderers from dereferencing partially updated row state across the C boundary.

### 3. Linux Off-Main-Thread EGL + `DMABUF` Rendering (`1.4.0`)

- Ghostty `1.4.0` replaced `GtkGLArea` with an independent render-thread EGL pipeline that exports triple-buffered **`DMABUF`** frames to GTK (falling back to CPU frame copies on drivers without `DMABUF` export).
- **Trade-off:** Eliminates main-thread OpenGL stalls and restores pixel-exact **fractional scaling** (`125%`/`150%`), at the cost of requiring system `egl` (`libglvnd`/Mesa), **GTK `4.18`**, and **`libadwaita 1.7`** (excluding stock Ubuntu 24.04 LTS system packages in favor of Flatpak or older releases).

## Deep Dive: Performance Engineering Benchmarks

| Workload / Optimization                                                | Before                   | After                        | Speedup / Reduction                         | Platform / Scope               |
| ---------------------------------------------------------------------- | ------------------------ | ---------------------------- | ------------------------------------------- | ------------------------------ |
| 1,000-line scrollback limit ASCII (no per-trim decommit)               | `298 MB/s`               | `1,983 MB/s`                 | **`6.7x`**                                  | Linux (`libghostty-vt 1.0.1`)  |
| 1,000-line scrollback limit ASCII (no per-trim decommit)               | `2,214 MB/s`             | `4,093 MB/s`                 | **`1.8x`**                                  | macOS (`libghostty-vt 1.0.1`)  |
| `IL`/`DL` styled row moves with `DECSLRM` margins (tmux/Neovim splits) | `1,716 ms` / `1,100 ms`  | `936 ms` / `695 ms`          | **`1.8x`** (`x86_64`) / **`1.6x`** (M1 Pro) | `libghostty-vt 1.0.2`          |
| Plain ASCII VT parser benchmark                                        | `128 MB/s`               | `725 MB/s`                   | **`5.7x`**                                  | Ghostty `1.4.0`                |
| End-to-end `cat` of 150 MB file (dedicated PTY drain thread)           | `1.5 s`                  | `566 ms`                     | **`2.65x`** (`+25%`–`55%` I/O)              | macOS M4 Max (`1.4.0`)         |
| CSI parameter digit parsing                                            | `23` insns, `5` branches | `14` insns, `2` branches     | **`-39%` insns** (`+5%` style-heavy)        | `x86_64` (`1.0.1`)             |
| Idle scrollback compression (physical RSS)                             | Uncompressed             | Compressed on idle           | **`70%`–`90%` RSS reduction**               | macOS & 64-bit Linux (`1.4.0`) |
| Hidden-tab GPU memory (1 visible + 20 hidden tabs)                     | `~385 MiB`               | `~18 MiB` (`< 1 ms` rebuild) | **`-95%` GPU RAM**                          | macOS (`1.4.0`)                |

## Concrete Relevance & Actionable Ideas for `developing-today/code`

1. **`super` / `launchpad` Terminal & Agentic UX (`OSC 7501`):** `libghostty-vt 1.0.2` already parses `OSC 7501` (`idle` / `working` / `done` / `blocked` / `failed`), making it a clean standard signal for `super` agent panes and `launchpad` build/task terminals without inventing a proprietary escape sequence.
2. **Rust/Zig FFI & Dynamic-Link Checklist (`id`, `fleet`, Roc platforms):**
   - On dynamically linked Linux targets, benchmark `glibc` IFUNC `memcpy`/`memset` against static Zig `compiler_rt` before statically overriding memory intrinsics.
   - Audit static `.a` archives on macOS/iOS for unintended `memset`/`memcpy` symbol exports that could shadow `libSystem`.
   - Adopt `libghostty-vt`'s Windows artifact layout (`.dll` + import lib + static lib + CMake + relocatable `pkg-config` for both `x86_64` and `aarch64`) as a template for Roc/Zig host libraries.
3. **Host-Owned Virtual Memory & GPU Lifecycle (`id` / Roc Arcade):** Replicate Ghostty `1.4.0`'s two memory-hygiene patterns—avoiding eager page decommits inside hot ring buffers (use pooled reuse + idle-only compression) and releasing GPU buffers for background tabs/views with sub-millisecond lazy rebuild.

## Related Catalog Entries

- [`libghostty-vt 1.0` (Nov 2026) — Zig 0.17 Stable C ABI, Opaque Handles, SIMD128 Wasm & Feature Stripping](./libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md)
- [`libghostty-vt 1.0` Wasm and C ABI for `launchpad` and `super`](./libghostty-vt-10-wasm-and-c-abi-for-launchpad-and-super.md)
- [Zig 0.17.0 & 0.17.1 Breaking Migration, ABI Soundness, Build Server Protocol & `io_uring` Regression Audit](./zig-0170-and-0171-breaking-migration-abi-soundness-build-server-protocol-and-uring-regression-audit-2026.md)
- [Windows PE/COFF DLL Dynamic Linking, `DllMain` Loader Lock, Rust `raw-dylib`, and Zig `.def` ABI Boundaries](./windows-pe-coff-dll-dynamic-linking-dllmain-loader-lock-safe-search-order-rust-raw-dylib-rfc2627-and-zig-def-abi-boundaries-for-id-fleet-and-roc-2026.md)
- [`glibc` 2.43–2.44 Dynamic Linker Breakthroughs — `mfixup`, Chained Fixups, Direct Binding & `ld.so`/`libc` Decoupling](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)
- [ZLS 0.17 Build-on-Save & WASI Bundle for Roc Zig Compiler and `libghostty` DX](./zls-017-build-on-save-and-wasi-bundle-for-roc-zig-compiler-and-libghostty-dx-2026.md)

## Sources

- [`libghostty-vt` Release Notes (`1.0.0`, `1.0.1`, `1.0.2`)](https://lib.ghostty.org/vt/release-notes.html)
- [Ghostty `1.4.0` Release Notes (Oct 27, 2026)](https://ghostty.org/docs/install/release-notes/1-4-0)
- [`ghostty/PACKAGING-LIBGHOSTTY.md` (ABI versioning & packaging)](https://github.com/ghostty-org/ghostty/blob/main/PACKAGING-LIBGHOSTTY.md)
