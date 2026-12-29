# `abi-cafe` (`v1.1.0`) & `libabigail` (`abidiff` / `abidw` `2.9`–`3.0`): Layered Cross-Compiler C-ABI Verification for Rust, Zig, and Roc DLL Boundaries (2026)

- **Slug**: `abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b073`
- **Status**: `r1` (deep-dive ABI tooling & verification architecture)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [cargo-semver-checks v0.52 Trustfall & Rustdoc JSON Type Lints](./cargo-semver-checks-v052-2025-2026-trustfall-rustdoc-json-type-lints-and-cargo-merge-2026.md)
  - [ELF DT_VERDEF Symbol Versioning and dlmopen Plugin Isolation](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
  - [rust-bindgen 0.71–0.73.2 and cbindgen 0.28–0.29.3 Rust 2024 C23 ABI Soundness](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)
  - [Roc New Zig Compiler ReleaseSafe and Erased-Callable Host ABI](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md)
  - [stabby 72.11.6 and Rust ABI-Stable Plugin Boundaries](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
  - [Zig 0.17.0 and 0.17.1 Breaking Migration & ABI Soundness Audit](./zig-0170-and-0171-breaking-migration-abi-soundness-build-server-protocol-and-uring-regression-audit-2026.md)

## Executive Summary

Cross-language dynamic linking (`cdylib` `.so` / `.dll` / `.dylib`, JNI native libraries, and Roc host-platform C-ABI shims) fails along **two completely orthogonal axes** that no single tool catches alone:

1. **Cross-compiler calling-convention & layout disagreements** (e.g., `rustc` vs. `clang` vs. `gcc` vs. `msvc` vs. `zig` disagreeing on register assignment, stack alignment, struct-by-value splitting, or `i128` return registers). **`abi-cafe` (`v1.1.0`, `Gankra/abi-cafe`)** catches these empirically by generating, compiling, linking, and executing live caller/callee pairs from a typed **`kdl-script`** schema and comparing deterministic byte-tagged `ValTree` observations across the boundary ([GitHub `Gankra/abi-cafe`](https://github.com/gankra/abi-cafe), [Crates.io `abi-cafe v1.1.0`](https://crates.io/crates/abi-cafe), [Faultlore](https://faultlore.com/blah/abi-puns/)).
2. **Temporal binary ABI regressions across releases** (e.g., an added struct field shifting offsets, a widened enum, a dropped ELF symbol, or a leaked `DT_NEEDED` dependency). **`libabigail` (`2.9`–`3.0`, Apache-2.0 WITH LLVM-exception)** catches these statically by extracting an **ABI Corpus** from ELF **DWARF**, **BTF**, or **CTF** debug info (`abidw`) and diffing releases (`abidiff` / `abipkgdiff`) into harmless vs. harmful (`ABIDIFF_ABI_CHANGE`) reports ([Sourceware Releases](https://mirrors.edge.kernel.org/sourceware/libabigail/), [Debian `libabigail(7)`](https://manpages.debian.org/testing/abigail-doc/libabigail.7.en.html), [Debian `abidw(1)`](https://manpages.debian.org/testing/abigail-tools/abidw.1.en.html)).

Paired with **`cargo-semver-checks`** (which added linker-symbol-matched C-ABI variadic FFI lints `exported_function_now_variadic` and `exported_function_no_longer_variadic` in December 2026 alongside Rust 1.99 C-ABI variadics, [cargo-semver-checks Releases](https://github.com/obi1kenobi/cargo-semver-checks/releases)), these tools form a **3-layer ABI CI gate** directly applicable to `developing-today/code`'s Rust crates, Zig-compiled Roc host platforms, and Android `jniLibs`.

## Architecture & Evolution

### 1. `abi-cafe` (`v1.1.0` & `kdl-script` Engine)

- **Core Design (Verified)**: `abi-cafe` is a **purely descriptive differential ABI fuzzer** (`~6.7K SLoC`, installable via `cargo install abi-cafe`) ([Crates.io `abi-cafe`](https://crates.io/crates/abi-cafe), [GitHub `Gankra/abi-cafe`](https://github.com/gankra/abi-cafe)). Rather than trusting prose ABI specifications or disassembling object files, it treats compilers as black-box oracles:
  1. Parses abstract type and function signatures authored in **`kdl-script`** (a KDL-based typed IDL and library/CLI built for `abi-cafe`, supporting primitives, structs, arrays, tagged/untagged unions, pass-by-ref, and recursive/intrusive types) ([Faultlore `kdl-script` Book](https://faultlore.com/abi-cafe/book/kdl-script/index.html), [`IntrusiveList.procgen.kdl`](https://github.com/Gankra/abi-cafe/blob/main/include/tests/procgen/fancy/IntrusiveList.procgen.kdl)).
  2. Generates matching caller and callee source files for two target compilers/languages (such as `rustc` calling `clang`, `gcc` calling `clang`, or `rustc` calling `msvc`).
  3. Compiles, links, and executes the paired binary, traversing every argument and return value via an in-order `ValTree` where each byte encodes `(value_index << 4) | byte_index` — immediately pinpointing exact byte shifts, padding mismatches, or register corruption ([Faultlore — Pair Your Compilers At The ABI Café](https://faultlore.com/blah/abi-puns/)).
- **Landmark Real-World Findings (Verified)**:
  - **x86-64 Linux `__int128` Three-Way Split**: `abi-cafe` demonstrated that `gcc`, `clang < 18`, and `rustc < 1.77` all disagreed on x86-64 Linux `__int128` stack alignment and register/stack splitting (Clang aligned stack-passed `__int128` to 8 bytes despite 16-byte struct alignment; LLVM mis-split `i128` across registers and stack). That empirical proof drove the LLVM 18 / `rustc >= 1.77–1.78` alignment fix ([Faultlore](https://faultlore.com/blah/abi-puns/), [Rust Lang Team #255](https://github.com/rust-lang/lang-team/issues/255)).
  - **AArch64 vs. Windows MSVC Divergence**: Confirmed universal AArch64 `__int128` compatibility (grounded in NEON register save/restore specs), while exposing ongoing `x86_64-pc-windows-msvc` divergence where Clang returns `__int128` in `xmm0` (`<2 x i64>`) whereas `rustc` uses caller-allocated memory (`rust#134288`) ([Rust Lang Team #255](https://github.com/rust-lang/lang-team/issues/255)).

### 2. `libabigail` (`abidw`, `abidiff`, `abipkgdiff`, `kmidiff`; `2.7` → `3.0`)

- **Core Design (Verified)**: Maintained on Sourceware under **Apache-2.0 WITH LLVM-exception** (`2.7` Apr 2025, `2.8` Jul 2025, `2.9` Nov 2025, `2.10` / `3.0` 2026) ([Sourceware Tarballs](https://mirrors.edge.kernel.org/sourceware/libabigail/), [FreshPorts `libabigail`](https://www.freshports.org/devel/libabigail/)). Built on `elfutils`, `libabigail` extracts an **ABI Corpus** — exported ELF symbols, scalar and aggregate types, member offsets, virtual method offsets, function signatures, and `DT_NEEDED` edges — from **DWARF**, **BTF** (`--btf`, added in `2.3` and supported across `abidiff`/`abipkgdiff`/`kmidiff`), or **CTF** (`--ctf`) debug info ([Red Hat BTF Blog](https://www.redhat.com/zh-cn/blog/bpf-type-format-support-libabigail-23), [Debian `abidw(1)`](https://manpages.debian.org/testing/abigail-tools/abidw.1.en.html)).
- **Workflow & Exit Semantics (Verified)**:
  - `abidw --headers-dir include/ --no-show-locs --no-corpus-path libfoo.so > libfoo.abixml` serializes a reproducible baseline ABI snapshot filtered strictly to public headers (`--drop-private-types`).
  - `abidiff baseline.abixml new/libfoo.so` classifies every delta as **harmless** (filtered by default) or **harmful** (sets the `ABIDIFF_ABI_CHANGE` bit in the process exit bitfield for CI gating), with suppression specifications (`--suppressions`) for intentional private/internal changes ([Debian `libabigail(7)`](https://manpages.debian.org/testing/abigail-doc/libabigail.7.en.html)).
  - `abidw --abidiff` performs a self-comparison round-trip sanity check (ELF → ABIXML → reload → diff against original ELF) to catch canonicalization bugs before committing baselines ([Debian `abidw(1)`](https://manpages.debian.org/testing/abigail-tools/abidw.1.en.html)).

## Comparative Matrix: 3-Layer ABI Verification Stack

| Tool                                 | Primary Axis Checked                  | Input Artifact                                          | Catches Cross-Compiler Calling-Convention Bugs?                       | Catches Release-to-Release `.so` Layout/Symbol Drift?              | Platform Coverage                                 |
| :----------------------------------- | :------------------------------------ | :------------------------------------------------------ | :-------------------------------------------------------------------- | :----------------------------------------------------------------- | :------------------------------------------------ |
| **`abi-cafe` (`v1.1.0`)**            | Empirical caller/callee ABI agreement | `kdl-script` interface specs + live compilers           | **Yes** (primary purpose: registers, stack padding, `i128`, unions)   | No (not a historical binary differ)                                | Linux, macOS, Windows (any paired compilers)      |
| **`libabigail` (`2.9`–`3.0`)**       | Static ELF ABI corpus diffing         | Compiled ELF `.so` + DWARF / BTF / CTF + public headers | **No** (trusts single compiler's DWARF/BTF metadata)                  | **Yes** (`ABIDIFF_ABI_CHANGE` bitfield + suppression files)        | Linux / ELF (including Android `.so` ELF targets) |
| **`cargo-semver-checks` (`v0.52+`)** | Rust public API & exported FFI SemVer | Rustdoc JSON + Trustfall queries                        | Partial (catches `extern` variadic/signature breaks by linker symbol) | Rust crate API & exported symbol signatures (not C header offsets) | Cross-platform Rust workspaces                    |

## Design Trade-Offs & Failure Modes

1. **Debug-Info Stripping Blind Spot in `libabigail` (Verified)**: `abidiff` on a stripped `.so` without separate DWARF, BTF, or CTF debug info degrades to bare ELF symbol-name comparison, missing silent struct-layout or enum-width breaks. CI must run `abidw`/`abidiff` against the **unstripped** artifact (or pass `--debug-info-dir` / BTF sections) _before_ stripping for release packaging.
2. **Untagged Unions & Type Puns in `abi-cafe` (Verified)**: While tagged unions map cleanly to deterministic `ValTree` traversals, C-style untagged unions and cross-language type puns (e.g., Rust `Option<NonNull<T>>` vs. C nullable pointer) require explicit active-variant / pun rules in `kdl-script` because both sides can produce structurally different trees ([Faultlore](https://faultlore.com/blah/abi-puns/)).
3. **Host-Execution Requirement in `abi-cafe` (Verified)**: Because `abi-cafe` _runs_ the compiled caller/callee binaries, cross-target ABI checks (e.g., `aarch64-linux-android` or `arm64ec-pc-windows-msvc`) require either native runners, QEMU user-mode emulation, or device/emulator execution.
4. **DWARF Size vs. BTF Compactness (Verified)**: Full DWARF on large Rust/C++ `.so` builds bloats CI artifacts and slows `abidiff` type canonicalization; emitting compact **BTF** (`--btf`) or using `--headers-dir` to drop private types keeps ABIXML baselines small and fast to diff ([Debian `abidw(1)`](https://manpages.debian.org/testing/abigail-tools/abidw.1.en.html)).

## Cross-Platform, Wasm & Android Implications

- **Android `jniLibs` (`.so` ELF on `arm64-v8a` / `x86_64`)**: Because Android NDK shared libraries are standard ELF binaries, `abidw`/`abidiff` can gate every release of `id` and `Launchpad` native `.so` libraries against unintended C-ABI breaks across NDK upgrades (`r29` → `r31`) before APK packaging.
- **Zig (`0.16` → `0.17` Self-Hosted Backend) & Roc Host C-ABI**: As Zig transitions more targets from LLVM to its self-hosted x86-64/AArch64 backends, empirically pairing `zig` against `rustc` and `clang` in an `abi-cafe`-style harness guards Roc's erased-callable host ABI and `id`'s C-FFI structs against silent backend calling-convention regressions.
- **Wasm Component Model (`WIT`)**: WebAssembly Components eliminate native register/stack calling-convention ambiguity via the Canonical ABI; `abi-cafe` and `libabigail` remain essential specifically at **native DLL/FFI boundaries** (Rust ↔ Zig ↔ C ↔ JNI) where the Canonical ABI does not apply.

## Concrete Relevance to `developing-today/code`

1. **Add `abidw` + `abidiff` Snapshot Gating for Native `cdylib` / Roc Host `.so` Artifacts**: Check in minimal `--headers-dir` ABIXML baselines for every public C-ABI `.so` produced in `developing-today/code` and fail CI on `ABIDIFF_ABI_CHANGE` unless accompanied by a version bump or reviewed suppression rule.
2. **Pin a Cross-Compiler `abi-cafe` Smoke Matrix on Toolchain Bumps**: Whenever upgrading `rustc`, `zig`, or Android NDK `clang` in Nix flakes, run a targeted `kdl-script` suite covering the exact `repr(C)` struct shapes, `i128`/wide integers, `Option<NonNull<T>>` niche puns, and Roc host-platform callback signatures used by `id` and `Roc Arcade`.
3. **Combine with `cargo-semver-checks` (Dec 2026 FFI Variadic Lints)**: Enable the default `exported_function_now_variadic` / `exported_function_no_longer_variadic` and `pub_static_became_const` lints in workspace CI so FFI signature breaks fail before linking even starts ([cargo-semver-checks Releases](https://github.com/obi1kenobi/cargo-semver-checks/releases)).
4. **Verified Facts vs. Open Gaps**:
   - _Verified_: `abi-cafe` `v1.1.0` architecture (`kdl-script`, `ValTree`), x86-64 Linux `__int128` Clang/GCC/rustc resolution (`LLVM >= 18`, `rustc >= 1.77–1.78`), Windows MSVC `i128` return divergence (`rust#134288`), `libabigail` `2.7`–`3.0` releases, Apache-2.0 WITH LLVM-exception license, DWARF/BTF/CTF frontends, and `abidiff` `ABIDIFF_ABI_CHANGE` exit semantics.
   - _Open Gap_: Native Zig codegen backend maturity inside upstream `abi-cafe` (vs. invoking `zig cc` as a C compiler or adding a custom Zig backend) should be verified directly when wiring the Nix CI harness.

## Primary Citations & References

1. [GitHub — `Gankra/abi-cafe`](https://github.com/gankra/abi-cafe) — Official repository, descriptive ABI fuzzer workflow, and `kdl-script` test suite.
2. [Faultlore — Pair Your Compilers At The ABI Café (May 2024)](https://faultlore.com/blah/abi-puns/) — Deep dive on `ValTree` nibble tagging, `__int128` three-way compiler disagreement, tagged/untagged unions, and `kdl-script`.
3. [Crates.io — `abi-cafe v1.1.0`](https://crates.io/crates/abi-cafe) — Published crate metadata (`v1.1.0`, `6.7K SLoC`).
4. [Faultlore — `kdl-script` Introduction](https://faultlore.com/abi-cafe/book/kdl-script/index.html) — Executable/typed KDL schema language powering `abi-cafe`.
5. [Rust Lang Team Issue #255 — `i128` / `u128` C-ABI Compatibility Matrix](https://github.com/rust-lang/lang-team/issues/255) — Verified `gcc`/`clang`/`rustc`/LLVM 18 matrix and Windows MSVC `xmm0` vs. caller-allocated divergence (`rust#134288`).
6. [Sourceware `libabigail` Release Index (kernel.org mirror)](https://mirrors.edge.kernel.org/sourceware/libabigail/) — Upstream tarballs (`2.7` Apr 2025, `2.8` Jul 2025, `2.9` Nov 2025, `3.0`).
7. [Debian Manpage — `libabigail(7)` (Oct 2026)](https://manpages.debian.org/testing/abigail-doc/libabigail.7.en.html) — ABI Corpus model, harmless vs. harmful deltas, suppression specs, and `ABIDIFF_ABI_CHANGE` exit bitfield.
8. [Debian Manpage — `abidw(1)` (Oct 2026)](https://manpages.debian.org/testing/abigail-tools/abidw.1.en.html) — `--btf`, `--ctf`, `--headers-dir`, `--drop-private-types`, and `--abidiff` self-comparison flags.
9. [Red Hat — BPF Type Format (BTF) Support in `libabigail`](https://www.redhat.com/zh-cn/blog/bpf-type-format-support-libabigail-23) — BTF frontend integration across `abidiff`, `abipkgdiff`, and `kmidiff`.
10. [GitHub — `obi1kenobi/cargo-semver-checks` Releases (Oct–Dec 2026)](https://github.com/obi1kenobi/cargo-semver-checks/releases) — Linker-symbol-matched `exported_function_now_variadic` / `exported_function_no_longer_variadic` C-ABI lints and 279 total lints.
