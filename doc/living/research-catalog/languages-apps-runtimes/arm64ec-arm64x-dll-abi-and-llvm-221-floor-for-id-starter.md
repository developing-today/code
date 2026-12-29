# Windows ARM64EC/ARM64X DLL ABI, Rust 1.98 FLS Destructors & LLVM 22.1.0 Floor for `id` (2026)

- **Slug**: `arm64ec-arm64x-dll-abi-and-llvm-221-floor-for-id-starter`
- **Category**: DLL/Dynamic Linking, Windows-on-ARM Hybrid ABI & Rust/LLVM Toolchain Floor
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (promoted deep dive)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-06-28`
- **Related Items**:
  - [Windows ARM64EC & ARM64X Hybrid DLL ABI in Rust (`#145154`): FLS Callbacks & LLVM 22.1.0 Floor (2026)](./arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026.md)
  - [Windows PE/COFF Fast Linking (`lld-link` vs. `link.exe`), PDB GHASH & ARM64EC (2026)](./windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Shipping a single Windows-on-ARM dynamic library (`.dll`) that loads reliably inside **both** native ARM64 processes and x64-emulated processes on Windows 11 ARM64 requires **ARM64X** hybrid PE binaries combining Classic ARM64 (`aarch64-pc-windows-msvc`) and ARM64EC (`arm64ec-pc-windows-msvc`) code ([Microsoft Learn — Arm64X PE Files](https://learn.microsoft.com/en-us/windows/arm/arm64x-pe)). For Rust-authored DLLs and static libraries linked into ARM64X images, **`rust-lang/rust#145154`** documented a deterministic `0xc0000096` (privileged instruction) crash whenever an x64 host loaded an ARM64X DLL containing a statically linked Rust ARM64EC library ([rust-lang/rust#145154](https://github.com/rust-lang/rust/issues/145154)).

This deep dive resolves the starter draft's open toolchain questions and defines the concrete floor and dual-host smoke-test contract for `developing-today/code`:

1. **Rust FLS Thread-Local Destructor Floor**: **`rustc 1.98.0`** (released July 3, 2026) shipped **`rust-lang/rust#148799`**, switching Windows `std` thread-local destructors from PE TLS callbacks to **Fiber Local Storage (FLS)** callbacks ([Rust 1.98.0 Changelog](https://releases.rs/docs/1.98.0/); [Rust Release Notes](https://doc.rust-lang.org/releases.html)).
2. **LLVM Linker Floor**: **`LLVM 22.1.0` (`lld-link.exe`) or later** (with LLVM `22.1.4` current on Windows on Arm install guides as of late 2026) is required to emit valid ARM64EC/ARM64X code-range metadata and link functioning hybrid binaries ([rust-lang/rust#145154](https://github.com/rust-lang/rust/issues/145154); [LLD 22.1.0 Documentation](https://releases.llvm.org/22.1.0/tools/lld/docs/index.html); [Arm LLVM WoA Install Guide](https://learn.arm.com/install-guides/llvm-woa/)).
3. **Mandatory Dual-Host Verification**: CI must load every ARM64X DLL from **both** a native `aarch64` harness and an `x64` harness on Windows 11 ARM64, because native-only testing silently masks the `0xc0000096` crash.

## 2. Architecture, ABI Mechanics & State Models

### 2.1 Classic ARM64 vs. ARM64EC vs. ARM64X Interoperability Matrix

[Microsoft Learn — Arm64EC](https://learn.microsoft.com/en-us/windows/arm/arm64ec) and [Arm64X PE Files](https://learn.microsoft.com/en-us/windows/arm/arm64x-pe) define three distinct PE binary modes on Windows 11 ARM64:

| Binary Type       | Intermediate COFF Machine              | Final PE Header (`link /dump /headers`) | Loadable by Classic ARM64 Host? | Loadable by x64 / ARM64EC Host? | Primary Use Case                                               |
| ----------------- | -------------------------------------- | --------------------------------------- | ------------------------------- | ------------------------------- | -------------------------------------------------------------- |
| **Classic ARM64** | `0xAA64`                               | `AA64 machine (ARM64)`                  | Yes                             | No                              | Pure native ARM64 apps and private DLLs                        |
| **ARM64EC**       | `0xA641` (`ARM64EC`, internal MSVC ID) | `8664 machine (x64) (ARM64X)`           | No                              | Yes                             | Incremental x64-to-ARM64 migration with native speed           |
| **ARM64X**        | Combined `0xAA64` + `0xA641`           | Dual-view PE with dynamic relocations   | Yes (default view)              | Yes (transformed view)          | Plugins, shell extensions, COM/ODBC servers, shared middleware |

Key architectural properties of ARM64X and ARM64EC ([Microsoft Learn — Understanding Arm64EC ABI](https://learn.microsoft.com/en-us/windows/arm/arm64ec-abi)):

- **Additive ABI Over Classic ARM64**: ARM64EC executes native ARM64 instructions while adhering to x64 ABI constraints (stack layout, data alignment, and preprocessor/pointer semantics) so ARM64EC and emulated x64 code coexist in the same process.
- **Entry & Exit Thunks**: The compiler emits an **entry thunk** (located via a 4-byte offset immediately preceding the function entry point, with the lower 2 bits masked) to marshal x64 callers into ARM64EC functions, and an **exit thunk** (passed in `x10`) to translate ARM64EC calls targeting x64 functions (for example, spilling 3-byte structs that ARM64 passes in registers onto the stack where x64 only allows 1-, 2-, 4-, or 8-byte register structs).
- **Mandatory Call Checkers**: Unlike Classic ARM64 where CFG call checking is optional, ARM64EC indirect calls always invoke `__os_arm64x_check_icall` or `__os_arm64x_check_icall_cfg` with the target address passed `[in, out]` in `x11` (rather than `x15` in Classic ARM64).
- **Variadic Calling Convention**: ARM64EC variadic functions pass only the first four arguments in `x0`–`x3` (matching x64's 4-register limit rather than Classic ARM64's `x0`–`x7`) and pass floating-point/SIMD variadic arguments in general-purpose registers (`x1` rather than dual `RDX`/`XMM1`).
- **Fast-Forward Sequences (FFS)**: Small x64 stub sequences that tail-call the real ARM64EC function allow legacy x64 binary-hooking/detour tools to patch the first instruction without choking on ARM64 opcodes.
- **Arm64X Pure Forwarder Pattern**: When shipping a fat dual-code ARM64X DLL is undesirable (binary size or separate build graphs), a tiny code-less ARM64X pure forwarder DLL redirects the Windows loader to architecture-specific Classic ARM64 or ARM64EC implementation DLLs ([Microsoft Learn — Arm64X PE Files](https://learn.microsoft.com/en-us/windows/arm/arm64x-pe)).

### 2.2 Why Pre-1.98 Rust Static Libraries Crashed in ARM64X DLLs

The failure mode tracked in [`rust-lang/rust#145154`](https://github.com/rust-lang/rust/issues/145154) arose from a two-layer state mismatch during DLL load/unload in an x64 host process:

1. **PE TLS Callback Dispatch Mismatch**: Before **`rust-lang/rust#148799`** (merged into **Rust 1.98.0**, July 2026), Rust's Windows `std` registered PE Thread Local Storage (TLS) callbacks to run thread-local destructors. Inside an ARM64X DLL loaded by an x64 host, those TLS callback pointers were dispatched under x64 execution state without transitioning through a valid ARM64EC entry thunk, executing ARM64 opcodes under the x64 emulator and immediately trapping with **`0xc0000096` (STATUS_PRIVILEGED_INSTRUCTION)**. Switching to **Fiber Local Storage (`FlsAlloc` / FLS callbacks)** moves destructor registration out of static PE TLS directory tables into dynamic runtime callbacks that respect the caller's execution context ([Rust 1.98.0 Changelog](https://releases.rs/docs/1.98.0/)).
2. **LLVM Code-Range Table Defects**: Even with FLS callbacks, `lld-link.exe` prior to **LLVM 22.1.0** (including LLVM 21.1.8) emitted malformed ARM64EC code-range metadata (`llvm/llvm-project#168119`), preventing the Windows 11 loader/emulator from classifying ARM64EC vs. x64 code ranges accurately inside ARM64X images ([rust-lang/rust#145154](https://github.com/rust-lang/rust/issues/145154)).

## 3. History & Evolution (2021–2026)

- **2021–2023 (Windows 11 SDK Introduction)**: Microsoft introduced ARM64EC and ARM64X in the Windows 11 SDK to replace SysWoW64-style duplication in `System32` and enable incremental porting of x64 desktop apps (such as Office and plugin ecosystems) to Windows on Arm. Windows 10 on Arm does not recognize ARM64X transformations and falls back to the default Classic ARM64 view ([Microsoft Learn — Arm64X PE Files](https://learn.microsoft.com/en-us/windows/arm/arm64x-pe)).
- **August 2025 (`rust-lang/rust#145154` Opened)**: Rust developers building ARM64X DLLs with `arm64ec-pc-windows-msvc` static libraries isolated the x64-host `0xc0000096` crash, noting that pure C++ ARM64X DLLs, standalone ARM64EC Rust DLLs, and Classic ARM64 hosts were unaffected.
- **February 2026 (LLVM 22.1.0 Release)**: LLVM 22.1.0 (`lld-link.exe`) landed fixed ARM64EC/ARM64X code-range emission, establishing the `22.1.0+` linker floor ([LLD 22.1.0 Documentation](https://releases.llvm.org/22.1.0/tools/lld/docs/index.html)).
- **July 2026 (Rust 1.98.0 Stable)**: Rust 1.98.0 shipped `#148799`, making FLS-based Windows thread-local destructors the default in `std` and resolving the Rust-side blocker for ARM64X hybrid DLLs ([Rust 1.98.0 Changelog](https://releases.rs/docs/1.98.0/)).

## 4. Trade-Offs, Failure Modes & Performance

### 4.1 Packaging Architecture Trade-Offs

| Strategy                               | Binary Footprint                                 | Toolchain Floor                                                | Loader / Host Compatibility                                       | Operational Risk                                                           |
| -------------------------------------- | ------------------------------------------------ | -------------------------------------------------------------- | ----------------------------------------------------------------- | -------------------------------------------------------------------------- |
| **Fat ARM64X DLL** (`/machine:arm64x`) | ~1.8x–2.0x single-arch size (dual code sections) | `rustc 1.98.0+` (`#148799`) + `LLVM 22.1.0+` (`lld-link`)      | Single file loads in both ARM64 and x64 hosts                     | Highest sensitivity to TLS/code-range ABI bugs; requires dual-host CI      |
| **ARM64X Pure Forwarder + Split DLLs** | Tiny forwarder + two normal DLLs                 | Standard Windows 11 SDK for forwarder; independent Rust builds | Single entry point; delegates to `*_arm64.dll` or `*_arm64ec.dll` | Avoids static-lib ARM64X linking; adds 2 extra files to installer manifest |
| **Standalone ARM64EC DLL Only**        | 1x single-arch size                              | `arm64ec-pc-windows-msvc` + `LLVM 22.1.0+`                     | x64 and ARM64EC hosts only (cannot load in Classic ARM64 host)    | Breaks pure Classic ARM64 host processes                                   |

### 4.2 Failure Modes & Diagnostic Checks

- **Single-Host CI Blind Spot**: A broken ARM64X DLL passes `LoadLibraryW` + exported symbol calls in a native `aarch64` test runner while crashing immediately with `0xc0000096` in an `x64` test runner on the same Windows 11 ARM64 machine.
- **PE Header Verification**: Run `link /dump /headers <target>.dll` (or `llvm-readobj --coff-load-config`) in CI to verify `8664 machine (x64) (ARM64X)` / hybrid metadata and confirm no unexpected static PE TLS callback entries remain from unpatched C/Rust static dependencies.
- **Linker Performance**: LLD (`lld-link.exe`) is a drop-in, multi-threaded cross-linker that runs over 2x faster than legacy linkers on large native images and supports LTO and PDB GHASH workflows ([LLD 22.1.0 Documentation](https://releases.llvm.org/22.1.0/tools/lld/docs/index.html); see [Windows PE/COFF Fast Linking](./windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026.md)).
- **FLS Slot Limits & Shutdown Ordering**: Windows imposes a per-process FLS slot limit (historically 128 on older Windows builds, expanded to 4,096 on modern Windows 10/11), and Rust `std` shares a single FLS slot per library/runtime rather than one slot per `thread_local!` variable; still, DLLs that load/unload repeatedly via `LoadLibrary`/`FreeLibrary` must ensure FLS slots are freed cleanly on `DLL_PROCESS_DETACH`.

## 5. Cross-Platform, WebAssembly & Android Implications

- **Cross-Platform Parity**: Neither Linux ELF (including Android `.so` ABI splits `arm64-v8a` / `x86_64`) nor macOS Mach-O universal binaries (fat archives containing completely independent slices rather than a single hybrid instruction stream with per-function entry/exit thunks) share Windows ARM64EC/ARM64X's intra-process mixed-ISA execution model.
- **WebAssembly (`wasm32`)**: Wasm modules bypass host ISA calling conventions entirely via linear memory and host imports; however, desktop hosts embedding a Wasm runtime (e.g., Wasmtime/Cranelift) as a Windows plugin DLL still hit ARM64X constraints at the host DLL boundary if the plugin must load into both x64 and ARM64 desktop shells.
- **Android**: Android isolates ABIs via per-ABI `.so` directories (`lib/arm64-v8a/`, `lib/x86_64/`) and enforces 16 KB ELF `PT_LOAD` alignment rather than hybrid PE thunks, so ARM64X toolchain pinning is strictly scoped to Windows-on-ARM build pipelines.

## 6. Evidence Quality & Claim Separation

- **Verified Facts**:
  - `rust-lang/rust#145154` reproduced `0xc0000096` crashes when linking `arm64ec-pc-windows-msvc` static libraries into ARM64X DLLs loaded by x64 hosts, and confirmed `LLVM 22.1.0` (`lld-link.exe`) or later is required for valid ARM64EC/ARM64X executables ([rust-lang/rust#145154](https://github.com/rust-lang/rust/issues/145154)).
  - Rust `1.98.0` (July 2026) switched Windows thread-local destructors to Fiber Local Storage (FLS) via `#148799` ([Rust 1.98.0 Changelog](https://releases.rs/docs/1.98.0/); [Rust Release Notes](https://doc.rust-lang.org/releases.html)).
  - ARM64EC ABI mechanics (entry/exit thunks, `x10`/`x11` call checkers, 4-register variadics, FFS stubs, `0xA641` intermediate COFF ID) and ARM64X pure forwarders are formally specified by Microsoft ([Arm64EC](https://learn.microsoft.com/en-us/windows/arm/arm64ec); [Arm64EC ABI](https://learn.microsoft.com/en-us/windows/arm/arm64ec-abi); [Arm64X PE Files](https://learn.microsoft.com/en-us/windows/arm/arm64x-pe)).
  - LLVM `22.1.4` is the current documented Windows on Arm prebuilt installer release ([Arm LLVM WoA Install Guide](https://learn.arm.com/install-guides/llvm-woa/)).
- **Vendor Claims**:
  - Microsoft characterizes ARM64EC as achieving "native speed" for recompiled modules while incrementally migrating x64 workloads, and LLVM documentation reports >2x link speedups for `lld` over GNU `gold` on a 20-core Xeon benchmark; actual link-time and runtime gains for `id`/`launchpad` depend on LTO settings, PDB size, and x64-to-ARM64EC thunk crossing frequency.
- **Speculation / Open Validation Items**:
  - Whether `developing-today/code`'s exact Rust workspace (`rustc 1.98+`) exhibits any secondary FLS teardown edge cases under repeated `LoadLibrary`/`FreeLibrary` cycles in third-party x64 shell hosts remains unmeasured until our Windows 11 ARM64 dual-host smoke test runs in CI.

## 7. Concrete Relevance to `developing-today/code`

| Surface               | Concrete Engineering Action                                                                                                                                                                                                                                                                                                                                 |
| --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`id`**              | Pin minimum Windows-on-ARM toolchain floor to **`rustc >= 1.98.0`** and **`LLVM >= 22.1.0`** (`lld-link.exe`) in Nix/CI manifests before shipping any ARM64X native host or plugin DLLs; prefer the **ARM64X pure forwarder** pattern if plugin binary size or split-arch CI caching is cleaner than fat `/machine:arm64x` linking.                         |
| **`Roc`**             | When Roc compiles native extensions or platform host libraries targeting Windows on Arm, ensure the platform C/Rust glue targets either Classic ARM64 (`aarch64-pc-windows-msvc`) or an LLVM `22.1.0+` ARM64EC toolchain without assuming x64-style TLS callbacks.                                                                                          |
| **`Launchpad`**       | Add a mandatory **dual-host Windows 11 ARM64 smoke-test lane** in Launchpad release pipelines: build two minimal harnesses (`harness_arm64.exe` and `harness_x64.exe`), invoke `LoadLibraryW` + an exported FFI entry point + `thread_local!` drop + `FreeLibrary` on every produced ARM64X DLL, and gate release promotion on exit code `0` in both hosts. |
| **`Super` & `Fleet`** | Keep `Super` and `Fleet` server-side Linux/container workloads decoupled from Windows PE ABI constraints, while ensuring any Windows desktop `Fleet` CLI/agent or `Super` local bridge DLLs distributed to Windows 11 ARM64 workstations declare explicit `aarch64` vs. `arm64x` artifact metadata in release manifests.                                    |

## 8. Primary Citations

1. [ARM64EC static libraries fail when linked into ARM64X DLLs — `rust-lang/rust#145154`](https://github.com/rust-lang/rust/issues/145154)
2. [Rust `1.98.0` Changelog — Switch Windows thread-local destructors to FLS (`#148799`)](https://releases.rs/docs/1.98.0/)
3. [Rust Release Notes — Official `doc.rust-lang.org`](https://doc.rust-lang.org/releases.html)
4. [Arm64EC for Windows 11 apps on Arm — Microsoft Learn](https://learn.microsoft.com/en-us/windows/arm/arm64ec)
5. [Arm64X PE Files — Microsoft Learn](https://learn.microsoft.com/en-us/windows/arm/arm64x-pe)
6. [Understanding Arm64EC ABI and assembly code — Microsoft Learn](https://learn.microsoft.com/en-us/windows/arm/arm64ec-abi)
7. [The LLVM Linker — `lld 22.1.0` Documentation](https://releases.llvm.org/22.1.0/tools/lld/docs/index.html)
8. [LLVM toolchain for Windows on Arm: Install Guide (`22.1.4`) — Arm Learn](https://learn.arm.com/install-guides/llvm-woa/)

## Change Log

- `r1` (2026-12-24): Initial starter draft capturing ARM64EC/ARM64X hypothesis and open toolchain questions.
- `r2` (2026-12-28): Promoted to full deep dive; confirmed `rustc 1.98.0` (`#148799`) FLS default and `LLVM 22.1.0+` (`lld-link.exe`) floor, added ARM64EC/ARM64X ABI mechanics, packaging trade-offs, dual-host CI smoke-test design, and concrete `id`/`Roc`/`Launchpad`/`Super`/`Fleet` guidance.
