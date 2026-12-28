# LLVM Cross-Language CFI & KCFI (2025–2026): Rust `-Z sanitizer=cfi`/`kcfi`, `-Z sanitize-kcfi-arity`, `#[cfi_encoding]`, RFC 3855, Android GKI, and Mixed FFI/DLL Boundaries for `id`, `fleet`, and `roc`

- **Category:** Languages, Apps & Runtimes (Compiler Hardening, FFI/DLL ABI Boundaries & Exploit Mitigations)
- **Status:** Living Research Entry — Last verified December 28, 2026
- **Primary Issue Reference:** `Refs #20785`
- **Relevant Targets in `developing-today/code`:** `id` (Android/Linux/macOS Rust + C/Zig FFI), `fleet` (Linux server services & dynamic plugins), `roc` (Zig/Rust host C-ABI boundaries)

## Executive Summary

Memory-safe Rust code linked into the same virtual address space as C, C++, or Zig libraries remains vulnerable to **cross-language control-flow hijacking**: a memory corruption bug in a foreign C/C++ dependency can overwrite function pointers or vtables consumed by indirect branches in Rust ([Google Bughunters](https://bughunters.google.com/blog/llvm-cfi-and-cross-language-llvm-cfi-support-for-rust)). Forward-edge Control Flow Integrity (CFI) closes this gap by validating the target type signature at every indirect call site.

Between 2024 and late 2026, LLVM's two forward-edge schemes—LTO-based **Clang/LLVM CFI (`-fsanitize=cfi` / `-Z sanitizer=cfi`)** and LTO-free **Kernel CFI (`-fsanitize=kcfi` / `-Z sanitizer=kcfi`)**—matured into production building blocks across Android GKI, Linux 6.1+, and Rust's compiler roadmap:
- Android GKI switched from LTO-bound Clang CFI (Linux `<= 6.0`) to LTO-free **Clang KCFI** (Linux `>= 6.1`), removing full-LTO build-time overhead while preserving forward-edge protection ([AOSP KCFI Docs](https://source.android.com/docs/security/test/kcfi)).
- Rust landed **`-Z sanitize-kcfi-arity`** in Rust `1.88` (PR `#138368`, tracking issue [`rust-lang/rust#138311`](https://github.com/rust-lang/rust/issues/138311)) to emit register-argument arity metadata matching Clang's `-fsanitize-kcfi-arity` for Linux FineIBT.
- Rust's exploit-mitigations roadmap advanced on two fronts: sanitizer stabilization ([`rust-lang/rust#123615`](https://github.com/rust-lang/rust/issues/123615), 2025H2/2026 project goals) and **RFC 3855 (`mitigation_enforcement`)** ([`rust-lang/rfcs#3855`](https://github.com/rust-lang/rfcs/blob/master/text/3855-mitigation-enforcement.md), tracking issue `rust-lang/rust#154613`), which introduces `-C deny-partial-mitigations` so builds fail loudly rather than silently linking unmitigated crates or foreign objects.

For `developing-today/code`, cross-language CFI/KCFI complements hardware defenses (Arm64 PAC/BTI and Shadow Call Stack) and static ABI checkers, while imposing strict rules on LTO visibility, shared-library (`cdylib`/DLL) boundaries, integer type normalization (`-Z sanitizer-cfi-normalize-integers`), and callback encoding (`#[cfi_encoding]`).

## 1. Architecture: LLVM CFI (`cfi`) vs. Kernel CFI (`kcfi`)

Both schemes validate forward-edge indirect calls against a compile-time type hash (orthogonal to backward-edge defenses like Shadow Call Stack or Arm64 PAC), but they differ sharply in link-time requirements and DLL ergonomics ([Clang CFI Docs](https://clang.llvm.org/docs/ControlFlowIntegrity.html), [AOSP KCFI Docs](https://source.android.com/docs/security/test/kcfi)).

| Dimension | LLVM CFI (`-fsanitize=cfi` / `-Z sanitizer=cfi`) | LLVM KCFI (`-fsanitize=kcfi` / `-Z sanitizer=kcfi`) |
| :--- | :--- | :--- |
| **Mechanism** | Jump tables + bitset membership checks generated at LTO time (`-fsanitize=cfi-icall`, `cfi-vcall`, `cfi-mfcall`) | Embeds a 32-bit type hash immediately before each indirect-callable function prologue; caller checks hash before branching |
| **LTO Requirement** | **Mandatory** (`-flto` or `-flto=thin` + `-fvisibility=hidden` for class/symbol visibility) | **None** — works with standard separate compilation and incremental builds |
| **Cross-DSO / Shared Library Story** | Experimental (`-fsanitize-cfi-cross-dso`, unstable ABI); static linking strongly preferred | Naturally tolerates separate compilation units / loadable kernel modules without whole-program jump tables |
| **Function Pointer Identity** | Jump-table proxies can break pointer equality across DSOs unless `__attribute__((cfi_canonical_jump_table))` is used | Preserves direct function addresses (no jump-table indirection) |
| **FineIBT / Arity Extension** | N/A | `-fsanitize-kcfi-arity` / `-Z sanitize-kcfi-arity` (Rust `1.88+`) encodes register-passed argument count for FineIBT |
| **Measured Overhead** | `< 1%` CPU on Chromium Dromaeo / SPEC 2006 `xalancbmk`; up to `15%` binary size on Chromium ([Clang Docs](https://clang.llvm.org/docs/ControlFlowIntegrity.html)) | `~1%` in Linux kernel; negligible code-size and perf overhead in Android GKI ([Google Bughunters](https://bughunters.google.com/blog/llvm-cfi-and-cross-language-llvm-cfi-support-for-rust), [AOSP](https://source.android.com/docs/security/test/kcfi)) |

## 2. Cross-Language Type Encoding & Rust Compiler Flags (2025–2026)

When Rust and Clang/C/C++ share an indirect call (either Rust calling a C function pointer or C invoking a Rust `extern "C"` callback), both compilers must compute the **exact same type metadata string**. Rust implements cross-language LLVM CFI using **Itanium C++ ABI mangling** extended with vendor-specific qualifiers and types for Rust-only types that do not cross FFI ([Google Bughunters](https://bughunters.google.com/blog/llvm-cfi-and-cross-language-llvm-cfi-support-for-rust)).

### 2.1 Key Rust Unstable Flags & Attributes

| Flag / Attribute | Purpose & FFI Impact |
| :--- | :--- |
| `-Z sanitizer=cfi` / `-Z sanitizer=kcfi` | Enables forward-edge CFI (requires `-C lto` + `-C codegen-units=1` for `cfi`) or LTO-free KCFI ([Rust Unstable Book](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer.html)). |
| `-Z sanitizer-cfi-normalize-integers` | Normalizes integer encodings so Rust's `usize`/`isize` align with fixed-width `uN`/`iN` across FFI; without it, CFI treats `usize`/`isize` as incompatible with `uN`/`iN` and traps on cross-language calls ([Rust Unstable Book](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer.html)). |
| `-Z sanitizer-cfi-generalize-pointers` | Relaxes pointer type distinctions (`*const T` / `*mut T` vs. `void *`) for C APIs that traffic heavily in opaque pointers ([Rust Unstable Book](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer-cfi-generalize-pointers.html)). |
| `-Z sanitize-kcfi-arity` | Emits KCFI register-arity metadata (landed in Rust `1.88`, [`rust-lang/rust#138311`](https://github.com/rust-lang/rust/issues/138311)) matching Clang's `-fsanitize-kcfi-arity`. |
| `#[cfi_encoding = "..."]` & `cfi_types` | Overrides the Itanium type encoding of user-defined Rust types whose names differ from their C counterparts, and maps Rust `extern "C"` integer types to exact C integer encodings ([Google Bughunters](https://bughunters.google.com/blog/llvm-cfi-and-cross-language-llvm-cfi-support-for-rust)). |

### 2.2 2025–2026 Stabilization & Enforcement Trajectory

- **Sanitizer Stabilization (`rust-lang/rust#123615`):** Tracks separating stable vs. unstable sanitizers per target, starting with ASan/LSan on Tier 1 targets and expanding to MSan/TSan under the 2025H2 and 2026 Rust Project Goals ([`rust-lang/rust#123615`](https://github.com/rust-lang/rust/issues/123615)). CFI/KCFI remain unstable (`-Z`) in 2026 and require matching LLVM versions between `rustc` and `clang` when performing cross-language LTO.
- **RFC 3855 (`mitigation_enforcement`):** Proposed September 13, 2025 ([`rust-lang/rfcs#3855`](https://github.com/rust-lang/rfcs/blob/master/text/3855-mitigation-enforcement.md), tracking issue `rust-lang/rust#154613`), introducing `-C deny-partial-mitigations` (e.g., for `kcfi` or `overflow-checks`) so security-hardened builds reject prebuilt or dependency artifacts compiled without the required mitigation—directly addressing the silent-downgrade hazard in Cargo workspaces and prebuilt `std`.
- **Rust for Linux Integration:** With Rust in the Linux kernel graduating from experimental status in late 2025 ([`rust-lang/goals#116`](https://github.com/rust-lang/goals/issues/116)), KCFI (`-Z sanitizer=kcfi` + `-Z sanitize-kcfi-arity`) is actively tested in kernel CI, driving real-world fixes such as `arm64` kexec typed entries in Linux `6.12.121` (Dec 2026) and `core::fmt` CFI compatibility (`rust-lang/rust#115199`, [Rust Blog](https://blog.rust-lang.org/2025/05/26/april-project-goals-update/)).

## 3. Failure Modes, DLL/Shared-Library Traps & Zig/Android Implications

1. **LLVM Version Mismatch in Cross-Language LTO (`-Z sanitizer=cfi`):** Cross-language LTO requires bitcode compatibility between `rustc`'s bundled LLVM and the `clang` toolchain compiling C/C++ dependencies. Mixing an NDK Clang and a Rust nightly built on different LLVM major versions fails at link time or produces mismatched CFI type metadata.
2. **Shared-Library (`cdylib` / `.so` / `.dll`) Boundaries:** Standard LLVM CFI assumes hidden LTO visibility (`-fvisibility=hidden`) and static linking. Calling a function pointer exported from a dynamically loaded plugin (`dlopen` / `libloading`) traps unless cross-DSO CFI (`-fsanitize-cfi-cross-dso`, still marked unstable ABI in Clang) is enabled everywhere, or KCFI is used instead. Compare with our dynamic-plugin isolation studies: [`./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md`](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md) and [`./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md`](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md).
3. **`usize` vs. `size_t` / `u64` Trap:** Passing a Rust `extern "C" fn(usize)` to C expecting `void (*)(uint64_t)` works on 64-bit ABI registers without CFI, but **traps immediately under `-Z sanitizer=cfi`** unless `-Z sanitizer-cfi-normalize-integers` or `cfi_types` is used.
4. **Android User-Space vs. Kernel:** Android GKI enables KCFI by default in the kernel ([AOSP](https://source.android.com/docs/security/test/kcfi)), while Android user-space native libraries (`.so` built with NDK Clang + Rust) combine Arm64 **PAC/BTI** (hardware pointer authentication and branch target identification) with optional Clang CFI. See [`./android-ndk-r31-beta1-linux-arm64-host-clang-r614150-pac-bti-fortify3-jemalloc-16kb-and-riscv64-alignment-audit-2026.md`](./android-ndk-r31-beta1-linux-arm64-host-clang-r614150-pac-bti-fortify3-jemalloc-16kb-and-riscv64-alignment-audit-2026.md).
5. **Zig & Roc C-ABI Boundaries:** Zig's LLVM backend can emit Clang-compatible C/C++ objects, whereas Zig's self-hosted x86-64/ELF backends (used increasingly in Zig `0.16–0.17` and the Roc compiler rewrite) do not emit LLVM CFI bitcode or KCFI prologue hashes. Mixed Rust + Zig binaries should therefore treat Zig-compiled objects as non-CFI boundaries (avoiding `-Z sanitizer=cfi` across uninstrumented Zig callbacks, or confining CFI to Rust+Clang static subgraphs and relying on hardware PAC/BTI + static ABI checks across the Zig/Roc boundary).

## 4. Concrete Relevance & Recommendations for `developing-today/code`

- **`id` & `fleet` (Linux x86-64 / Arm64 Services with C Dependencies):**
  - Prefer **statically linked Rust + C/C++ builds** where cross-language CFI is desired, pinning matching LLVM versions in Nix flakes so `rustc` and `clang` share identical bitcode/metadata versions.
  - Enable `-Z sanitizer-cfi-normalize-integers` and audit all `extern "C"` callback signatures with `abi-cafe` / `abidiff` ([`./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md`](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)) and Miri/BorrowSanitizer ([`./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md`](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)) before turning on enforcing CFI in CI.
  - Track **RFC 3855 (`-C deny-partial-mitigations`)** for `fleet` release profiles so prebuilt `std` or C archives cannot silently weaken KCFI/CFI coverage.
- **`roc` Host/App Boundaries & Dynamic Plugins:**
  - Do **not** rely on LTO-based `-Z sanitizer=cfi` across dynamically loaded `dlopen` plugins or Zig self-hosted object boundaries; use hardware **BTI/PAC** on Arm64, safe CPU dispatch without raw IFUNC pitfalls ([`./elf-ifunc-relocation-time-execution-weird-elf-machines-dt-relr-and-safe-cpu-dispatch-for-id-fleet-and-roc-dll-boundaries-2026.md`](./elf-ifunc-relocation-time-execution-weird-elf-machines-dt-relr-and-safe-cpu-dispatch-for-id-fleet-and-roc-dll-boundaries-2026.md)), and explicit versioned C-ABI vtables.
- **Verification Matrix:** Run a dedicated nightly CI job with `-Z sanitizer=kcfi` on `fleet`/`id` C-FFI crates (no full-LTO build-time cliff) to catch signature mismatches early, while keeping stable release builds on Arm64 PAC/BTI + `-fstack-protector-strong` until Rust stabilizes `-C sanitizer=cfi/kcfi` and RFC 3855.

## Primary References

- [Clang Documentation — Control Flow Integrity (`-fsanitize=cfi`, `-fsanitize=kcfi`, `-fsanitize-kcfi-arity`)](https://clang.llvm.org/docs/ControlFlowIntegrity.html)
- [Google Bughunters — LLVM CFI and Cross-Language LLVM CFI Support for Rust](https://bughunters.google.com/blog/llvm-cfi-and-cross-language-llvm-cfi-support-for-rust) — December 8, 2023.
- [Android Open Source Project — Control Flow Integrity in the Kernel (KCFI)](https://source.android.com/docs/security/test/kcfi) — Updated September 30, 2026.
- [The Rust Unstable Book — `-Z sanitizer` (`cfi`, `kcfi`, `cfi-normalize-integers`)](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer.html)
- [The Rust Unstable Book — `-Z sanitizer-cfi-generalize-pointers`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer-cfi-generalize-pointers.html)
- [Rust Tracking Issue `#123615` — Stabilizing the Sanitizers](https://github.com/rust-lang/rust/issues/123615)
- [Rust Tracking Issue `#138311` — `-Z sanitize-kcfi-arity`](https://github.com/rust-lang/rust/issues/138311)
- [Rust RFC `#3855` — `mitigation_enforcement` (`-C deny-partial-mitigations`)](https://github.com/rust-lang/rfcs/blob/master/text/3855-mitigation-enforcement.md) — September 13, 2025.
- [Rust Blog — April 2025 Project Goals Update](https://blog.rust-lang.org/2025/05/26/april-project-goals-update/) — May 26, 2025.
- [Rust Project Goals `#116` — Getting Rust for Linux into Stable Rust](https://github.com/rust-lang/goals/issues/116)
