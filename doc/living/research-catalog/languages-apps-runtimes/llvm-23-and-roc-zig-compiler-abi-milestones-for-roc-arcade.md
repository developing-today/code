# LLVM 23 & Roc `0.1.0` ABI Milestones for ROC Arcade and Nix CI

- **Slug**: `llvm-23-and-roc-zig-compiler-abi-milestones-for-roc-arcade`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b052`
- **Status**: `r2` (Deep Research Promotion from `r1`, `2026-12-27`)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Deep-Dive**: [Roc 0.1.0 (Nov 30, 2026) and LLVM 23 / `lld 23` / `rustc` PGO-BOLT Performance Engineering](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)
- **Related Articles**:
  - [Roc Zig Compiler & Wasm Playground Tracking for ROC Arcade](./roc-zig-compiler-wasm-playground-tracking-for-roc-arcade.md)
  - [Cargo PGO & BOLT Release Pipeline with Gungraun Gates for `id` & Fleet](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)

## 1. Executive Summary & Migration Strategy

Two late-2026 toolchain milestones directly shape `#28437` ROC Arcade host engineering and `developing-today/code`'s Nix CI pipeline:

1. **Roc `0.1.0` & PIE/PIC Host Enforcement (`roc-lang/roc#12949`)**: Upstream Roc landed PR `#12949` ("Require PIE/PIC-compatible hosts and enable native executable ASLR", commit `7679cc5`), requiring all native platform hosts to compile as position-independent code (PIC/PIE) so final linked executables run with ASLR enabled ([roc-lang/roc#12992](https://github.com/roc-lang/roc/issues/12992), [roc-signals#222](https://github.com/lukewilliamboswell/roc-signals/issues/222)).
2. **LLVM `23.1.0` + Rust `1.98+` PGO/LTO/BOLT Pipeline**: LLVM `23.1.0` shipped in August 2026 with compile-time improvements, new-pass-manager codegen, Wasm reference types as target extension types, and LLDB Rust vector formatters; Rust's beta/stable release train updated to **LLVM 23** and ported its PGO/LTO/BOLT optimized build pipeline to Rust ([LLVM Weekly — Bluesky Archive](https://bsky.app/profile/llvmweekly.org), [Rust Release Notes](https://doc.rust-lang.org/beta/releases.html)).

## 2. History & Evolution (Mid–Late 2026)

- **LLVM 23 Branch & Release (July–Nov 2026)**: LLVM `23.x` branched in July 2026 (`#655`), released `23.1.0` in August 2026 (`#661`), and continued landing codegen/tooling upgrades through late 2026 (`#673`–`#674`: `10x` faster `dsymutil2`, `clang --analyze` `25%` faster, LLDB Rust vector formatter, and Wasm reference-type target extension support) ([LLVM Weekly — Bluesky Archive](https://bsky.app/profile/llvmweekly.org)).
- **Rust on LLVM 23 (`1.98+`)**: Rust upgraded its backend to LLVM 23 and migrated its PGO/LTO/BOLT toolchain optimization pipeline into Rust, laying the groundwork for faster `rustc`, `clippy`, and `lld` execution across Linux and macOS CI runners ([Rust Release Notes](https://doc.rust-lang.org/beta/releases.html)).
- **Roc PIE/PIC Transition (Nov 2026)**: Historically, Roc's surgical linker emitted non-PIE executables on Linux (`-no-pie`), conflicting with modern hardened distros and Android/macOS ASLR requirements. `roc-lang/roc#12949` flipped the contract to require PIC/PIE-compiled host object files, while community testing (`roc-signals#222`, `roc-lang/roc#12992`) simultaneously flagged edge-case bugs in `roc build --opt size/speed` (`spec_constr` segfaults) and Windows `roc check` stack overflows that must be guarded by pinned toolchain matrices ([roc-signals#222](https://github.com/lukewilliamboswell/roc-signals/issues/222), [roc-lang/roc#12992](https://github.com/roc-lang/roc/issues/12992)).

## 3. Mechanics, ABI Contract & Build Pipeline

### 3.1 PIE/PIC Host Compliance Checklist (`roc#12949`)

| Host Language / Target           | Required Compiler / Linker Flags                                             | Verification Command                                                                                                          | Common Failure Mode                                                                            |
| :------------------------------- | :--------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------- |
| **Rust Host (`linux-x86_64`)**   | `RUSTFLAGS="-C relocation-model=pic"` (staticlib `.a` or `.o` host artifact) | `readelf -h <bin>` (`Type: DYN (Position-Independent Executable)`) + `readelf -r <host.o>` (no `R_X86_64_32S` non-PIC relocs) | Link error: `relocation R_X86_64_32S against .rodata can not be used when making a PIE object` |
| **Zig Host (`linux` / `macos`)** | `-fPIC` / `.pic = true` in `build.zig`                                       | `llvm-readobj --file-headers <bin>` (`ET_DYN` on ELF; `MH_PIE` on Mach-O)                                                     | Hardcoded absolute jump tables failing surgical/LLD PIE link                                   |
| **macOS `arm64`**                | PIC/PIE is mandatory by default on Darwin `arm64`                            | `otool -hv <bin>` (`PIE` flag present)                                                                                        | Unaligned FFI struct layouts between Roc host glue and Rust `#[repr(C)]`                       |
| **Android `aarch64`**            | Mandatory PIE since Android 5.0+ (`-C relocation-model=pic`)                 | `readelf -d <bin>` (`FLAGS_1: PIE`)                                                                                           | Non-PIC C/Zig static deps rejected by Bionic dynamic linker                                    |

### 3.2 `roc-kit` & ROC Arcade Host ABI Diffing Protocol

Before bumping `developing-today/code`'s pinned Roc toolchain onto `0.1.0`:

1. **Pin Exact Compiler Digest in Nix**: Never float nightly tags; pin the exact `Roc 0.1.0` release tarball/rev in the Nix flake so all 298 ROC Arcade titles and `Fleet` CI runners evaluate identical ABI rules (echoing the pinning practice in [roc-signals#222](https://github.com/lukewilliamboswell/roc-signals/issues/222)).
2. **Audit `roc_alloc` / `roc_realloc` / `roc_dealloc` / `roc_panic` Symbols**: Diff exported host symbols, alignment arguments, and `RocStr` / `RocList` refcount layout across Linux `x86_64` and macOS `arm64` before flipping the workspace default.
3. **Gate Optimization Flags**: Keep CI smoke tests on default dev/release builds and gate `--opt size` / `--opt speed` behind an explicit fuzz/smoke check until `spec_constr` segfaults reported against late-2026 nightlies are confirmed fixed on the pinned `0.1.0` binary ([roc-signals#222](https://github.com/lukewilliamboswell/roc-signals/issues/222)).

## 4. Trade-Offs, Failure Modes & Performance

- **PIE Overhead vs. Security & Portability**: On `x86_64` and `arm64`, RIP-relative / PC-relative addressing makes PIC/PIE runtime overhead negligible (`< 1–2%` typical on modern CPUs) while unlocking ASLR, Android Bionic compatibility, and hardened Linux distributions without `-no-pie` workarounds.
- **LLVM 23 & PGO/BOLT CI Trade-Offs**: Updating `rustc` + `lld` to LLVM 23 brings faster codegen and Wasm reference-type improvements, while PGO/BOLT-optimized host toolchains (`rustc`, `clippy`, `lld`) reduce wall-clock Nix CI build times—at the cost of an initial Nix binary-cache rebuild across the workspace (`Cloudflare R2` / Nix cache warm-up).
- **Known Regressions to Watch**:
  1. Non-PIC vendored C/assembly dependencies inside Rust crates (`*-sys`) breaking PIE links on Linux.
  2. Platform-specific `roc check` stack overflows (e.g., Windows CI regressions like `roc-lang/roc#12992`).
  3. Debug-info / DWARF regressions during LLVM major bumps (mitigated by LLVM 23's `dsymutil2` and LLDB Rust vector formatter improvements).

## 5. Cross-Platform, Wasm & Android Implications

- **WebAssembly (`Launchpad` Playground)**: LLVM 23's Wasm reference-types work and `lld 23` keep Wasm codegen lean for browser-hosted ROC Arcade demos, while Roc's PIE requirement applies to native ELF/Mach-O hosts (Wasm uses linear memory + indirect function tables rather than OS ASLR).
- **Android (`Super` / `id`)**: Enforcing PIE/PIC natively in Roc hosts removes a long-standing friction point for embedding Roc cartridges inside Android `aarch64` shared libraries (`.so`) loaded via JNI/NDK.
- **Nix CI (`Fleet`)**: Pinning LLVM 23 + `lld 23` + `Roc 0.1.0` in a single Nix flake lockfile guarantees reproducible `x86_64-linux` and `aarch64-darwin` host builds.

## 6. Epistemic Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts**:
  - `roc-lang/roc#12949` ("Require PIE/PIC-compatible hosts and enable native executable ASLR", commit `7679cc5`) landed in upstream Roc in November 2026 ([roc-lang/roc#12992](https://github.com/roc-lang/roc/issues/12992), [roc-signals#222](https://github.com/lukewilliamboswell/roc-signals/issues/222)).
  - LLVM `23.1.0` released in August 2026, and Rust updated to LLVM 23 while porting its PGO/LTO/BOLT build pipeline to Rust ([LLVM Weekly — Bluesky Archive](https://bsky.app/profile/llvmweekly.org), [Rust Release Notes](https://doc.rust-lang.org/beta/releases.html)).
- **Vendor / Author Claims**:
  - LLVM Weekly `#673`–`#674` reports `10x` speed boosts in `dsymutil2` and `25%` faster `clang --analyze` in late-2026 LLVM development ([LLVM Weekly — Bluesky Archive](https://bsky.app/profile/llvmweekly.org)).
- **Speculation & Unverified Hypotheses**:
  - Exact wall-clock CI savings for `developing-today/code` (e.g., PGO-built `clippy` + `lld 23` on our Rust/Roc monorepo) and exact `roc-kit` symbol deltas against `Roc 0.1.0` cannot be stated as fact until benchmarked on our Nix CI runners against the pinned `0.1.0` release artifact.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Roc` (`#28437` ROC Arcade)**: Audit all native Rust/Zig host crates for `-C relocation-model=pic` / `.pic = true`, verify `ET_DYN`/`MH_PIE` outputs in CI, and pin `Roc 0.1.0` in Nix before migrating cartridges en masse.
- **`Fleet`**: Measure Nix CI cold/warm build deltas after moving `rustc`/`lld` to LLVM 23 and enabling PGO-optimized `clippy`/`rustc` binaries from the binary cache.
- **`Super`**: Benefits directly on Android `aarch64` and hardened Linux desktops from ASLR-compliant PIE Roc hosts.
- **`id` & `Launchpad`**: `id`'s Rust workspace shares the same LLVM 23 / `lld 23` Nix toolchain upgrade; `Launchpad`'s Wasm targets benefit from LLVM 23 Wasm codegen improvements without being impacted by native PIE flags.

## 8. Primary Citations

- [Rust Release Notes (LLVM 23 Update & PGO/LTO/BOLT Pipeline) — `doc.rust-lang.org`](https://doc.rust-lang.org/beta/releases.html)
- [LLVM Weekly Archive (`#652`–`#674`, LLVM `23.1.0` Release & Tooling) — `llvmweekly.org` / Bluesky](https://bsky.app/profile/llvmweekly.org)
- [`roc-lang/roc#12992` (Referencing `#12949` PIE/PIC Host & ASLR Commit `7679cc5`) — GitHub](https://github.com/roc-lang/roc/issues/12992)
- [`lukewilliamboswell/roc-signals#222` (Pinning Roc Nightly, `#12949` PIE Links & `--opt` `spec_constr` Note) — GitHub](https://github.com/lukewilliamboswell/roc-signals/issues/222)
